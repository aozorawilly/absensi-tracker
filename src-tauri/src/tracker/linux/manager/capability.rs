use std::collections::HashMap;
use std::sync::Arc;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum CapabilityType {
    PortalScreenshot,
    GnomeShellScreenshot,
    GrimScreenshot,
    ScrotScreenshot,
    KWinActiveWindow,
    HyprlandActiveWindow,
    SwayActiveWindow,
    GnomeActiveWindow,
    GenericWaylandPortalActiveWindow,
    X11ActiveWindow,
    BrowserExtension,
    EvdevInput,
    DeviceQueryInput,
    XInput2Input,
    LibinputInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CapabilityState {
    Supported,
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct CapabilityStatus {
    pub state: CapabilityState,
    pub reason: Option<String>,
    pub confidence: u32, // 0 to 100
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemCapabilities {
    pub session: String, // "x11", "wayland", "unknown"
    pub desktop: String, // "gnome", "kde", "sway", "hyprland", "xfce", "other"
    pub capabilities: HashMap<CapabilityType, CapabilityStatus>,
    pub version: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemCapabilitiesSnapshot {
    pub version: u64,
    pub session: String,
    pub desktop: String,
    pub capabilities: HashMap<CapabilityType, CapabilityStatus>,
}

impl SystemCapabilities {
    pub fn new() -> Self {
        Self {
            session: "unknown".to_string(),
            desktop: "other".to_string(),
            capabilities: HashMap::new(),
            version: 0,
        }
    }

    pub fn create_snapshot(&self) -> SystemCapabilitiesSnapshot {
        SystemCapabilitiesSnapshot {
            version: self.version,
            session: self.session.clone(),
            desktop: self.desktop.clone(),
            capabilities: self.capabilities.clone(),
        }
    }

    pub fn update_state(&mut self, cap: CapabilityType, state: CapabilityState, reason: Option<String>, confidence: u32) {
        let status = CapabilityStatus { state, reason, confidence };
        self.capabilities.insert(cap, status);
        self.version += 1;
    }
}
