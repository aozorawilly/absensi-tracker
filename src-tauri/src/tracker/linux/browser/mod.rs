pub mod extension;

use std::sync::Arc;
use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendContext, BackendError};
use crate::tracker::linux::manager::backend_selector::{BackendSelector, SelectorMetricsStore};

pub fn get_browser_selector(
    metrics_store: Arc<SelectorMetricsStore>,
    ext_state: Arc<crate::server::ExtensionState>,
) -> BackendSelector<String> {
    let backends: Vec<Arc<dyn PlatformBackend<String>>> = vec![
        Arc::new(extension::ExtensionBrowserBackend::new(ext_state)),
    ];
    BackendSelector::new(backends, metrics_store)
}
