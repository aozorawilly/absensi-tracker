use crate::tracker::linux::manager::backend_registry::{PlatformBackend, BackendDescriptor, BackendContext, BackendError, BackendMetrics};
use crate::tracker::linux::manager::capability::{CapabilityType, SystemCapabilitiesSnapshot, CapabilityState};
use super::MouseInputInfo;
use device_query::{DeviceQuery, DeviceState};
use std::sync::Mutex;

// 1. DeviceQuery Keyboard Backend
pub struct DeviceQueryKeyboardBackend {
    device_state: DeviceState,
    last_keys: Mutex<Vec<device_query::Keycode>>,
}

impl DeviceQueryKeyboardBackend {
    pub fn new() -> Self {
        Self {
            device_state: DeviceState::new(),
            last_keys: Mutex::new(Vec::new()),
        }
    }
}

impl PlatformBackend<u32> for DeviceQueryKeyboardBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "DeviceQueryKeyboard",
            priority: 80,
            api_version: 1,
            supported_platforms: &["x11", "wayland"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::DeviceQueryInput) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        80
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<u32, BackendError> {
        let current_keys = self.device_state.get_keys();
        let mut last_keys_guard = self.last_keys.lock().unwrap();
        
        let mut new_presses = 0;
        for key in &current_keys {
            if !last_keys_guard.contains(key) {
                new_presses += 1;
            }
        }

        *last_keys_guard = current_keys;
        Ok(new_presses)
    }
}

// 2. DeviceQuery Mouse Backend
pub struct DeviceQueryMouseBackend {
    device_state: DeviceState,
    last_mouse: Mutex<((i32, i32), Vec<bool>)>,
}

impl DeviceQueryMouseBackend {
    pub fn new() -> Self {
        Self {
            device_state: DeviceState::new(),
            last_mouse: Mutex::new(((0, 0), Vec::new())),
        }
    }
}

impl PlatformBackend<MouseInputInfo> for DeviceQueryMouseBackend {
    fn descriptor(&self) -> &BackendDescriptor {
        &BackendDescriptor {
            name: "DeviceQueryMouse",
            priority: 80,
            api_version: 1,
            supported_platforms: &["x11", "wayland"],
        }
    }

    fn is_supported(&self, caps: &SystemCapabilitiesSnapshot) -> bool {
        if let Some(status) = caps.capabilities.get(&CapabilityType::DeviceQueryInput) {
            status.state == CapabilityState::Supported
        } else {
            false
        }
    }

    fn quality_score(&self, _caps: &SystemCapabilitiesSnapshot, _metrics: &BackendMetrics) -> u8 {
        80
    }

    fn execute(&self, _ctx: &BackendContext) -> Result<MouseInputInfo, BackendError> {
        let mouse_state = self.device_state.get_mouse();
        let mut last_mouse_guard = self.last_mouse.lock().unwrap();

        let mut clicks = 0;
        let mut moves = 0;

        // Check button presses (clicks)
        for (i, &pressed) in mouse_state.button_pressed.iter().enumerate() {
            if i < last_mouse_guard.1.len() {
                if pressed && !last_mouse_guard.1[i] {
                    clicks += 1;
                }
            } else if pressed {
                clicks += 1;
            }
        }

        // Check movements
        if mouse_state.coords != last_mouse_guard.0 {
            moves = 1;
        }

        *last_mouse_guard = (mouse_state.coords, mouse_state.button_pressed);
        Ok(MouseInputInfo { clicks, moves })
    }
}
