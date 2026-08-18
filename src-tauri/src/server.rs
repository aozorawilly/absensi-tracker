use crate::logging::log_event;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tiny_http::{Response, Server};

/// Secret yang harus dibawa extension di header X-Extension-Secret saat POST /pair dan POST /unpair.
/// Nilai ini identik dengan EXTENSION_SECRET di pairing.ts extension.
/// Bukan kriptografi penuh — ini layer validasi tambahan untuk memastikan request
/// benar-benar dari extension Absensi Tracker, bukan skrip arbitrary di localhost.
const EXTENSION_SECRET: &str = "ubig-absensi-tracker-ext-v1";

/// CORS headers yang dipakai di semua response.
const CORS_ORIGIN: &[u8] = b"Access-Control-Allow-Origin";
const CORS_METHODS: &[u8] = b"Access-Control-Allow-Methods";
const CORS_HEADERS: &[u8] = b"Access-Control-Allow-Headers";

#[derive(Serialize, Deserialize, Clone)]
pub struct UrlPayload {
    pub url: String,
    pub title: Option<String>,
    /// Di-set oleh server saat menerima payload — field dari client di-skip
    /// karena client mengirim Unix ms (number) sedangkan chrono expects RFC3339 string.
    #[serde(skip_deserializing, default)]
    pub timestamp: Option<chrono::DateTime<chrono::Local>>,
}

pub struct ExtensionState {
    pub current_url: Mutex<Option<UrlPayload>>,
    /// Set token pairing aktif. Support multi-browser: setiap browser yang berhasil /pair
    /// menambah 1 token ke Vec ini (tidak overwrite).
    /// Di-load dari disk saat startup dan di-persist kembali setiap kali /pair atau /unpair.
    pub pairing_tokens: Mutex<Vec<String>>,
    /// Callback untuk persist seluruh Vec<String> ke disk setelah /pair atau /unpair.
    /// Menerima Vec lengkap (bukan token tunggal) — caller yang kelola isi list-nya.
    /// Diisi oleh lib.rs setelah PersistenceManager siap.
    pub persist_token_fn: Mutex<Option<Box<dyn Fn(Vec<String>) + Send + Sync>>>,
}

impl ExtensionState {
    pub fn new() -> Self {
        Self {
            current_url: Mutex::new(None),
            pairing_tokens: Mutex::new(vec![]),
            persist_token_fn: Mutex::new(None),
        }
    }
}

/// Helper: buat response JSON dengan CORS headers.
fn json_response(body: &str, status: u32) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(status)
        .with_header(
            tiny_http::Header::from_bytes(CORS_ORIGIN, b"*").unwrap(),
        )
        .with_header(
            tiny_http::Header::from_bytes(
                b"Content-Type",
                b"application/json",
            )
            .unwrap(),
        )
        .with_header(
            tiny_http::Header::from_bytes(
                b"Access-Control-Allow-Private-Network",
                b"true",
            ).unwrap(),
        )
}

/// Helper: buat response CORS preflight (OPTIONS).
fn cors_preflight_response() -> Response<std::io::Empty> {
    Response::empty(204)
        .with_header(tiny_http::Header::from_bytes(CORS_ORIGIN, b"*").unwrap())
        .with_header(
            tiny_http::Header::from_bytes(CORS_METHODS, b"POST, GET, OPTIONS").unwrap(),
        )
        .with_header(
            tiny_http::Header::from_bytes(
                CORS_HEADERS,
                b"Content-Type, X-Pairing-Token, X-Extension-Secret",
            )
            .unwrap(),
        )
        .with_header(
            tiny_http::Header::from_bytes(
                b"Access-Control-Allow-Private-Network",
                b"true",
            ).unwrap(),
        )
}

