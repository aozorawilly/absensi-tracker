use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(target_os = "linux")]
use crate::logging::log_event;

// 1. GNOME Mutter D-Bus Idle Monitor
pub struct MutterIdleTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl MutterIdleTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.gnome.Mutter.IdleMonitor",
    default_service = "org.gnome.Mutter.IdleMonitor",
    default_path = "/org/gnome/Mutter/IdleMonitor/Core"
)]
trait GNOMEIdleMonitor {
    fn get_idletime(&self) -> zbus::Result<u64>;
}

impl TrackerPlugin for MutterIdleTracker {
    fn name(&self) -> &'static str {
        "Idle_Mutter"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        100
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.gnome_idle_available
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        #[cfg(target_os = "linux")]
        let running_clone = self.running.clone();
        #[cfg(target_os = "linux")]
        let tx_clone = _tx.clone();

        let handle = std::thread::spawn(move || {
            #[cfg(target_os = "linux")]
            {
                let rt = match tokio::runtime::Runtime::new() {
                    Ok(r) => r,
                    Err(e) => {
                        log_event(&format!("Idle_Mutter: Runtime failure: {}", e));
                        return;
                    }
                };

                let conn = rt.block_on(async { zbus::Connection::session().await });
                let connection = match conn {
                    Ok(c) => c,
                    Err(e) => {
                        log_event(&format!("Idle_Mutter: Connection error: {}", e));
                        return;
                    }
                };

                let proxy_res = rt.block_on(async { GNOMEIdleMonitorProxy::new(&connection).await });
                let proxy = match proxy_res {
                    Ok(p) => p,
                    Err(e) => {
                        log_event(&format!("Idle_Mutter: Proxy creation error: {}", e));
                        return;
                    }
                };

                while running_clone.load(Ordering::SeqCst) {
                    let idle_ms_res = rt.block_on(async {
                        tokio::time::timeout(std::time::Duration::from_millis(1000), proxy.get_idletime()).await
                    });

                    match idle_ms_res {
                        Ok(Ok(ms)) => {
                            let _ = tx_clone.send(TrackerEvent::IdleUpdated((ms / 1000) as u32));
                        }
                        Ok(Err(e)) => {
                            log_event(&format!("Idle_Mutter: D-Bus method call failed: {}", e));
                        }
                        Err(_) => {
                            log_event("Idle_Mutter: D-Bus method call timed out");
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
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

// 2. FreeDesktop ScreenSaver Idle Tracker
pub struct ScreenSaverIdleTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl ScreenSaverIdleTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.freedesktop.ScreenSaver",
    default_service = "org.freedesktop.ScreenSaver",
    default_path = "/org/freedesktop/ScreenSaver"
)]
trait FDO_ScreenSaver {
    fn GetSessionIdleTime(&self) -> zbus::Result<u32>;
}

impl TrackerPlugin for ScreenSaverIdleTracker {
    fn name(&self) -> &'static str {
        "Idle_ScreenSaver"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        90
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.screensaver_available
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        #[cfg(target_os = "linux")]
        let running_clone = self.running.clone();
        #[cfg(target_os = "linux")]
        let tx_clone = _tx.clone();

        let handle = std::thread::spawn(move || {
            #[cfg(target_os = "linux")]
            {
                let rt = match tokio::runtime::Runtime::new() {
                    Ok(r) => r,
                    Err(_) => return,
                };
                let conn = rt.block_on(async { zbus::Connection::session().await });
                let connection = match conn {
                    Ok(c) => c,
                    Err(_) => return,
                };
                let proxy_res = rt.block_on(async { FDO_ScreenSaverProxy::new(&connection).await });
                let proxy = match proxy_res {
                    Ok(p) => p,
                    Err(_) => return,
                };

                while running_clone.load(Ordering::SeqCst) {
                    let idle_ms_res = rt.block_on(async {
                        tokio::time::timeout(std::time::Duration::from_millis(500), proxy.GetSessionIdleTime()).await
                    });

                    match idle_ms_res {
                        Ok(Ok(ms)) => {
                            let _ = tx_clone.send(TrackerEvent::IdleUpdated(ms / 1000));
                        }
                        Ok(Err(e)) => {
                            log_event(&format!("Idle_ScreenSaver: D-Bus call error: {}", e));
                        }
                        Err(_) => {
                            log_event("Idle_ScreenSaver: D-Bus call timed out");
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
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

// 3. Software Evdev Idle Tracker
pub struct EvdevSoftwareIdleTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl EvdevSoftwareIdleTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for EvdevSoftwareIdleTracker {
    fn name(&self) -> &'static str {
        "Idle_EvdevSoftware"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        50
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.session == "wayland" && !caps.gnome_idle_available
    }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let running_clone = self.running.clone();
        let tx_clone = tx.clone();
        
        let handle = std::thread::spawn(move || {
            let mut sec_counter = 0;
            while running_clone.load(Ordering::SeqCst) {
                // Usually the main aggregator or input hooks will reset this,
                // but if not reset, this software loop increments by 1 every second.
                let _ = tx_clone.send(TrackerEvent::IdleUpdated(sec_counter));
                sec_counter += 1;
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

// 4. Windows Native Idle Tracker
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
