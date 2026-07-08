use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use super::ActiveWindowInfo;

pub struct X11ActiveWindowBackend;

impl PlatformBackend<ActiveWindowInfo> for X11ActiveWindowBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "X11ActiveWindow",
            priority: 100,
            api_version: 1,
            supported_platforms: &["x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::X11ActiveWindow) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        100
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<ActiveWindowInfo, BackendError> {
        match active_win_pos_rs::get_active_window() {
            Ok(win) => {
                let app = win.process_path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                Ok(ActiveWindowInfo {
                    app,
                    title: win.title,
                })
            }
            Err(e) => Err(BackendError::Unknown(format!("X11 active window read error: {:?}", e))),
        }
    }
}
