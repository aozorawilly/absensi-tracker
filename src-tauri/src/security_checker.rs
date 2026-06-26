use std::env;
use crate::logging::log_event;

pub struct SecurityStatus {
    pub is_wayland: bool,
    pub is_isolated: bool,
    pub session_type: String,
}

pub fn check_session_security() -> SecurityStatus {
    let session_type = env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".to_string());
    let gdk_backend = env::var("GDK_BACKEND").unwrap_or_else(|_| "none".to_string());
    let qt_platform = env::var("QT_QPA_PLATFORM").unwrap_or_else(|_| "none".to_string());

    let is_wayland = session_type == "wayland";
    
    // Detection logic for XWayland bridge used to isolate the app
    // If the session is Wayland but the app is forced to X11/XCB, it's a bypass risk
    let is_isolated = is_wayland && (gdk_backend == "x11" || qt_platform == "xcb");

    if is_isolated {
        log_event("WARNING: Application is running in an isolated XWayland bridge on a Wayland session. Screenshot integrity may be compromised.");
    }

    SecurityStatus {
        is_wayland,
        is_isolated,
        session_type,
    }
}

pub fn verify_screenshot_integrity(
    width: u32, 
    height: u32, 
    image_data: &[u8],
    active_window: Option<&str>
) -> bool {
    // 1. Basic size check
    if width < 800 || height < 600 {
        log_event(&format!("SECURITY ALERT: Suspiciously small screenshot detected ({}x{}).", width, height));
        return false;
    }

    let is_looking_at_tracker = active_window
        .map(|t| t.to_lowercase().contains("absensi tracker") || t.to_lowercase().contains("app tracker"))
        .unwrap_or(false);

    // 2. Black pixel ratio check (Wayland-isolation detection)
    if let Ok(img) = screenshots::image::load_from_memory(image_data) {
        let rgb = img.to_rgba8();
        let mut black_pixels = 0;
        let step = 10;
        let mut sampled_total = 0;

        for (x, y, pixel) in rgb.enumerate_pixels() {
            if (x + y) % step == 0 {
                sampled_total += 1;
                if pixel[0] < 8 && pixel[1] < 8 && pixel[2] < 8 {
                    black_pixels += 1;
                }
            }
        }

        let black_ratio = (black_pixels as f64) / (sampled_total as f64);

        // --- INTELLIGENT BYPASS DETECTION ---
        // CASE A: High black ratio (> 85%) while looking at OTHER apps.
        // This is a 100% confirmed Wayland isolation bypass.
        if !is_looking_at_tracker && black_ratio > 0.85 {
            log_event(&format!(
                "SECURITY ALERT: Screenshot is {:.1}% black while active window is {:?}. Wayland-isolation confirmed.", 
                black_ratio * 100.0, active_window.unwrap_or("Unknown")
            ));
            return false;
        }

        // CASE B: Extremly high black ratio (> 98%) even when looking at tracker.
        // Could be a deliberate spoofing or a completely broken display session.
        if black_ratio > 0.98 {
            log_event("SECURITY ALERT: Screenshot is almost entirely black (>98%). Dropping as invalid proof.");
            return false;
        }
        
        // CASE C: The "Full Screen" Tracker Bypass.
        // If the screenshot is 100% full, but black_ratio is low and active_window is NOT tracker?
        // This means the user is working on another app but only the tracker is being captured.
        // We can't detect this easily without OCR, but the metadata alone (logged to DB) will expose them.
    }

    true
}
