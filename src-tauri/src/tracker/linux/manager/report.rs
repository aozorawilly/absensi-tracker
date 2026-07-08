use super::capability::{SystemCapabilities, CapabilityType, CapabilityState};

pub fn generate_capability_report(caps: &SystemCapabilities) -> String {
    let mut r = String::new();
    r.push_str("====================== LINUX CAPABILITY REPORT ======================\n");
    r.push_str(&format!("Session Type            : {}\n", caps.session));
    r.push_str(&format!("Desktop Environment     : {}\n", caps.desktop));
    r.push_str("---------------------------------------------------------------------\n");

    let items = [
        (CapabilityType::PortalScreenshot, "Portal Screenshot      "),
        (CapabilityType::GnomeShellScreenshot, "GNOME Shell DBus ss    "),
        (CapabilityType::GrimScreenshot, "Grim CLI tool          "),
        (CapabilityType::ScrotScreenshot, "Scrot CLI tool         "),
        (CapabilityType::KWinActiveWindow, "KWin DBus Active Window"),
        (CapabilityType::HyprlandActiveWindow, "Hyprland Active Window "),
        (CapabilityType::SwayActiveWindow, "Sway Active Window     "),
        (CapabilityType::GnomeActiveWindow, "GNOME Active Window DBus"),
        (CapabilityType::X11ActiveWindow, "X11 Active Window API  "),
        (CapabilityType::EvdevInput, "Evdev Input (/dev/input)"),
        (CapabilityType::DeviceQueryInput, "DeviceQuery Input Helper"),
        (CapabilityType::BrowserExtension, "Browser URL Extension  "),
    ];

    for (cap, label) in &items {
        let status_str = if let Some(status) = caps.capabilities.get(cap) {
            match status.state {
                CapabilityState::Supported => format!("[OK] (confidence={})", status.confidence),
                CapabilityState::Unsupported => {
                    let reason = status.reason.as_deref().unwrap_or("Unsupported context");
                    format!("[UNSUPPORTED] ({})", reason)
                }
                CapabilityState::Unknown => "[UNKNOWN] (not probed)".to_string(),
            }
        } else {
            "[UNKNOWN] (not probed)".to_string();
        };
        r.push_str(&format!("{} : {}\n", label, status_str));
    }
    r.push_str("=====================================================================\n");
    r
}
