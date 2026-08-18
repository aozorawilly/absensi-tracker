use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use device_query::{DeviceQuery, DeviceState};

pub struct DeviceQueryKeyboardTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl DeviceQueryKeyboardTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for DeviceQueryKeyboardTracker {
    fn name(&self) -> &'static str {
        "Keyboard_DeviceQuery"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        80
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.session == "x11" || caps.session == "windows" || caps.session == "macos"
    }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let running_clone = self.running.clone();
        let tx_clone = tx.clone();

        let handle = std::thread::spawn(move || {
            let device_state = DeviceState::new();
            let mut last_keys = Vec::new();
            while running_clone.load(Ordering::SeqCst) {
                let keys = device_state.get_keys();
                let mut press_count = 0;
                for &k in &keys {
                    if !last_keys.contains(&k) {
                        press_count += 1;
                    }
                }
                if press_count > 0 {
                    let _ = tx_clone.send(TrackerEvent::KeyboardActive(press_count));
                }
                last_keys = keys;
                std::thread::sleep(std::time::Duration::from_millis(200));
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
