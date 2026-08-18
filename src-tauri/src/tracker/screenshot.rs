use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::{self, SystemCapabilities};
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::logging::log_event;
use crate::tracker::common::image_utils::to_webp_buffer;

// ─── Helper ───────────────────────────────────────────────────────────────────

fn is_command_available(cmd: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = cmd;
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("which")
            .arg(cmd)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

// ─── GNOME D-Bus proxy (Linux only) ──────────────────────────────────────────

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.gnome.Shell.Screenshot",
    default_service = "org.gnome.Shell.Screenshot",
    default_path = "/org/gnome/Shell/Screenshot"
)]
trait GNOMEScreenshot {
    fn screenshot(&self, include_cursor: bool, flash: bool, filename: &str) -> zbus::Result<(bool, String)>;
}

// ─── 1. Portal Screenshot (xdg-desktop-portal — universally safest on Wayland) ─

pub struct PortalScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl PortalScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for PortalScreenshotCapturer {
    fn name(&self) -> &'static str { "Screenshot_Portal" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 100 }
    fn is_supported(&self, caps: &SystemCapabilities) -> bool { caps.portal_available }
    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// ─── 2. GNOME Shell D-Bus Screenshot ─────────────────────────────────────────

pub struct GnomeScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl GnomeScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for GnomeScreenshotCapturer {
    fn name(&self) -> &'static str { "Screenshot_GnomeDBus" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 90 }

