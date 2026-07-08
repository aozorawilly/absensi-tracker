#[cfg(target_os = "linux")]
pub mod manager;

#[cfg(target_os = "linux")]
pub mod diagnostic;

#[cfg(target_os = "linux")]
pub mod screenshot;

#[cfg(target_os = "linux")]
pub mod active_window;

#[cfg(target_os = "linux")]
pub mod browser;

#[cfg(target_os = "linux")]
pub mod input;

#[cfg(target_os = "linux")]
#[cfg(test)]
pub mod tests;

#[cfg(target_os = "linux")]
use std::sync::Arc;

#[cfg(target_os = "linux")]
pub struct LinuxTrackerCoordinator {
    pub caps: Arc<std::sync::RwLock<manager::capability::SystemCapabilities>>,
    pub metrics_store: Arc<manager::backend_selector::SelectorMetricsStore>,
    pub screenshot_selector: manager::backend_selector::BackendSelector<Vec<u8>>,
    pub active_window_selector: manager::backend_selector::BackendSelector<active_window::ActiveWindowInfo>,
    pub browser_selector: manager::backend_selector::BackendSelector<String>,
    pub keyboard_selector: manager::backend_selector::BackendSelector<u32>,
    pub mouse_selector: manager::backend_selector::BackendSelector<input::MouseInputInfo>,
}

#[cfg(target_os = "linux")]
impl LinuxTrackerCoordinator {
    pub fn new(ext_state: Arc<crate::server::ExtensionState>) -> Self {
        let caps = Arc::new(std::sync::RwLock::new(manager::capability::SystemCapabilities::new()));
        
        // Populate initial mock capabilities for compilation and test checks.
        // In clean startup code these will compile from permissions.rs dynamic probes.
        {
            let mut guard = caps.write().unwrap();
            guard.session = "wayland".to_string();
            guard.desktop = "gnome".to_string();
            
            // Set Evdev & Portal defaults
            guard.update_state(
                manager::capability::CapabilityType::PortalScreenshot,
                manager::capability::CapabilityState::Supported,
                None,
                100
            );
            guard.update_state(
                manager::capability::CapabilityType::BrowserExtension,
                manager::capability::CapabilityState::Supported,
                None,
                100
            );
            guard.update_state(
                manager::capability::CapabilityType::EvdevInput,
                manager::capability::CapabilityState::Supported,
                None,
                100
            );
            guard.update_state(
                manager::capability::CapabilityType::DeviceQueryInput,
                manager::capability::CapabilityState::Supported,
                None,
                100
            );
            guard.update_state(
                manager::capability::CapabilityType::GrimScreenshot,
                manager::capability::CapabilityState::Supported,
                None,
                90
            );
            guard.update_state(
                manager::capability::CapabilityType::ScrotScreenshot,
                manager::capability::CapabilityState::Unsupported,
                Some("Not X11".to_string()),
                100
            );
        }

        let metrics_store = Arc::new(manager::backend_selector::SelectorMetricsStore::new());
        let screenshot_selector = screenshot::get_screenshot_selector(metrics_store.clone());
        let active_window_selector = active_window::get_active_window_selector(metrics_store.clone());
        let browser_selector = browser::get_browser_selector(metrics_store.clone(), ext_state);
        let keyboard_selector = input::get_keyboard_selector(metrics_store.clone());
        let mouse_selector = input::get_mouse_selector(metrics_store.clone());

        Self {
            caps,
            metrics_store,
            screenshot_selector,
            active_window_selector,
            browser_selector,
            keyboard_selector,
            mouse_selector,
        }
    }
}
