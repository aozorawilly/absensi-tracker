use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use super::ActiveWindowInfo;

pub struct HyprlandActiveWindowBackend;

impl PlatformBackend<ActiveWindowInfo> for HyprlandActiveWindowBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "HyprlandActiveWindow",
            priority: 90,
            api_version: 1,
            supported_platforms: &["wayland"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::HyprlandActiveWindow) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        90
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<ActiveWindowInfo, BackendError> {
        let output = std::process::Command::new("hyprctl")
            .args(["activewindow", "-j"])
            .output()
            .map_err(|e| BackendError::Unknown(format!("Hyprland Controller launch failed: {}", e)))?;

        if output.status.success() {
            let json_str = String::from_utf8_lossy(&output.stdout);
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json_str) {
                let app = parsed["class"].as_str().unwrap_or("unknown").to_string();
                let title = parsed["title"].as_str().unwrap_or("unknown").to_string();
                return Ok(ActiveWindowInfo { app, title });
            }
        }
        Err(BackendError::Unknown("Hyprland active window fetch failed".to_string()))
    }
}
