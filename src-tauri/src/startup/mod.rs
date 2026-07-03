use crate::logging::log_event;
use crate::persistence::PersistenceManager;
use tauri::Manager;

pub struct StartupManager;

impl StartupManager {
    pub fn decide_window_behavior(app: &mut tauri::App) {
        let args: Vec<String> = std::env::args().collect();
        let is_autostart = args.iter().any(|arg| arg == "--minimized");

        let pm = PersistenceManager::new(app.handle());
        let start_minimized = if is_autostart {
            pm.load_state().map(|s| s.start_minimized).unwrap_or(false)
        } else {
            false
        };

        let window = app.get_webview_window("main")
            .expect("CRITICAL: Main window label 'main' not found in config.");

        if start_minimized {
            let _ = window.hide();
            log_event("Application started minimized to tray.");
        } else {
            if is_autostart {
                let w_clone = window.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    let _ = w_clone.show();
                    let _ = w_clone.unminimize();
                    let _ = w_clone.set_focus();

                    if !w_clone.is_visible().unwrap_or(false) {
                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                        let _ = w_clone.show();
                        let _ = w_clone.unminimize();
                        let _ = w_clone.set_focus();
                    }
                    log_event("Application window shown at startup (autostart delayed).");
                });
            } else {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
                log_event("Application window shown at startup.");
            }
        }
    }
}
