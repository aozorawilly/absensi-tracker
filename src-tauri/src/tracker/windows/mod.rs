use std::sync::Arc;
use crate::tracker::TrackerPlugin;

pub mod idle;
pub mod active_window;
pub mod mouse;
pub mod browser;
pub mod app_name;

pub fn active_plugins(ext_state: Arc<crate::server::ExtensionState>) -> Vec<Arc<dyn TrackerPlugin>> {
    vec![
        // Keyboard (Common)
        Arc::new(crate::tracker::common::keyboard_device_query::DeviceQueryKeyboardTracker::new()),

        // Mouse (Windows specific combining device_query and Win32 hook)
        Arc::new(mouse::WindowsMouseTracker::new()),

        // Idle (Windows specific)
        Arc::new(idle::WindowsIdleTracker::new()),

        // Active Window (Windows specific)
        Arc::new(active_window::WindowsActiveWindowTracker::new()),

        // Screenshots (Common - we use the Screenshots crate for Windows)
        Arc::new(crate::tracker::common::screenshot_crate::CrateScreenshotCapturer::new()),

        // Browser (Windows specific with common fallback)
        Arc::new(browser::WindowsBrowserTracker::new(ext_state)),
    ]
}
