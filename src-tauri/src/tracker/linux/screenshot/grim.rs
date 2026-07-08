use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};

pub struct GrimScreenshotBackend;

impl PlatformBackend<Vec<u8>> for GrimScreenshotBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "GrimScreenshot",
            priority: 80,
            api_version: 1,
            supported_platforms: &["wayland"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::GrimScreenshot) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        80
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<Vec<u8>, BackendError> {
        let temp_path = std::env::temp_dir().join(format!("grim_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("grim")
            .arg(&temp_str)
            .output()
            .map_err(|e| BackendError::Unknown(format!("Grim launch failed: {}", e)))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                let mut jpeg_data = Vec::new();
                let mut encoder = screenshots::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_data, 60);
                if encoder.encode_image(&img).is_ok() {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(jpeg_data);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err(BackendError::Unknown("Grim screenshot capture compiled failed".to_string()))
    }
}
