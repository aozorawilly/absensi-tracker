pub const URL_FRESHNESS_THRESHOLD_SECS: i64 = 5;

pub fn poll_extension_url(ext_state: &crate::server::ExtensionState) -> Option<String> {
    let ext_guard = ext_state.current_url.lock().unwrap();
    if let Some(payload) = ext_guard.as_ref() {
        // Check if payload is fresh
        if let Some(ts) = payload.timestamp {
            if (chrono::Local::now() - ts).num_seconds() <= URL_FRESHNESS_THRESHOLD_SECS {
                return Some(payload.url.clone());
            }
        }
    }
    None
}
