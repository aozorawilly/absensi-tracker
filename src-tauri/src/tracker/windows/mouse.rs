use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::logging::log_event;

#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowsHookExW, CallNextHookEx, UnhookWindowsHookEx,
    GetMessageW, PostThreadMessageW, WH_MOUSE_LL,
    WM_MOUSEWHEEL, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
    WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN, WM_XBUTTONDOWN,
    MSG
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

#[cfg(target_os = "windows")]
static GLOBAL_TX: std::sync::Mutex<Option<UnboundedSender<TrackerEvent>>> = std::sync::Mutex::new(None);
#[cfg(target_os = "windows")]
static HOOK_HANDLE: std::sync::Mutex<Option<isize>> = std::sync::Mutex::new(None);

#[cfg(target_os = "windows")]
static mut LAST_MOVE_TIME: i64 = 0;

#[cfg(target_os = "windows")]
unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: usize, lparam: isize) -> isize {
    if code >= 0 {
        let msg = wparam as u32;
        let mut clicks = 0;
        let mut moves = 0;
        let mut should_send = false;

        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN || msg == WM_XBUTTONDOWN {
            clicks = 1;
            should_send = true;
        } else if msg == WM_MOUSEMOVE {
            let current_time = chrono::Utc::now().timestamp_millis();
            // Throttle mouse moves to at most once per 200ms
            if current_time - LAST_MOVE_TIME >= 200 {
                moves = 1;
                should_send = true;
                LAST_MOVE_TIME = current_time;
            }
        } else if msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL {
            // Treat scrolls as mouse moves for activity tracking
            moves = 1;
            should_send = true;
        }

        if should_send {
            if let Ok(guard) = GLOBAL_TX.lock() {
                if let Some(ref tx) = *guard {
                    let _ = tx.send(TrackerEvent::MouseActive { clicks, moves });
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

pub struct WindowsMouseTracker {
    running: Arc<AtomicBool>,
    thread_id: std::sync::atomic::AtomicU32,
    threads: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl WindowsMouseTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread_id: std::sync::atomic::AtomicU32::new(0),
            threads: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl TrackerPlugin for WindowsMouseTracker {
    fn name(&self) -> &'static str {
        "Mouse_Windows_Combined"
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

        let mut handles = Vec::new();

        // 1. Win32 Hook Thread (Clicks, Movement & Scroll)
        #[cfg(target_os = "windows")]
        {
            if let Ok(mut guard) = GLOBAL_TX.lock() {
                *guard = Some(tx);
            }

            let running_clone2 = self.running.clone();
            let tracker = self as *const Self as usize;

            let hook_handle = std::thread::spawn(move || {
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
                        if !running_clone2.load(Ordering::SeqCst) {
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
            handles.push(hook_handle);
        }

        *self.threads.lock().unwrap_or_else(|e| e.into_inner()) = handles;
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        #[cfg(target_os = "windows")]
        {
            let thread_id = self.thread_id.load(Ordering::SeqCst);
            if thread_id != 0 {
                unsafe {
                    PostThreadMessageW(thread_id, windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT, 0, 0);
                }
            }
        }
        
        let mut threads_guard = self.threads.lock().unwrap_or_else(|e| e.into_inner());
        for h in threads_guard.drain(..) {
            let _ = h.join();
        }
        Ok(())
    }
}
