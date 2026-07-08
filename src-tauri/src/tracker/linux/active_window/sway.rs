use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use super::ActiveWindowInfo;

pub struct SwayActiveWindowBackend;

impl PlatformBackend<ActiveWindowInfo> for SwayActiveWindowBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "SwayActiveWindow",
            priority: 90,
            api_version: 1,
            supported_platforms: &["wayland"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::SwayActiveWindow) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        90
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<ActiveWindowInfo, BackendError> {
        let output = std::process::Command::new("swaymsg")
            .args(["-t", "get_tree"])
            .output()
            .map_err(|e| BackendError::Unknown(format!("SwayMsg launch failed: {}", e)))?;

        if output.status.success() {
            let json_str = String::from_utf8_lossy(&output.stdout);
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json_str) {
                // Find focused node in Sway tree structure
                if let Some((app, title)) = find_sway_focused_window(&parsed) {
                    return Ok(ActiveWindowInfo { app, title });
                }
            }
        }
        Err(BackendError::Unknown("Sway active window query failed".to_string()))
    }
}

fn find_sway_focused_window(node: &serde_json::Value) -> Option<(String, String)> {
    if node["focused"].as_bool().unwrap_or(false) {
        let app = node["name"]
            .as_str()
            .unwrap_or_else(|| node["app_id"].as_str().unwrap_or("unknown"))
            .to_string();
        let title = node["name"].as_str().unwrap_or("unknown").to_string();
        return Some((app, title));
    }
    if let Some(nodes) = node["nodes"].as_array() {
        for n in nodes {
            if let Some(res) = find_sway_focused_window(n) {
                return Some(res);
            }
        }
    }
    if let Some(nodes) = node["floating_nodes"].as_array() {
        for n in nodes {
            if let Some(res) = find_sway_focused_window(n) {
                return Some(res);
            }
        }
    }
    None
}
