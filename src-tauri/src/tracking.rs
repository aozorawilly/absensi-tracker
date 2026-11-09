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
    pub last_url_source: Mutex<Option<crate::tracker::TrackerSource>>,
    pub last_url_timestamp: Mutex<Option<std::time::Instant>>,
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
            last_url_source: Mutex::new(None),
            last_url_timestamp: Mutex::new(None),
            transient_seconds: AtomicI32::new(0),
        }
    }
}


pub fn init_tracker_manager(
    counter: Arc<ActivityCounter>,
    app_state: Arc<crate::supabase::AppState>,
) {
    log_event("tracking::init_tracker_manager: Initializing TrackerManager.");
    let manager = Arc::new(crate::tracker::TrackerManager::new(counter.clone()));
    *app_state.tracker_manager.lock().unwrap_or_else(|e| e.into_inner()) = Some(manager);
    
    // Periodically increment tracked_seconds_since_sync using monotonic time
    let c = counter.clone();
    let a = app_state.clone();
    std::thread::spawn(move || {
        let mut last_tick = std::time::Instant::now();
        let mut previous_app = String::new();
        
        loop {
            let now = std::time::Instant::now();
            let elapsed = now.duration_since(last_tick).as_secs();
            
            if elapsed > 0 {
                let safe_elapsed = std::cmp::min(elapsed, 2) as i32;
                
                if a.is_idle_dialog_open.load(Ordering::SeqCst) {
                    a.dialog_open_extra_seconds.fetch_add(safe_elapsed, Ordering::SeqCst);
                } else if c.is_tracking.load(Ordering::SeqCst) && c.idle_seconds.load(Ordering::SeqCst) < a.idle_threshold_seconds.load(Ordering::SeqCst) {
                    c.tracked_seconds_since_sync.fetch_add(safe_elapsed, Ordering::SeqCst);
                    
                    // Accumulate App Usage
                    let current_app_opt = {
                        let lock = c.last_track_app.lock().unwrap_or_else(|e| e.into_inner());
                        lock.clone()
                    };
                    if let Some(app_name) = current_app_opt {
                        if !app_name.trim().is_empty() {
                            let mut usage_map = c.app_usage.lock().unwrap_or_else(|e| e.into_inner());
                            *usage_map.entry(app_name.clone()).or_insert(0) += safe_elapsed;
                            
                            if app_name != previous_app {
                                let mut session_map = c.app_sessions.lock().unwrap_or_else(|e| e.into_inner());
                                *session_map.entry(app_name.clone()).or_insert(0) += 1;
                                previous_app = app_name;
                            }
                        }
                    }
                    
                    // Accumulate URL Usage
                    let current_url_opt = {
                        let lock = c.last_real_url.lock().unwrap_or_else(|e| e.into_inner());
                        lock.clone()
                    };
                    if let Some((url, title, domain)) = current_url_opt {
                        if !url.trim().is_empty() {
                            let mut url_map = c.url_usage.lock().unwrap_or_else(|e| e.into_inner());
                            let entry = url_map.entry(url.clone()).or_insert((title, domain, 0));
                            entry.2 += safe_elapsed;
                        }
                    }
                }
                
                last_tick += std::time::Duration::from_secs(elapsed);
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}
