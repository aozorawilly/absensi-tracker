use crate::logging::log_event;
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize)]
pub struct SystemCapabilities {
    pub session: String,                 // "x11", "wayland", "windows", "macos", "unknown"
    pub desktop: String,                 // "gnome", "kde", "sway", "hyprland", "xfce", "other", "windows", "macos"
    pub portal_available: bool,
    pub gnome_idle_available: bool,
    pub screensaver_available: bool,
    pub evdev_available: bool,
    pub evdev_permission: bool,
    pub active_window_supported: bool,   // true for Windows/X11
    pub screenshot_supported: bool,
    pub browser_extension_connected: bool,
}

static CAPABILITIES: OnceLock<SystemCapabilities> = OnceLock::new();

pub fn get_capabilities() -> &'static SystemCapabilities {
    CAPABILITIES.get_or_init(detect_capabilities)
}

fn detect_capabilities() -> SystemCapabilities {
    log_event("Permissions: Initiating dynamic capability detection...");

    let mut caps = SystemCapabilities {
        session: "unknown".to_string(),
        desktop: "other".to_string(),
        portal_available: false,
        gnome_idle_available: false,
        screensaver_available: false,
        evdev_available: false,
        evdev_permission: false,
        active_window_supported: false,
        screenshot_supported: false,
        browser_extension_connected: false,
    };

    #[cfg(target_os = "windows")]
    {
        caps.session = "windows".to_string();
        caps.desktop = "windows".to_string();
        caps.active_window_supported = true;
        caps.screenshot_supported = true;
    }

    #[cfg(target_os = "macos")]
    {
        caps.session = "macos".to_string();
        caps.desktop = "macos".to_string();
        caps.active_window_supported = true;
        caps.screenshot_supported = true;
    }

    #[cfg(target_os = "linux")]
    {
        // 1. Detect Session
        let session_env = std::env::var("XDG_SESSION_TYPE")
            .unwrap_or_default()
            .to_lowercase();
        let wayland_display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
        let display = std::env::var("DISPLAY").unwrap_or_default();

        if session_env == "wayland" || !wayland_display.is_empty() {
            caps.session = "wayland".to_string();
        } else if session_env == "x11" || !display.is_empty() {
            caps.session = "x11".to_string();
        }

        // 2. Detect Desktop Environment
        let de_env = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase();
        if de_env.contains("gnome") {
            caps.desktop = "gnome".to_string();
        } else if de_env.contains("kde") {
            caps.desktop = "kde".to_string();
        } else if de_env.contains("sway") {
            caps.desktop = "sway".to_string();
        } else if de_env.contains("hyprland") {
            caps.desktop = "hyprland".to_string();
        } else if de_env.contains("xfce") {
            caps.desktop = "xfce".to_string();
        }

        // 3. Active Window capability
        if caps.session == "x11" {
            caps.active_window_supported = true;
        } else {
            // Under Wayland, active window is limited unless compositor-specific protocols are exposed
            caps.active_window_supported = false;
        }

        // 4. Test D-Bus Services (Portal, Mutter Idle, ScreenSaver)
        // Execute D-Bus probes within 1-second timeout limits
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let _ = tokio::time::timeout(std::time::Duration::from_millis(1000), async {
                if let Ok(conn) = zbus::Connection::session().await {
                    // Check org.freedesktop.portal.Desktop
                    if conn.call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus"),
                        "NameHasOwner",
                        &("org.freedesktop.portal.Desktop",),
                    ).await.map(|r: zbus::message::Message| r.body().deserialize::<bool>().unwrap_or(false)).unwrap_or(false) {
                        caps.portal_available = true;
                    }

                    // Check Mutter Idle Monitor
                    if conn.call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus"),
                        "NameHasOwner",
                        &("org.gnome.Mutter.IdleMonitor",),
                    ).await.map(|r: zbus::message::Message| r.body().deserialize::<bool>().unwrap_or(false)).unwrap_or(false) {
                        caps.gnome_idle_available = true;
                    }

                    // Check org.freedesktop.ScreenSaver
                    if conn.call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus"),
                        "NameHasOwner",
                        &("org.freedesktop.ScreenSaver",),
                    ).await.map(|r: zbus::message::Message| r.body().deserialize::<bool>().unwrap_or(false)).unwrap_or(false) {
                        caps.screensaver_available = true;
                    }
                }
            }).await;
        });

        // 5. Check evdev permissions
        if let Ok(entries) = std::fs::read_dir("/dev/input") {
            caps.evdev_available = true;
            let mut matched_readable = false;
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("event") {
                    if let Ok(_f) = std::fs::File::open(entry.path()) {
                        matched_readable = true;
                        break;
                    }
                }
            }
            caps.evdev_permission = matched_readable;
        }

        // 6. Check Screenshot Support
        caps.screenshot_supported = caps.portal_available 
            || caps.gnome_idle_available // Gnome screenshot shares services
            || is_command_available("grim")
            || is_command_available("gnome-screenshot")
            || is_command_available("spectacle")
            || is_command_available("scrot");
    }

    log_event(&format!(
        "Permissions Report: [Session={}] [DE={}] [Portal={}] [MutterIdle={}] [ScreenSaver={}] [evdevAvailable={}] [evdevPermission={}] [ActiveWinSupported={}] [ScreenshotSupported={}]",
        caps.session,
        caps.desktop,
        caps.portal_available,
        caps.gnome_idle_available,
        caps.screensaver_available,
        caps.evdev_available,
        caps.evdev_permission,
        caps.active_window_supported,
        caps.screenshot_supported
    ));

    caps
}

#[allow(dead_code)]
fn is_command_available(_cmd: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("which")
            .arg(_cmd)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}
