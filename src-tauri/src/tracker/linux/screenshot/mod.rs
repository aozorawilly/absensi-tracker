pub mod portal;
pub mod gnome_dbus;
pub mod grim;
pub mod scrot;

use std::sync::Arc;
use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError};
use crate::tracker::linux::manager::backend_selector::{BackendSelector, SelectorMetricsStore};
use crate::tracker::linux::manager::capability::SystemCapabilitiesSnapshot;

pub fn get_screenshot_selector(metrics_store: Arc<SelectorMetricsStore>) -> BackendSelector<Vec<u8>> {
    let backends: Vec<Arc<dyn PlatformBackend<Vec<u8>>>> = vec![
        Arc::new(portal::PortalScreenshotBackend),
        Arc::new(gnome_dbus::GnomeDBusScreenshotBackend),
        Arc::new(grim::GrimScreenshotBackend),
        Arc::new(scrot::ScrotScreenshotBackend),
    ];
    BackendSelector::new(backends, metrics_store)
}
