use crate::logging::log_event;
use tauri::{AppHandle, Manager, Emitter};
use tauri_plugin_notification::NotificationExt;

pub fn dispatch_idle_alert(app_handle: &AppHandle, idle_mins: i32) {
    let window = app_handle.get_webview_window("main");
    let is_visible = window.map(|w| w.is_visible().unwrap_or(false)).unwrap_or(false);

    if is_visible {
        // Emit event to frontend so it can display the modal popup
        let _ = app_handle.emit("show-idle-prompt", idle_mins);
        log_event("Idle alert dispatched: show-idle-prompt emitted to frontend modal.");
    } else {
        // Post native OS tray notification instead of forcing window to show
        let msg = format!("Anda telah idle selama {} menit.", idle_mins);
        if let Err(e) = app_handle.notification()
            .builder()
            .title("Absensi Tracker")
            .body(msg)
            .show()
        {
            log_event(&format!("Failed to post native idle notification: {}", e));
        } else {
            log_event("Native idle notification posted to OS tray.");
        }
    }
}