/// Validasi apakah request POST /pair atau POST /unpair boleh diterima.
/// Berlapis 3:
/// 1. Remote addr harus dari 127.0.0.1 (loopback)
/// 2. Origin header harus kosong ATAU berisi chrome-extension:// atau moz-extension://
/// 3. Header X-Extension-Secret harus cocok dengan konstanta EXTENSION_SECRET
fn validate_pair_request(request: &tiny_http::Request) -> bool {
    // Layer 1: Remote addr
    let addr = request.remote_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    if addr != "127.0.0.1" && addr != "::1" && addr != "::ffff:127.0.0.1" {
        log_event(&format!("[server] Error: /pair rejected: non-localhost addr {}", addr));
        return false;
    }

    let headers = request.headers();

    // Layer 2: Origin header
    let origin_ok = headers.iter().find(|h| {
        h.field.equiv("Origin")
    }).map(|h| {
        let v = h.value.as_str();
        // Kosong = request dari service worker/event page (tidak ada Origin)
        v.is_empty()
            || v.starts_with("chrome-extension://")
            || v.starts_with("moz-extension://")
            || v.starts_with("edge-extension://")
            || v.starts_with("extension://")
            || v == "null"
    }).unwrap_or(true); // Tidak ada Origin header → OK (service worker behavior)

    if !origin_ok {
        let origin_val = headers.iter().find(|h| h.field.equiv("Origin")).map(|h| h.value.as_str()).unwrap_or("none");
        log_event(&format!("[server] Error: /pair rejected: invalid Origin header: {}", origin_val));
        return false;
    }

    // Layer 3: X-Extension-Secret
    let secret_ok = headers.iter().find(|h| {
        h.field.equiv("X-Extension-Secret")
    }).map(|h| h.value.as_str() == EXTENSION_SECRET)
    .unwrap_or(false);

    if !secret_ok {
        log_event("[server] Error: /pair rejected: missing or invalid X-Extension-Secret");
        return false;
    }

    true
}