    /// Correctly checks org.gnome.Shell.Screenshot — not Mutter IdleMonitor.
    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.gnome_shell_screenshot_available
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// ─── 3. Grim (wlroots Wayland — Sway, Hyprland, etc.) ───────────────────────

pub struct GrimScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl GrimScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for GrimScreenshotCapturer {
    fn name(&self) -> &'static str { "Screenshot_Grim" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 70 }
    fn is_supported(&self, _caps: &SystemCapabilities) -> bool { is_command_available("grim") }
    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// ─── 4. gnome-screenshot CLI ──────────────────────────────────────────────────

pub struct GnomeScreenshotCliCapturer {
    running: Arc<AtomicBool>,
}

impl GnomeScreenshotCliCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for GnomeScreenshotCliCapturer {
    fn name(&self) -> &'static str { "Screenshot_GnomeScreenshotCli" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 60 }
    fn is_supported(&self, _caps: &SystemCapabilities) -> bool { is_command_available("gnome-screenshot") }
    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// ─── 5. KDE Spectacle CLI ────────────────────────────────────────────────────

pub struct SpectacleScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl SpectacleScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for SpectacleScreenshotCapturer {
    fn name(&self) -> &'static str { "Screenshot_Spectacle" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 50 }
    /// Explicitly check `which spectacle` — not always-true.
    fn is_supported(&self, _caps: &SystemCapabilities) -> bool { is_command_available("spectacle") }
    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// ─── 6. Scrot (X11 legacy) ───────────────────────────────────────────────────

pub struct ScrotScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl ScrotScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for ScrotScreenshotCapturer {
    fn name(&self) -> &'static str { "Screenshot_Scrot" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 45 }
    /// Explicitly check `which scrot`.
    fn is_supported(&self, _caps: &SystemCapabilities) -> bool { is_command_available("scrot") }
    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// ─── Capture trait ────────────────────────────────────────────────────────────

pub trait ScreenshotCapturerSpecific {
    fn capture(&self, blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String>;
}

// ─── Portal capture — correct Response signal flow ────────────────────────────

impl ScreenshotCapturerSpecific for PortalScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
        #[cfg(target_os = "linux")]
        {
            use std::collections::HashMap;
            use futures_util::TryStreamExt as _;


            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(async {
                let conn = zbus::Connection::session().await
                    .map_err(|e| format!("DBus session error: {}", e))?;

                // Generate a random handle token (alphanumeric only, portal spec requirement)
                let token = format!("absensi_{}", std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .subsec_nanos());

                // Build the request object path per portal spec:
                // /org/freedesktop/portal/desktop/request/<sender_unique_name_escaped>/<handle_token>
                // where sender unique name ':1.42' becomes '1_42'
                let unique_name = match conn.unique_name() {
                    Some(n) => n.to_string(),
                    None => return Err("Could not get unique D-Bus name from connection".to_string()),
                };
                let sender_sanitized = unique_name
                    .trim_start_matches(':')
                    .replace('.', "_");
                let request_path = format!(
                    "/org/freedesktop/portal/desktop/request/{}/{}",
                    sender_sanitized, token
                );

                // ─ Step 1: Create a MessageStream subscribed to the Response signal BEFORE
                //   calling Screenshot. This avoids the race condition where the portal backend
                //   sends the Response signal before we start listening.
                //   zbus 4.x uses MessageStream::for_match_rule for filtered signal subscriptions.
                let match_rule = zbus::MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .path(request_path.as_str())
                    .map_err(|e| format!("Invalid request path '{}': {}", request_path, e))?
                    .interface("org.freedesktop.portal.Request")
                    .map_err(|_| "Invalid interface name".to_string())?
                    .member("Response")
                    .map_err(|_| "Invalid member name".to_string())?
                    .build();

                // for_match_rule registers the match rule with the bus AND returns a filtered stream.
                // The rule is automatically deregistered when the stream is dropped.
                let mut msg_stream = zbus::MessageStream::for_match_rule(
                    match_rule,
                    &conn,
                    Some(1), // we only expect one Response signal
                ).await.map_err(|e| format!("Failed to subscribe to Response signal: {}", e))?;

                // ─ Step 2: Call Screenshot method ─
                // options dict: handle_token tells portal what object path to use for the request;
                // interactive: false avoids a dialog if the portal backend supports silent capture
                // (xdg-desktop-portal-wlr and -hyprland usually do; gnome/-kde may show one on first use).
                let mut options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
                options.insert("handle_token", zbus::zvariant::Value::from(token.as_str()));
                options.insert("interactive", zbus::zvariant::Value::from(false));

                conn.call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.Screenshot"),
                    "Screenshot",
                    &("", &options),
                ).await.map_err(|e| format!("Portal Screenshot method call failed: {}", e))?;
                // The return value is the request handle object path — we already know it.

                // ─ Step 3: Wait for Response signal (up to 15s) ─
                // Some backends (xdg-desktop-portal-gnome, -kde) may show an approval dialog
                // on first use; 15s gives enough time for user to respond.
                // xdg-desktop-portal-wlr and -hyprland typically respond immediately.
                let wait_result = tokio::time::timeout(
                    std::time::Duration::from_secs(15),
                    msg_stream.try_next(),
                ).await;

                // Stream is dropped here, deregistering the match rule automatically.
                drop(msg_stream);

                let msg = match wait_result {
                    Err(_elapsed) => return Err(
                        "Portal screenshot timed out after 15s. \
                         User may have dismissed the dialog, or the portal backend \
                         (xdg-desktop-portal-gnome/-kde/-wlr/-hyprland) is not responding.".to_string()
                    ),
                    Ok(Err(e)) => return Err(format!("MessageStream error: {}", e)),
                    Ok(Ok(None)) => return Err("Response signal stream ended unexpectedly".to_string()),
                    Ok(Ok(Some(m))) => m,
                };

                // ─ Step 4: Parse Response body (u32 response_code, a{sv} results) ─
                // response_code: 0 = granted, 1 = user cancelled, 2 = other error
                let body = msg.body();
                let (response_code, results): (u32, HashMap<String, zbus::zvariant::OwnedValue>) =
                    body.deserialize()
                        .map_err(|e| format!("Failed to parse portal Response body: {}", e))?;

                if response_code != 0 {
                    return Err(match response_code {
                        1 => "Portal screenshot cancelled by user.".to_string(),
                        _ => format!("Portal returned error code {}", response_code),
                    });
                }

                // ─ Step 5: Extract and decode the file:// URI ─
                let uri_owned = results.get("uri")
                    .ok_or_else(|| "Portal Response missing 'uri' in results dict".to_string())?;

                let uri_str: String = zbus::zvariant::Value::try_from(uri_owned.clone())
                    .ok()
                    .and_then(|v| match v {
                        zbus::zvariant::Value::Str(s) => Some(s.to_string()),
                        _ => None,
                    })
                    .ok_or_else(|| "Portal 'uri' value is not a string".to_string())?;

                if !uri_str.starts_with("file://") {
                    return Err(format!("Portal returned non-file URI: {}", uri_str));
                }

                // Decode percent-encoded path (e.g. %20 → space)
                let raw_path = uri_str.trim_start_matches("file://");
                let file_path = percent_decode(raw_path);

                log_event(&format!("Portal: screenshot at '{}'", file_path));

                // ─ Step 6: Read and convert to WebP ─
                match screenshots::image::open(&file_path) {
                    Ok(img) => {
                        match to_webp_buffer(&img) {
                            Some(webp) => Ok(vec![webp]),
                            None => Err(format!(
                                "Portal screenshot at '{}' could not be encoded to WebP", file_path
                            )),
                        }
                    }
                    Err(e) => Err(format!(
                        "Portal screenshot file '{}' unreadable: {}", file_path, e
                    )),
                }
            })
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err("xdg-desktop-portal not supported on Windows/macOS".to_string())
        }
    }
}

/// Decode percent-encoded URI path components (e.g. %20 -> space, %2F -> /).
/// Only used on Linux for portal file:// URIs.
#[cfg(target_os = "linux")]
fn percent_decode(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(byte_val) = u8::from_str_radix(hex, 16) {
                    result.push(byte_val as char);
                    i += 3;
                    continue;
                }
            }
        }
        result.push(bytes[i] as char);
        i += 1;
    }
    result
}

// ─── GNOME D-Bus capture ─────────────────────────────────────────────────────

impl ScreenshotCapturerSpecific for GnomeScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
        #[cfg(target_os = "linux")]
        {
            let temp_path = format!(
                "{}/gnome_ss_{}.png",
                std::env::temp_dir().to_string_lossy(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
            );

            let res = tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(async {
                    let conn = zbus::Connection::session().await
                        .map_err(|e| e.to_string())?;
                    let proxy = GNOMEScreenshotProxy::new(&conn).await
                        .map_err(|e| e.to_string())?;

                    tokio::time::timeout(
                        std::time::Duration::from_millis(5000),
                        proxy.screenshot(false, false, &temp_path),
                    ).await.map_err(|e| e.to_string())
                })
            });

