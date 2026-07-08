use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use super::ActiveWindowInfo;

pub struct KWinActiveWindowBackend;

impl PlatformBackend<ActiveWindowInfo> for KWinActiveWindowBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "KWinActiveWindow",
            priority: 95,
            api_version: 1,
            supported_platforms: &["wayland", "x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::KWinActiveWindow) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        95
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<ActiveWindowInfo, BackendError> {
        let rt = tokio::runtime::Runtime::new().map_err(|e| BackendError::Unknown(e.to_string()))?;
        let conn = rt.block_on(async { zbus::Connection::session().await }).map_err(|_| BackendError::ServiceUnavailable)?;

        // Queries KWin DBus active window properties
        let res = rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_millis(500), conn.call_method(
                Some("org.kde.KWin"),
                "/org/kde/KWin",
                Some("org.kde.KWin"),
                "activeWindow",
                &(),
            )).await
        });

        match res {
            Ok(Ok(reply)) => {
                let window_title: String = reply.body().deserialize().unwrap_or_else(|_| "KDE Window".to_string());
                Ok(ActiveWindowInfo {
                    app: "KDE Plasma".to_string(),
                    title: window_title,
                })
            }
            Ok(Err(e)) => Err(BackendError::Unknown(format!("KWin D-Bus request error: {}", e))),
            Err(_) => Err(BackendError::Timeout),
        }
    }
}
