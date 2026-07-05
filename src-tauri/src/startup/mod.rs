use crate::logging::log_event;
use crate::persistence::PersistenceManager;
use tauri::Manager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupMode {
    Manual,
    AutoStart,
}

#[derive(Debug, Clone, Copy)]
pub struct StartupPreferences {
    pub start_minimized: bool,
}

pub struct StartupManager;

impl StartupManager {
    pub fn detect_mode(_app: &tauri::AppHandle) -> StartupMode {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|arg| arg == "--minimized") {
            StartupMode::AutoStart
        } else {
            StartupMode::Manual
        }
    }

    pub fn load_preferences(app: &tauri::AppHandle) -> StartupPreferences {
        let pm = PersistenceManager::new(app);
        let start_minimized = pm.load_state().map(|s| s.start_minimized).unwrap_or(false);
        StartupPreferences { start_minimized }
    }

    pub fn apply_behavior(app: &tauri::AppHandle, mode: StartupMode, prefs: StartupPreferences) {
        let window = app.get_webview_window("main")
            .expect("CRITICAL: Main window label 'main' not found in config.");

        match mode {
            StartupMode::Manual => {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
                log_event("Application window shown at startup (normal launch).");
            }
            StartupMode::AutoStart => {
                if prefs.start_minimized {
                    let _ = window.hide();
                    log_event("Application started minimized to tray.");
                } else {
                    let w_clone = window.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                        let _ = w_clone.show();
                        let _ = w_clone.unminimize();
                        let _ = w_clone.set_focus();

                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                        let _ = w_clone.show();
                        let _ = w_clone.unminimize();
                        let _ = w_clone.set_focus();
                        log_event("Application window shown at startup (autostart delayed).");
                    });
                }
            }
        }
    }

    pub fn decide_window_behavior(app: &tauri::AppHandle) {
        let mode = Self::detect_mode(app);
        let prefs = Self::load_preferences(app);
        Self::apply_behavior(app, mode, prefs);
    }
}
