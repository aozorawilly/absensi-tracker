use std::sync::Arc;
use crate::tracker::TrackerPlugin;

pub mod idle;
pub mod active_window;
pub mod mouse;
pub mod browser;
pub mod app_name;

pub fn active_plugins(ext_state: Arc<crate::server::ExtensionState>, record_activity: bool, track_apps_urls: bool) -> Vec<Arc<dyn TrackerPlugin>> {
    let mut plugins: Vec<Arc<dyn TrackerPlugin>> = Vec::new();

    // Idle and Screenshots are always active
    plugins.push(Arc::new(idle::WindowsIdleTracker::new()));
    plugins.push(Arc::new(crate::tracker::common::screenshot_crate::CrateScreenshotCapturer::new()));

    if record_activity {
        plugins.push(Arc::new(crate::tracker::common::keyboard_device_query::DeviceQueryKeyboardTracker::new()));
        plugins.push(Arc::new(mouse::WindowsMouseTracker::new()));
    }

    if track_apps_urls {
        plugins.push(Arc::new(active_window::WindowsActiveWindowTracker::new()));
        plugins.push(Arc::new(browser::WindowsBrowserTracker::new(ext_state)));
    }

    plugins
}
