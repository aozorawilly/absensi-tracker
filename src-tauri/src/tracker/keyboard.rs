use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(target_os = "linux")]
use crate::logging::log_event;
use device_query::{DeviceQuery, DeviceState};

pub struct EvdevKeyboardTracker {
    running: Arc<AtomicBool>,
    threads: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl EvdevKeyboardTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            threads: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl TrackerPlugin for EvdevKeyboardTracker {
    fn name(&self) -> &'static str {
        "Keyboard_Evdev"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        100
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.session == "wayland" && caps.evdev_permission
    }

    #[allow(unused_variables)]
    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        #[cfg(target_os = "linux")]
        {
            use std::fs::{File, read_dir};
            use std::io::Read;

            #[repr(C)]
            #[derive(Copy, Clone)]
            struct TimeVal {
                tv_sec: i64,
                tv_usec: i64,
            }

            #[repr(C)]
            #[derive(Copy, Clone)]
            struct InputEvent {
                time: TimeVal,
                type_: u16,
                code: u16,
                value: i32,
            }

            let paths = read_dir("/dev/input").map_err(|e| format!("Permission denied or no /dev/input: {}", e))?;
            let mut threads_guard = self.threads.lock().unwrap();
            
            for entry in paths.flatten() {
                let path = entry.path();
                let file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if file_name.starts_with("event") {
                    let path_clone = path.clone();
                    let tx_clone = tx.clone();
                    let running_clone = self.running.clone();

                    let handle = std::thread::spawn(move || {
                        let mut file = match File::open(&path_clone) {
                            Ok(f) => f,
                            Err(err) => {
                                log_event(&format!("Keyboard_Evdev: Skipping device {:?} (Error: {})", path_clone, err));
                                return;
                            }
                        };

                        log_event(&format!("Keyboard_Evdev: Listening to {:?}", path_clone));

                        let event_size = std::mem::size_of::<InputEvent>();
                        let mut buf = vec![0u8; event_size];

                        while running_clone.load(Ordering::SeqCst) {
                            // Non-blocking trick or direct blocking read (we let it block on a helper thread)
                            if file.read_exact(&mut buf).is_ok() {
                                if !running_clone.load(Ordering::SeqCst) {
                                    break;
                                }
                                let event: InputEvent = unsafe { std::ptr::read(buf.as_ptr() as *const _) };
                                // EV_KEY type is 1. Key press/down value is 1.
                                if event.type_ == 1 && event.value == 1 {
                                    let is_mouse_btn = event.code >= 272 && event.code <= 280; // btn_left/right/etc
                                    if !is_mouse_btn {
                                        let _ = tx_clone.send(TrackerEvent::KeyboardActive(1));
                                    }
                                }
                            } else {
                                // Device disconnected or read failed
                                break;
                            }
                        }
                    });
                    threads_guard.push(handle);
                }
            }
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err("Evdev not supported on this platform".to_string())
        }
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        let mut threads_guard = self.threads.lock().unwrap();
        threads_guard.clear();
        Ok(())
    }
}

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
                std::thread::sleep(std::time::Duration::from_millis(50));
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
