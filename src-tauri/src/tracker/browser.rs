use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::logging::log_event;
use regex::Regex;

pub struct BrowserUrlTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    ext_state: Arc<crate::server::ExtensionState>,
}

impl BrowserUrlTracker {
    pub fn new(ext_state: Arc<crate::server::ExtensionState>) -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
            ext_state,
        }
    }
}

impl TrackerPlugin for BrowserUrlTracker {
    fn name(&self) -> &'static str {
        "Browser_URL_Tracker"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        100
    }

    fn is_supported(&self, _caps: &SystemCapabilities) -> bool {
        true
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
                let mut url_found = None;

                // 1. Try Windows UIAutomation if on Windows
                #[cfg(target_os = "windows")]
                {
                    url_found = get_windows_browser_url();
                }

                // 2. Try Extension socket fallback for both Windows & Linux
                if url_found.is_none() {
                    let mut ext_guard = ext_state_clone.current_url.lock().unwrap();
                    if let Some(payload) = ext_guard.as_ref() {
                        // Check if payload is fresh (last 5 seconds)
                        if let Some(ts) = payload.timestamp {
                            if (chrono::Local::now() - ts).num_seconds() <= 5 {
                                url_found = Some(payload.url.clone());
                            }
                        }
                    }
                }

                if let Some(url) = url_found {
                    if url != last_reported_url {
                        let _ = tx_clone.send(TrackerEvent::URLChanged(url.clone()));
                        last_reported_url = url;
                    }
                }

                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });

        *self.thread.lock().unwrap() = Some(handle);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn get_windows_browser_url() -> Option<String> {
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
                    if !val.is_empty() && (val.contains(".") || val.contains("://")) {
                        return Some(val);
                    }
                }
            }
        }
    }

    None
}
