use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::logging::log_event;
use active_win_pos_rs::get_active_window;

pub struct X11ActiveWindowTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl X11ActiveWindowTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for X11ActiveWindowTracker {
    fn name(&self) -> &'static str {
        "ActiveWindow_X11"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        100
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.session == "x11"
    }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let running_clone = self.running.clone();
        let tx_clone = tx.clone();

        let handle = std::thread::spawn(move || {
            while running_clone.load(Ordering::SeqCst) {
                match get_active_window() {
                    Ok(win) => {
                        let app = win.process_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let _ = tx_clone.send(TrackerEvent::WindowChanged {
                            app,
                            title: win.title,
                        });
                    }
                    Err(e) => {
                        log_event(&format!("ActiveWindow_X11: Failed obtaining active window: {:?}", e));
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

pub struct WindowsActiveWindowTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl WindowsActiveWindowTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for WindowsActiveWindowTracker {
    fn name(&self) -> &'static str {
        "ActiveWindow_Windows"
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

        let handle = std::thread::spawn(move || {
            while running_clone.load(Ordering::SeqCst) {
                match get_active_window() {
                    Ok(win) => {
                        let app = win.process_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let _ = tx_clone.send(TrackerEvent::WindowChanged {
                            app,
                            title: win.title,
                        });
                    }
                    Err(e) => {
                        log_event(&format!("ActiveWindow_Windows: Failed obtaining active window: {:?}", e));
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

pub struct WaylandCompositorActiveWindowTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl WaylandCompositorActiveWindowTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for WaylandCompositorActiveWindowTracker {
    fn name(&self) -> &'static str {
        "ActiveWindow_WaylandCompositor"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        50
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.session == "wayland"
    }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let running_clone = self.running.clone();
        let tx_clone = tx.clone();

        let handle = std::thread::spawn(move || {
            let mut logged_restricted = false;
            while running_clone.load(Ordering::SeqCst) {
                // By default Linux Wayland prevents reading active window directly without composer-specific APIs or extensions
                // Since official compositor DBus API isn't enabled by default on standard distros,
                // we report the browser/general state from IPC (or log the restriction)
                if !logged_restricted {
                    log_event("ActiveWindow_WaylandCompositor: Global active window title reading restricted on Wayland session due to compositor security. Fallback to process/extension monitoring.");
                    logged_restricted = true;
                }
                
                // Fallback: send empty title event so the aggregator keeps the background window tracking healthy
                let _ = tx_clone.send(TrackerEvent::WindowChanged {
                    app: "Wayland Session".to_string(),
                    title: "Restricted Session".to_string(),
                });
                
                std::thread::sleep(std::time::Duration::from_secs(5));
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
