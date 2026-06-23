use crate::logging::log_event;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tiny_http::{Response, Server};

#[derive(Serialize, Deserialize, Clone)]
pub struct UrlPayload {
    pub url: String,
    pub title: Option<String>,
    pub timestamp: Option<chrono::DateTime<chrono::Local>>,
}

pub struct ExtensionState {
    pub current_url: Mutex<Option<UrlPayload>>,
}

pub fn start_server(state: Arc<ExtensionState>) {
    std::thread::spawn(move || {
        let server = Server::http("127.0.0.1:5055").expect("Could not start server on port 5055");
        log_event("Local HTTP server started on http://localhost:5055/");

        for mut request in server.incoming_requests() {
            if request.method() == &tiny_http::Method::Options {
                let response = Response::empty(204)
                    .with_header(
                        tiny_http::Header::from_bytes(
                            &b"Access-Control-Allow-Origin"[..],
                            &b"*"[..],
                        )
                        .unwrap(),
                    )
                    .with_header(
                        tiny_http::Header::from_bytes(
                            &b"Access-Control-Allow-Methods"[..],
                            &b"POST, OPTIONS"[..],
                        )
                        .unwrap(),
                    )
                    .with_header(
                        tiny_http::Header::from_bytes(
                            &b"Access-Control-Allow-Headers"[..],
                            &b"Content-Type"[..],
                        )
                        .unwrap(),
                    );
                let _ = request.respond(response);
                continue;
            }

            if request.method() == &tiny_http::Method::Post && request.url() == "/url" {
                let mut content = String::new();
                let reader = request.as_reader();
                if let Ok(_) = reader.read_to_string(&mut content) {
                    if let Ok(mut payload) = serde_json::from_str::<UrlPayload>(&content) {
                        payload.timestamp = Some(chrono::Local::now());
                        log_event(&format!("Extension URL: {}", payload.url));
                        let mut current = state.current_url.lock().unwrap();
                        *current = Some(payload);
                    }
                }
            }

            let response = Response::from_string("OK").with_header(
                tiny_http::Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..])
                    .unwrap(),
            );
            let _ = request.respond(response);
        }
    });
}
