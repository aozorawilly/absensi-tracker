use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use super::MouseInputInfo;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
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

// 1. Evdev Keyboard Backend
pub struct EvdevKeyboardBackend {
    accumulated_count: Arc<AtomicU32>,
    is_listening: Arc<std::sync::atomic::AtomicBool>,
}

impl EvdevKeyboardBackend {
    pub fn new() -> Self {
        Self {
            accumulated_count: Arc::new(AtomicU32::new(0)),
            is_listening: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    fn spawn_listener(&self) {
        if self.is_listening.swap(true, Ordering::SeqCst) {
            return;
        }

        let count_clone = self.accumulated_count.clone();
        let is_listening_clone = self.is_listening.clone();

        std::thread::spawn(move || {
            let paths = match read_dir("/dev/input") {
                Ok(p) => p,
                Err(_) => {
                    is_listening_clone.store(false, Ordering::SeqCst);
                    return;
                }
            };

            for entry in paths.flatten() {
                let path = entry.path();
                let file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if file_name.starts_with("event") {
                    let path_clone = path.clone();
                    let count_clone_inner = count_clone.clone();
                    let is_listening_clone_inner = is_listening_clone.clone();

                    std::thread::spawn(move || {
                        let mut file = match File::open(&path_clone) {
                            Ok(f) => f,
                            Err(_) => return,
                        };

                        let event_size = std::mem::size_of::<InputEvent>();
                        let mut buf = vec![0u8; event_size];

                        while is_listening_clone_inner.load(Ordering::SeqCst) {
                            if file.read_exact(&mut buf).is_ok() {
                                let event: InputEvent = unsafe { std::ptr::read(buf.as_ptr() as *const _) };
                                // EV_KEY is type 1, press is value 1
                                if event.type_ == 1 && event.value == 1 {
                                    let is_mouse_btn = event.code >= 272 && event.code <= 280;
                                    if !is_mouse_btn {
                                        count_clone_inner.fetch_add(1, Ordering::SeqCst);
                                    }
                                }
                            } else {
                                break;
                            }
                        }
                    });
                }
            }
        });
    }
}

impl PlatformBackend<u32> for EvdevKeyboardBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "EvdevKeyboard",
            priority: 100,
            api_version: 1,
            supported_platforms: &["wayland", "x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::EvdevInput) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        100
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<u32, BackendError> {
        self.spawn_listener();
        let val = self.accumulated_count.swap(0, Ordering::SeqCst);
        Ok(val)
    }
}

// 2. Evdev Mouse Backend
pub struct EvdevMouseBackend {
    clicks: Arc<AtomicU32>,
    moves: Arc<AtomicU32>,
    is_listening: Arc<std::sync::atomic::AtomicBool>,
}

impl EvdevMouseBackend {
    pub fn new() -> Self {
        Self {
            clicks: Arc::new(AtomicU32::new(0)),
            moves: Arc::new(AtomicU32::new(0)),
            is_listening: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    fn spawn_listener(&self) {
        if self.is_listening.swap(true, Ordering::SeqCst) {
            return;
        }

        let clicks_clone = self.clicks.clone();
        let moves_clone = self.moves.clone();
        let is_listening_clone = self.is_listening.clone();

        std::thread::spawn(move || {
            let paths = match read_dir("/dev/input") {
                Ok(p) => p,
                Err(_) => {
                    is_listening_clone.store(false, Ordering::SeqCst);
                    return;
                }
            };

            for entry in paths.flatten() {
                let path = entry.path();
                let file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if file_name.starts_with("event") {
                    let path_clone = path.clone();
                    let clicks_clone_inner = clicks_clone.clone();
                    let moves_clone_inner = moves_clone.clone();
                    let is_listening_clone_inner = is_listening_clone.clone();

                    std::thread::spawn(move || {
                        let mut file = match File::open(&path_clone) {
                            Ok(f) => f,
                            Err(_) => return,
                        };

                        let event_size = std::mem::size_of::<InputEvent>();
                        let mut buf = vec![0u8; event_size];

                        while is_listening_clone_inner.load(Ordering::SeqCst) {
                            if file.read_exact(&mut buf).is_ok() {
                                let event: InputEvent = unsafe { std::ptr::read(buf.as_ptr() as *const _) };
                                if event.type_ == 1 && event.value == 1 {
                                    let is_mouse_btn = event.code >= 272 && event.code <= 280;
                                    if is_mouse_btn {
                                        clicks_clone_inner.fetch_add(1, Ordering::SeqCst);
                                    }
                                } else if event.type_ == 2 || event.type_ == 3 {
                                    moves_clone_inner.fetch_add(1, Ordering::SeqCst);
                                }
                            } else {
                                break;
                            }
                        }
                    });
                }
            }
        });
    }
}

impl PlatformBackend<MouseInputInfo> for EvdevMouseBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "EvdevMouse",
            priority: 100,
            api_version: 1,
            supported_platforms: &["wayland", "x11"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::EvdevInput) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        100
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<MouseInputInfo, BackendError> {
        self.spawn_listener();
        let clicks = self.clicks.swap(0, Ordering::SeqCst);
        let moves = self.moves.swap(0, Ordering::SeqCst);
        Ok(MouseInputInfo { clicks, moves })
    }
}
