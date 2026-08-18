use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;


#[cfg(not(target_os = "windows"))]
pub struct BrowserUrlTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    ext_state: Arc<crate::server::ExtensionState>,
}

#[cfg(not(target_os = "windows"))]
impl BrowserUrlTracker {
    pub fn new(ext_state: Arc<crate::server::ExtensionState>) -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
            ext_state,
        }
    }
}

#[cfg(not(target_os = "windows"))]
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
            let mut last_reported_url = String::new();

            while running_clone.load(Ordering::SeqCst) {
                let url_found = crate::tracker::common::browser_extension::poll_extension_url(&ext_state_clone);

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