pub fn start_server(state: Arc<ExtensionState>) {
    std::thread::spawn(move || {
        let server = Server::http("127.0.0.1:5055").expect("Could not start server on port 5055");
        log_event("Local HTTP server started on http://localhost:5055/");

        for mut request in server.incoming_requests() {
            // CORS preflight
            if request.method() == &tiny_http::Method::Options {
                let _ = request.respond(cors_preflight_response());
                continue;
            }

            let url_path = request.url().to_string();
            let method = request.method().clone();

            // ---------------------------------------------------------------
            // POST /pair — Handshake pairing, generate token baru, push ke Vec
            // ---------------------------------------------------------------
            if method == tiny_http::Method::Post && url_path == "/pair" {
                if !validate_pair_request(&request) {
                    let _ = request.respond(json_response(
                        r#"{"error":"Forbidden"}"#, 403
                    ));
                    continue;
                }

                // Generate token baru
                let token = uuid::Uuid::new_v4().to_string();
                log_event(&format!("[server] New pairing token: {}...", &token[..8]));

                // Push ke Vec, clone full list untuk persist — lock dilepas sebelum persist_fn
                let full_list = {
                    let mut tokens = state.pairing_tokens.lock().unwrap();
                    tokens.push(token.clone());
                    tokens.clone()
                };

                // Persist seluruh Vec<String> via callback (dipasang oleh lib.rs)
                if let Some(persist_fn) = state.persist_token_fn.lock().unwrap().as_ref() {
                    persist_fn(full_list);
                }

                let body = format!(r#"{{"token":"{}"}}"#, token);
                let _ = request.respond(json_response(&body, 200));
                continue;
            }

            // ---------------------------------------------------------------
            // POST /unpair — Revoke token spesifik dari Vec
            // ---------------------------------------------------------------
            if method == tiny_http::Method::Post && url_path == "/unpair" {
                // Reuse validate_pair_request: localhost + Origin + X-Extension-Secret
                if !validate_pair_request(&request) {
                    let _ = request.respond(json_response(r#"{"error":"Forbidden"}"#, 403));
                    continue;
                }

                // Baca token yang ingin di-revoke dari header
                let token_to_remove = request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("X-Pairing-Token"))
                    .map(|h| h.value.as_str().to_string());

                match token_to_remove {
                    None => {
                        let _ = request.respond(json_response(
                            r#"{"error":"Bad Request","detail":"X-Pairing-Token header required"}"#,
                            400,
                        ));
                    }
                    Some(token) => {
                        let full_list = {
                            let mut tokens = state.pairing_tokens.lock().unwrap();
                            let before = tokens.len();
                            tokens.retain(|t| t != &token);
                            let removed = tokens.len() < before;
                            if removed {
                                Some(tokens.clone())
                            } else {
                                None
                            }
                        };

                        match full_list {
                            Some(list) => {
                                // Persist list yang sudah dikurangi
                                if let Some(persist_fn) = state.persist_token_fn.lock().unwrap().as_ref() {
                                    persist_fn(list);
                                }
                                log_event(&format!("[server] /unpair: revoked token {}...", &token[..8.min(token.len())]));
                                let _ = request.respond(json_response(r#"{"ok":true}"#, 200));
                            }
                            None => {
                                let _ = request.respond(json_response(
                                    r#"{"error":"Not Found","detail":"token not in paired list"}"#,
                                    404,
                                ));
                            }
                        }
                    }
                }
                continue;
            }

            // ---------------------------------------------------------------
            // GET /status — Status server untuk extension popup + Tauri command
            // ---------------------------------------------------------------
            if method == tiny_http::Method::Get && url_path == "/status" {
                let (paired, paired_count) = {
                    let tokens = state.pairing_tokens.lock().unwrap();
                    (!tokens.is_empty(), tokens.len())
                };
                let (last_url, last_seen_secs_ago) = {
                    let guard = state.current_url.lock().unwrap();
                    if let Some(payload) = guard.as_ref() {
                        let url = payload.url.clone();
                        let secs_ago = payload.timestamp
                            .map(|ts| (chrono::Local::now() - ts).num_seconds())
                            .unwrap_or(-1);
                        (Some(url), Some(secs_ago))
                    } else {
                        (None, None)
                    }
                };

                let body = serde_json::json!({
                    "paired": paired,
                    "paired_count": paired_count,
                    "last_url": last_url,
                    "last_seen_secs_ago": last_seen_secs_ago,
                }).to_string();

                let _ = request.respond(json_response(&body, 200));
                continue;
            }

            // ---------------------------------------------------------------
            // POST /url — Terima URL dari extension
            // ---------------------------------------------------------------
            if method == tiny_http::Method::Post && url_path == "/url" {
                // Validasi pairing token: cek keberadaan di Vec (bukan == single value)
                let request_token = request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("X-Pairing-Token"))
                    .map(|h| h.value.as_str().to_string());

                let token_valid = match &request_token {
                    Some(req_tok) => {
                        let tokens = state.pairing_tokens.lock().unwrap();
                        tokens.contains(req_tok)
                    }
                    None => false,
                };

                if token_valid {
                    // Token valid — proses payload
                    let mut content = String::new();
                    let reader = request.as_reader();
                    if reader.read_to_string(&mut content).is_ok() {
                        match serde_json::from_str::<UrlPayload>(&content) {
                            Ok(mut payload) => {
                                payload.timestamp = Some(chrono::Local::now());
                                log_event(&format!("Extension URL: {}", payload.url));
                                *state.current_url.lock().unwrap() = Some(payload);
                                let _ = request.respond(json_response(r#"{"ok":true}"#, 200));
                            }
                            Err(e) => {
                                log_event(&format!("[server] /url parse error: {}", e));
                                let body = format!(
                                    "{{\"error\":\"Bad Request\",\"detail\":\"{}\"}}",
                                    e
                                );
                                let _ = request.respond(json_response(&body, 400));
                            }
                        }
                    } else {
                        let _ = request.respond(json_response(
                            r#"{"error":"Bad Request","detail":"failed to read body"}"#,
                            400,
                        ));
                    }
                } else {
                    // Token tidak ada atau tidak cocok
                    log_event("[server] /url rejected: invalid or missing pairing token");
                    let _ = request.respond(json_response(
                        r#"{"error":"Unauthorized","hint":"Extension needs to re-pair"}"#,
                        401,
                    ));
                }
                continue;
            }

            // Default 404 untuk path yang tidak dikenali
            let _ = request.respond(json_response(r#"{"error":"Not Found"}"#, 404));
        }
    });
}
