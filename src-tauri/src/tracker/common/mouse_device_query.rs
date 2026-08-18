use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use device_query::{DeviceQuery, DeviceState};

#[cfg(not(target_os = "windows"))]
pub struct DeviceQueryMouseTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

#[cfg(not(target_os = "windows"))]
impl DeviceQueryMouseTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

#[cfg(not(target_os = "windows"))]
impl TrackerPlugin for DeviceQueryMouseTracker {
    fn name(&self) -> &'static str {
        "Mouse_DeviceQuery"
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
            let mut last_mouse = device_state.get_mouse();
            
            while running_clone.load(Ordering::SeqCst) {
                let mouse = device_state.get_mouse();
                let mut clicks = 0;
                let mut moves = 0;

                // Compare buttons
                for (btn_idx, &pressed) in mouse.button_pressed.iter().enumerate() {
                    if pressed && (btn_idx >= last_mouse.button_pressed.len() || !last_mouse.button_pressed[btn_idx]) {
                        clicks += 1;
                    }
                }
                
                // Compare coords
                if mouse.coords != last_mouse.coords {
                    moves = 1;
                }

                if clicks > 0 || moves > 0 {
                    let _ = tx_clone.send(TrackerEvent::MouseActive { clicks, moves });
                }

                last_mouse = mouse;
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
