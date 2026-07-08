use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use crate::logging::log_event;

pub struct PortalScreenshotBackend;

impl PlatformBackend<Vec<u8>> for PortalScreenshotBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "PortalScreenshot",
            priority: 100,
            api_version: 1,
            supported_platforms: &["wayland", "x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::PortalScreenshot) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        100
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<Vec<u8>, BackendError> {
        let temp_path = std::env::temp_dir().join(format!("portal_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let rt = tokio::runtime::Runtime::new().map_err(|e| BackendError::Unknown(e.to_string()))?;
        let conn = rt.block_on(async { zbus::Connection::session().await }).map_err(|e| BackendError::ServiceUnavailable)?;

        // Execute DBus Screenshot Portal with a 3-second timeout
        let res = rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_millis(3000), conn.call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Screenshot"),
                "Screenshot",
                &("", std::collections::HashMap::<String, zbus::zvariant::Value>::new()),
            )).await
        });

        match res {
            Ok(Ok(_reply)) => {
                if let Ok(img) = screenshots::image::open(&temp_str) {
                    let mut jpeg_data = Vec::new();
                    let mut encoder = screenshots::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_data, 60);
                    if encoder.encode_image(&img).is_ok() {
                        let _ = std::fs::remove_file(&temp_str);
                        return Ok(jpeg_data);
                    }
                }
                let _ = std::fs::remove_file(&temp_str);
                Err(BackendError::Unknown("Failed converting portal PNG to JPEG".to_string()))
            }
            Ok(Err(e)) => Err(BackendError::Unknown(format!("Portal DBus error: {}", e))),
            Err(_) => Err(BackendError::Timeout),
        }
    }
}
