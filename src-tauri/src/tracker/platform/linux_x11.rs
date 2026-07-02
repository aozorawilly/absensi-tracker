// Linux X11 native helper APIs
pub fn check_x11_server() -> bool {
    std::env::var("DISPLAY").is_ok()
}
