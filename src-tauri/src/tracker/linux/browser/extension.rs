use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{SystemCapabilitiesSnapshot, CapabilityType, CapabilityState};
use std::sync::Arc;

pub struct ExtensionBrowserBackend {
    ext_state: Arc<crate::server::ExtensionState>,
}

impl ExtensionBrowserBackend {
    pub fn new(ext_state: Arc<crate::server::ExtensionState>) -> Self {
        Self { ext_state }
    }
}

impl PlatformBackend<String> for ExtensionBrowserBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "ExtensionURLTracking",
            priority: 100,
            api_version: 1,
            supported_platforms: &["wayland", "x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::BrowserExtension) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        100
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<String, BackendError> {
        let guard = self.ext_state.current_url.lock().unwrap();
        if let Some(payload) = guard.as_ref() {
            if let Some(ts) = payload.timestamp {
                if (chrono::Local::now() - ts).num_seconds() <= 5 {
                    return Ok(payload.url.clone());
                }
            }
        }
        Err(BackendError::ServiceUnavailable)
    }
}
