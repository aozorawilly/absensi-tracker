use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use device_query::{DeviceQuery, DeviceState};

pub struct EvdevMouseTracker {
    running: Arc<AtomicBool>,
    threads: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl EvdevMouseTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            threads: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl TrackerPlugin for EvdevMouseTracker {
    fn name(&self) -> &'static str {
        "Mouse_Evdev"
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

            let paths = read_dir("/dev/input").map_err(|e| format!("Permission denied: {}", e))?;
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
                            Err(_) => return,
                        };

                        let event_size = std::mem::size_of::<InputEvent>();
                        let mut buf = vec![0u8; event_size];

                        while running_clone.load(Ordering::SeqCst) {
                            if file.read_exact(&mut buf).is_ok() {
                                if !running_clone.load(Ordering::SeqCst) {
                                    break;
                                }
                                let event: InputEvent = unsafe { std::ptr::read(buf.as_ptr() as *const _) };
                                
                                let mut clicks = 0;
                                let mut moves = 0;

                                if event.type_ == 1 && event.value == 1 {
                                    let is_mouse_btn = event.code >= 272 && event.code <= 280;
                                    if is_mouse_btn {
                                        clicks = 1;
                                    }
                                } else if event.type_ == 2 || event.type_ == 3 {
                                    // Relative or absolute updates (movement)
                                    moves = 1;
                                }

                                if clicks > 0 || moves > 0 {
                                    let _ = tx_clone.send(TrackerEvent::MouseActive { clicks, moves });
                                }
                            } else {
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

pub struct DeviceQueryMouseTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl DeviceQueryMouseTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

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

#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowsHookExW, CallNextHookEx, UnhookWindowsHookEx,
    GetMessageW, PostThreadMessageW, WH_MOUSE_LL,
    WM_MOUSEWHEEL, WM_MOUSEHWHEEL, MSG
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
#[cfg(target_os = "windows")]
use crate::logging::log_event;

#[cfg(target_os = "windows")]
static GLOBAL_TX: std::sync::Mutex<Option<UnboundedSender<TrackerEvent>>> = std::sync::Mutex::new(None);
#[cfg(target_os = "windows")]
static HOOK_HANDLE: std::sync::Mutex<Option<isize>> = std::sync::Mutex::new(None);

#[cfg(target_os = "windows")]
unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: usize, lparam: isize) -> isize {
    if code >= 0 {
        let msg = wparam as u32;
        if msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL {
            if let Ok(guard) = GLOBAL_TX.lock() {
                if let Some(ref tx) = *guard {
                    let _ = tx.send(TrackerEvent::MouseActive { clicks: 0, moves: 1 });
                }
            }
        }
    }
    let hook = if let Ok(guard) = HOOK_HANDLE.lock() {
        guard.unwrap_or(0)
    } else {
        0
    };
    CallNextHookEx(hook, code, wparam, lparam)
}

#[cfg(target_os = "windows")]
pub struct WindowsMouseScrollTracker {
    running: Arc<AtomicBool>,
    thread_id: std::sync::atomic::AtomicU32,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

#[cfg(target_os = "windows")]
impl WindowsMouseScrollTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread_id: std::sync::atomic::AtomicU32::new(0),
            thread: std::sync::Mutex::new(None),
        }
    }
}

#[cfg(target_os = "windows")]
impl TrackerPlugin for WindowsMouseScrollTracker {
    fn name(&self) -> &'static str {
        "Mouse_Scroll_Windows"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        90
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.session == "windows"
    }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        if let Ok(mut guard) = GLOBAL_TX.lock() {
            *guard = Some(tx);
        }

        let running_clone = self.running.clone();
        let tracker = self as *const Self as usize;

        let handle = std::thread::spawn(move || {
            unsafe {
                let hinstance = 0 as windows_sys::Win32::Foundation::HINSTANCE;
                let hook = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse_hook_proc),
                    hinstance,
                    0,
                );

                if hook == 0 {
                    log_event("Failed to install low level mouse hook on Windows.");
                    return;
                }

                {
                    if let Ok(mut h_guard) = HOOK_HANDLE.lock() {
                        *h_guard = Some(hook as isize);
                    }
                }

                let thread_id = GetCurrentThreadId();
                let tracker_ref = &*(tracker as *const Self);
                tracker_ref.thread_id.store(thread_id, Ordering::SeqCst);

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                    if !running_clone.load(Ordering::SeqCst) {
                        break;
                    }
                    windows_sys::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                    windows_sys::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
                }

                UnhookWindowsHookEx(hook);
                if let Ok(mut h_guard) = HOOK_HANDLE.lock() {
                    *h_guard = None;
                }
            }
        });

        *self.thread.lock().unwrap() = Some(handle);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        let thread_id = self.thread_id.load(Ordering::SeqCst);
        if thread_id != 0 {
            unsafe {
                PostThreadMessageW(thread_id, windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT, 0, 0);
            }
        }
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
        Ok(())
    }
}

