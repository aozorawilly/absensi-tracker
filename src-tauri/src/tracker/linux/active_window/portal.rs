use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use super::ActiveWindowInfo;

pub struct PortalActiveWindowBackend;

impl PlatformBackend<ActiveWindowInfo> for PortalActiveWindowBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "PortalActiveWindow",
            priority: 40,
            api_version: 1,
            supported_platforms: &["wayland"],
        }
    }

    fn is_supported(&self, _caps: &SystemCapabilitiesSnapshot) -> bool {
        true // always supported as standard fallback on Wayland
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        40
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<ActiveWindowInfo, BackendError> {
        // Fallback Wayland restricted reporting
        Ok(ActiveWindowInfo {
            app: "Wayland Session".to_string(),
            title: "Restricted Session".to_string(),
        })
    }
}
