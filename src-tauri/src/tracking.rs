use crate::logging::log_event;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

pub struct ActivityCounter {
    pub keys_count: AtomicI32,
    pub clicks_count: AtomicI32,
    pub kb_active_seconds: AtomicI32,
    pub mouse_active_seconds: AtomicI32,
    pub combined_active_seconds: AtomicI32,
    pub tracked_seconds_since_sync: AtomicI32,
    pub idle_seconds: AtomicI32,
    #[allow(dead_code)]
    pub last_kb_time: Mutex<chrono::DateTime<chrono::Local>>,
    #[allow(dead_code)]
    pub last_mouse_time: Mutex<chrono::DateTime<chrono::Local>>,
    #[allow(dead_code)]
    pub last_mouse_pos: Mutex<(i32, i32)>,
    pub is_tracking: std::sync::atomic::AtomicBool,
    pub last_window: Mutex<Option<String>>,
    pub last_track_app: Mutex<Option<String>>,
    pub app_usage: Mutex<HashMap<String, i32>>,
    pub app_sessions: Mutex<HashMap<String, i32>>,
    pub url_usage: Mutex<HashMap<String, (String, String, i32)>>,
    pub last_real_url: Mutex<Option<(String, String, String)>>,
    #[allow(dead_code)]
    pub transient_seconds: AtomicI32,
}

impl ActivityCounter {
    pub fn new() -> Self {
        Self {
            keys_count: AtomicI32::new(0),
            clicks_count: AtomicI32::new(0),
            kb_active_seconds: AtomicI32::new(0),
            mouse_active_seconds: AtomicI32::new(0),
            combined_active_seconds: AtomicI32::new(0),
            tracked_seconds_since_sync: AtomicI32::new(0),
            idle_seconds: AtomicI32::new(0),
            last_kb_time: Mutex::new(chrono::Local::now() - chrono::Duration::seconds(2)),
            last_mouse_time: Mutex::new(chrono::Local::now() - chrono::Duration::seconds(2)),
            last_mouse_pos: Mutex::new((0, 0)),
            is_tracking: std::sync::atomic::AtomicBool::new(false),
            last_window: Mutex::new(None),
            last_track_app: Mutex::new(None),
            app_usage: Mutex::new(HashMap::new()),
            app_sessions: Mutex::new(HashMap::new()),
            url_usage: Mutex::new(HashMap::new()),
            last_real_url: Mutex::new(None),
            transient_seconds: AtomicI32::new(0),
        }
    }
}

pub fn start_tracking(
    counter: Arc<ActivityCounter>,
    ext_state: Arc<crate::server::ExtensionState>,
    app_state: Arc<crate::supabase::AppState>,
) {
    log_event("tracking::start_tracking: Initializing TrackerManager.");
    let manager = Arc::new(crate::tracker::TrackerManager::new(counter.clone()));
    manager.start(ext_state);
    *app_state.tracker_manager.lock().unwrap() = Some(manager);
    
    // Periodically increment tracked_seconds_since_sync every second if tracking is active
    let c = counter.clone();
    std::thread::spawn(move || {
        loop {
            if c.is_tracking.load(Ordering::SeqCst) {
                c.tracked_seconds_since_sync.fetch_add(1, Ordering::SeqCst);
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}
