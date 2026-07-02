use crate::logging::log_event;

/// Captures all screens and returns a list of JPEG buffers (one per screen).
pub fn capture_screen(blur_factor: Option<u32>) -> Option<Vec<Vec<u8>>> {
    match crate::tracker::screenshot::capture_screen_with_fallbacks(blur_factor) {
        Ok(data) => Some(vec![data]),
        Err(e) => {
            log_event(&format!("capture_screen fallback chain failed: {}", e));
            None
        }
    }
}

pub fn capture_and_process(blur: bool) -> Result<Vec<Vec<u8>>, String> {
    let factor = if blur { Some(10) } else { None };
    crate::tracker::screenshot::capture_screen_with_fallbacks(factor)
        .map(|data| vec![data])
}
