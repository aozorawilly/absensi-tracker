pub mod evdev;
pub mod device_query;

use std::sync::Arc;
use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendContext, BackendError};
use crate::tracker::linux::manager::backend_selector::{BackendSelector, SelectorMetricsStore};

#[derive(Debug, Clone, serde::Serialize)]
pub struct MouseInputInfo {
    pub clicks: u32,
    pub moves: u32,
}

pub fn get_keyboard_selector(metrics_store: Arc<SelectorMetricsStore>) -> BackendSelector<u32> {
    let backends: Vec<Arc<dyn PlatformBackend<u32>>> = vec![
        Arc::new(evdev::EvdevKeyboardBackend::new()),
        Arc::new(device_query::DeviceQueryKeyboardBackend::new()),
    ];
    BackendSelector::new(backends, metrics_store)
}

pub fn get_mouse_selector(metrics_store: Arc<SelectorMetricsStore>) -> BackendSelector<MouseInputInfo> {
    let backends: Vec<Arc<dyn PlatformBackend<MouseInputInfo>>> = vec![
        Arc::new(evdev::EvdevMouseBackend::new()),
        Arc::new(device_query::DeviceQueryMouseBackend::new()),
    ];
    BackendSelector::new(backends, metrics_store)
}
