// Linux Wayland native helper APIs and compositor checks
pub fn check_wayland_display() -> bool {
    std::env::var("WAYLAND_DISPLAY").is_ok()
}