            if let Ok(Ok((success, path))) = res {
                if success {
                    if let Ok(img) = screenshots::image::open(&path) {
                        if let Some(webp) = to_webp_buffer(&img) {
                            let _ = std::fs::remove_file(&path);
                            return Ok(vec![webp]);
                        }
                    }
                    let _ = std::fs::remove_file(&path);
                }
            }
            Err("GNOME Shell D-Bus screenshot failed".to_string())
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err("GNOME D-Bus not supported on Windows/macOS".to_string())
        }
    }
}

// ─── Grim capture ────────────────────────────────────────────────────────────

impl ScreenshotCapturerSpecific for GrimScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
        let temp_path = std::env::temp_dir()
            .join(format!("grim_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("grim")
            .arg(&temp_str)
            .output()
            .map_err(|e| format!("Grim launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(webp) = to_webp_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(vec![webp]);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err(format!("Grim capture failed: {}", String::from_utf8_lossy(&output.stderr)))
    }
}

// ─── gnome-screenshot CLI capture ────────────────────────────────────────────

impl ScreenshotCapturerSpecific for GnomeScreenshotCliCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
        let temp_path = std::env::temp_dir()
            .join(format!("gnome_cli_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("gnome-screenshot")
            .args(["-f", &temp_str])
            .output()
            .map_err(|e| format!("gnome-screenshot CLI launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(webp) = to_webp_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(vec![webp]);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err(format!("gnome-screenshot CLI failed: {}", String::from_utf8_lossy(&output.stderr)))
    }
}

// ─── Spectacle CLI capture (KDE Plasma) ──────────────────────────────────────

impl ScreenshotCapturerSpecific for SpectacleScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
        let temp_path = std::env::temp_dir()
            .join(format!("spectacle_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        // -b = background (no GUI window), -n = no notification, -o = output path
        let output = std::process::Command::new("spectacle")
            .args(["-b", "-n", "-o", &temp_str])
            .output()
            .map_err(|e| format!("Spectacle launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(webp) = to_webp_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(vec![webp]);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err(format!("Spectacle capture failed: {}", String::from_utf8_lossy(&output.stderr)))
    }
}

// ─── Scrot CLI capture (X11 legacy) ──────────────────────────────────────────

impl ScreenshotCapturerSpecific for ScrotScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
        let temp_path = std::env::temp_dir()
            .join(format!("scrot_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("scrot")
            .arg(&temp_str)
            .output()
            .map_err(|e| format!("Scrot launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(webp) = to_webp_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(vec![webp]);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err(format!("Scrot capture failed: {}", String::from_utf8_lossy(&output.stderr)))
    }
}

// ─── Main fallback chain ──────────────────────────────────────────────────────

/// Tries each screenshot backend in priority order, returning on first success.
///
/// Fallback order (highest priority first):
///   1. Portal      (xdg-desktop-portal — universal on all Wayland compositors)
///   2. GnomeDBus   (org.gnome.Shell.Screenshot — GNOME-specific)
///   3. Grim        (wlroots: Sway, Hyprland, etc.)
///   4. GnomeCLI    (gnome-screenshot binary — GNOME X11/Wayland)
///   5. Spectacle   (KDE Plasma Wayland + X11)
///   6. Scrot       (X11 legacy: Debian/Ubuntu/Arch minimal)
///   7. CrateShot   (screenshots crate — cross-platform, works on X11)
pub fn capture_screen_with_fallbacks(blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
    let caps = permissions::get_capabilities();
    let mut errors = Vec::new();

    let candidates: Vec<(Arc<dyn ScreenshotCapturerSpecific>, &'static str, bool)> = vec![
        (Arc::new(PortalScreenshotCapturer::new()),   "Screenshot_Portal",            caps.portal_available),
        (Arc::new(GnomeScreenshotCapturer::new()),    "Screenshot_GnomeDBus",         caps.gnome_shell_screenshot_available),
        (Arc::new(GrimScreenshotCapturer::new()),     "Screenshot_Grim",              is_command_available("grim")),
        (Arc::new(GnomeScreenshotCliCapturer::new()), "Screenshot_GnomeScreenshotCli",is_command_available("gnome-screenshot")),
        (Arc::new(SpectacleScreenshotCapturer::new()),"Screenshot_Spectacle",         is_command_available("spectacle")),
        (Arc::new(ScrotScreenshotCapturer::new()),    "Screenshot_Scrot",             is_command_available("scrot")),
        (Arc::new(crate::tracker::common::screenshot_crate::CrateScreenshotCapturer::new()),
                                                      "Screenshot_ScreenshotsCrate",  true),
    ];

    for (plugin, name, is_ok) in candidates {
        if is_ok {
            log_event(&format!("ScreenshotManager: Trying {}", name));
            match plugin.capture(blur_factor) {
                Ok(data) => {
                    log_event(&format!("ScreenshotManager: Success via {}", name));
                    return Ok(data);
                }
                Err(err) => {
                    let msg = format!("{}: {}", name, err);
                    log_event(&format!("ScreenshotManager: {} failed → next fallback", msg));
                    errors.push(msg);
                }
            }
        } else {
            log_event(&format!("ScreenshotManager: Skipping {} (unavailable)", name));
        }
    }

    let all_errs = errors.join("; ");
    log_event(&format!("ScreenshotManager: All methods exhausted. Errors: {}", all_errs));
    Err(format!("All screenshot methods failed: {}", all_errs))
}
