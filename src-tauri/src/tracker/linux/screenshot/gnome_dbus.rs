use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};

pub struct GnomeDBusScreenshotBackend;

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.gnome.Shell.Screenshot",
    default_service = "org.gnome.Shell.Screenshot",
    default_path = "/org/gnome/Shell/Screenshot"
)]
trait GNOMEScreenshot {
    fn screenshot(&self, include_cursor: bool, flash: bool, filename: &str) -> zbus::Result<(bool, String)>;
}

impl PlatformBackend<Vec<u8>> for GnomeDBusScreenshotBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "GnomeDBusScreenshot",
            priority: 90,
            api_version: 1,
            supported_platforms: &["wayland", "x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::GnomeShellScreenshot) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        90
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<Vec<u8>, BackendError> {
        let temp_path = format!("{}/gnome_ss.png", std::env::temp_dir().to_string_lossy());
        let rt = tokio::runtime::Runtime::new().map_err(|e| BackendError::Unknown(e.to_string()))?;
        let conn = rt.block_on(async { zbus::Connection::session().await }).map_err(|_| BackendError::ServiceUnavailable)?;
        
        let proxy = rt.block_on(async { GNOMEScreenshotProxy::new(&conn).await }).map_err(|e| BackendError::Unknown(e.to_string()))?;
        let res = rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_millis(2000), proxy.screenshot(true, false, &temp_path)).await
        });

        if let Ok(Ok((success, path))) = res {
            if success {
                if let Ok(img) = screenshots::image::open(&path) {
                    let mut jpeg_data = Vec::new();
                    let mut encoder = screenshots::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_data, 60);
                    if encoder.encode_image(&img).is_ok() {
                        let _ = std::fs::remove_file(&path);
                        return Ok(jpeg_data);
                    }
                }
                let _ = std::fs::remove_file(&path);
            }
        }
        Err(BackendError::Unknown("Gnome DBus screenshot execution failed".to_string()))
    }
}
