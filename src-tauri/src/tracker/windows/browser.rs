use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct WindowsBrowserTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    ext_state: Arc<crate::server::ExtensionState>,
}

impl WindowsBrowserTracker {
    pub fn new(ext_state: Arc<crate::server::ExtensionState>) -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
            ext_state,
        }
    }
}

impl TrackerPlugin for WindowsBrowserTracker {
    fn name(&self) -> &'static str {
        "Browser_URL_Tracker_Windows"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        100
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.session == "windows"
    }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let running_clone = self.running.clone();
        let tx_clone = tx.clone();
        let ext_state_clone = self.ext_state.clone();

        let handle = std::thread::spawn(move || {
            #[cfg(target_os = "windows")]
            unsafe {
                let _ = windows_sys::Win32::System::Com::CoInitializeEx(
                    std::ptr::null(),
                    windows_sys::Win32::System::Com::COINIT_MULTITHREADED as u32
                );
            }

            let mut last_reported_url = String::new();

            while running_clone.load(Ordering::SeqCst) {
                let mut url_found = get_windows_browser_url();

                // 2. Try Extension socket fallback
                if url_found.is_none() {
                    url_found = crate::tracker::common::browser_extension::poll_extension_url(&ext_state_clone);
                }

                if let Some(url) = url_found {
                    if url != last_reported_url {
                        let _ = tx_clone.send(TrackerEvent::URLChanged { 
                            url: url.clone(), 
                            source: crate::tracker::TrackerSource::Extension 
                        });
                        last_reported_url = url;
                    }
                }

                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });

        *self.thread.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        if let Some(h) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = h.join();
        }
        Ok(())
    }
}

fn get_windows_browser_url() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use uiautomation::UIAutomation;
        use uiautomation::types::UIProperty;

        let automation = UIAutomation::new().ok()?;
        let root = automation.get_root_element().ok()?;
        
        // 1. Try finding by Name (Quickest)
        let matcher = automation.create_matcher()
            .from(root.clone())
            .timeout(200)
            .depth(8)
            .name("Address and search bar");
        
        if let Ok(element) = matcher.find_first() {
            if let Ok(v) = element.get_property_value(UIProperty::ValueValue) {
                let val = v.get_string().unwrap_or_default();
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }

        // 2. Fallback
        let all_elements = automation.create_matcher()
            .from(root.clone())
            .timeout(500)
            .depth(20)
            .find_all();

        if let Ok(elements) = all_elements {
            for element in &elements {
                let name = element.get_name().unwrap_or_default();
                let id = if let Ok(v) = element.get_property_value(UIProperty::AutomationId) {
                    v.get_string().unwrap_or_else(|_| v.to_string())
                } else {
                    "".to_string()
                };

                let n_low = name.to_lowercase();
                let id_low = id.to_lowercase();

                let is_address_bar = id_low == "urlbar-input"
                    || id_low == "urlbar"
                    || id_low == "addressedit61"
                    || id_low == "address-edit-box"
                    || n_low == "search or enter address"
                    || n_low == "address and search bar";

                if is_address_bar {
                    if let Ok(v) = element.get_property_value(UIProperty::ValueValue) {
                        let mut val = v.get_string().unwrap_or_default();
                        if val.starts_with("STRING(") && val.ends_with(")") {
                            val = val.trim_start_matches("STRING(").trim_end_matches(')').to_string();
                        }
                        if !val.is_empty() && (val.contains(".") || val.contains("://") || val.starts_with("localhost") || val.starts_with("127.0.0.1")) {
                            return Some(val);
                        }
                    }
                }
            }
        }
    }
    None
}
