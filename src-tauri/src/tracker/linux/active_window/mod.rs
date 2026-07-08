pub mod x11;
pub mod kwin;
pub mod hyprland;
pub mod sway;
pub mod portal;

use std::sync::Arc;
use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError};
use crate::tracker::linux::manager::backend_selector::{BackendSelector, SelectorMetricsStore};

#[derive(Debug, Clone, serde::Serialize)]
pub struct ActiveWindowInfo {
    pub app: String,
    pub title: String,
}

pub fn get_active_window_selector(metrics_store: Arc<SelectorMetricsStore>) -> BackendSelector<ActiveWindowInfo> {
    let backends: Vec<Arc<dyn PlatformBackend<ActiveWindowInfo>>> = vec![
        Arc::new(x11::X11ActiveWindowBackend),
        Arc::new(kwin::KWinActiveWindowBackend),
        Arc::new(hyprland::HyprlandActiveWindowBackend),
        Arc::new(sway::SwayActiveWindowBackend),
        Arc::new(portal::PortalActiveWindowBackend),
    ];
    BackendSelector::new(backends, metrics_store)
}
