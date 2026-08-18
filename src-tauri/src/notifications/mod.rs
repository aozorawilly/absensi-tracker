use crate::logging::log_event;
use tauri::{AppHandle, Manager, Emitter};

pub fn dispatch_idle_alert(app_handle: &AppHandle, idle_mins: i32) {
    if let Some(window) = app_handle.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        log_event("Idle alert: window unminimized, shown, and focused.");
    } else {
        log_event("Idle alert: main window handle not found, cannot force focus.");
    }

    let _ = app_handle.emit("show-idle-prompt", idle_mins);
    log_event("Idle alert dispatched: show-idle-prompt emitted to frontend modal.");
}
