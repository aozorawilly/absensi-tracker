use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct WindowsIdleTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl WindowsIdleTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for WindowsIdleTracker {
    fn name(&self) -> &'static str {
        "Idle_Windows"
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
        #[allow(unused_variables)]
        let tx_clone = tx.clone();

        let handle = std::thread::spawn(move || {
            while running_clone.load(Ordering::SeqCst) {
                #[cfg(target_os = "windows")]
                {
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
                    let mut lii = LASTINPUTINFO {
                        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                        dwTime: 0,
                    };
                    unsafe {
                        if GetLastInputInfo(&mut lii) != 0 {
                            let now_ms = windows_sys::Win32::System::SystemInformation::GetTickCount64();
                            let idle_secs = (now_ms.saturating_sub(lii.dwTime as u64) / 1000) as u32;
                            let _ = tx_clone.send(TrackerEvent::IdleUpdated(idle_secs));
                        }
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
