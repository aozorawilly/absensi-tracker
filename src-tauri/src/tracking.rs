use crate::logging::log_event;
use active_win_pos_rs::get_active_window;
use regex::Regex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use device_query::{DeviceQuery, DeviceState};


pub struct ActivityCounter {
    pub keys_count: AtomicI32,
    pub clicks_count: AtomicI32,
    pub kb_active_seconds: AtomicI32,
    pub mouse_active_seconds: AtomicI32,
    pub combined_active_seconds: AtomicI32, // WAS active (input) this second
    pub tracked_seconds_since_sync: AtomicI32, // Wall clock seconds spent tracking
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

pub fn start_tracking(counter: Arc<ActivityCounter>, ext_state: Arc<crate::server::ExtensionState>) {
    // 1. Thread for Active Window and URL tracking (Every 1 second)
    let c1 = counter.clone();
    std::thread::spawn(move || {
        let mut prev_combined = c1.combined_active_seconds.load(Ordering::SeqCst);
        // Initialize COM for this thread (C# parity handled this automatically)
        #[cfg(target_os = "windows")]
        unsafe {
            let _ = windows_sys::Win32::System::Com::CoInitializeEx(
                std::ptr::null(),
                windows_sys::Win32::System::Com::COINIT_MULTITHREADED as u32
            );
        }

        loop {
            if c1.is_tracking.load(Ordering::SeqCst) {
                    // Track actual wall-clock seconds spent while tracking is active
                    c1.tracked_seconds_since_sync.fetch_add(1, Ordering::SeqCst);

                    if let Ok(window) = get_active_window() {
                        let title = window.title.clone();
                        let raw_app = window
                            .process_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        
                        let app_name = match raw_app.to_lowercase().as_str() {
                            "chrome.exe" | "chrome" => "Google Chrome".to_string(),
                            "msedge.exe" | "msedge" => "Microsoft Edge".to_string(),
                            "firefox.exe" | "firefox" => "Mozilla Firefox".to_string(),
                            "brave.exe" | "brave" => "Brave".to_string(),
                            _ => raw_app.replace(".exe", ""),
                        };
                        
                        let lower_app = raw_app.to_lowercase();

                    // --- CROSS-PLATFORM IDLE DETECTION ---
                    let mut idle_secs = get_idle_seconds();
                    
                    #[cfg(target_os = "linux")]
                    {
                        let is_wayland = std::env::var("XDG_SESSION_TYPE")
                            .map(|v| v.to_lowercase() == "wayland")
                            .unwrap_or(false);

                        if is_wayland {
                            let current_combined = c1.combined_active_seconds.load(Ordering::SeqCst);
                            if current_combined != prev_combined {
                                c1.idle_seconds.store(0, Ordering::SeqCst);
                            } else {
                                c1.idle_seconds.fetch_add(1, Ordering::SeqCst);
                            }
                            prev_combined = current_combined;
                            idle_secs = c1.idle_seconds.load(Ordering::SeqCst) as u64;
                        } else {
                            c1.idle_seconds.store(idle_secs as i32, Ordering::SeqCst);
                        }
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        c1.idle_seconds.store(idle_secs as i32, Ordering::SeqCst);
                    }

                    // --- Noise Filter (Hubstaff-style) ---
                    let clean_title = clean_window_title(&title);
                    
                    // If window is noise OR user is truly idle (> 15s), skip app increment
                    if !is_noise_window(&clean_title, &lower_app) && idle_secs <= 15 {
                        // Track App Usage
                        {
                            let mut usage = c1.app_usage.lock().unwrap();
                            *usage.entry(app_name.clone()).or_insert(0) += 1;
                            
                            let mut last_app = c1.last_track_app.lock().unwrap();
                            if Some(app_name.clone()) != *last_app {
                                let mut sessions = c1.app_sessions.lock().unwrap();
                                *sessions.entry(app_name.clone()).or_insert(0) += 1;
                                *last_app = Some(app_name.clone());
                            }
                        }

                        // Log Window Change
                        {
                            let mut last = c1.last_window.lock().unwrap();
                            if Some(title.clone()) != *last {
                                log_event(&format!("Window Changed: {} ({})", title, app_name));
                                *last = Some(title.clone());
                            }
                        }

                        // --- URL Tracking ---
                        let mut current_url = None;
                        #[cfg(target_os = "windows")]
                        {
                            if lower_app.contains("chrome") || lower_app.contains("edge") || lower_app.contains("firefox") || lower_app.contains("brave") {
                                current_url = get_browser_url(&lower_app, &title);
                            }
                        }
                        
                        if let Some(url) = current_url.or_else(|| ext_state.current_url.lock().unwrap().as_ref().map(|u| u.url.clone())) {
                            let (title_clean_final, domain, is_transient) = normalize_url(&clean_title, &url, &app_name);
                            
                            if is_transient {
                                let last_guard = c1.last_real_url.lock().unwrap();
                                if let Some((last_url, last_title, last_domain)) = last_guard.as_ref() {
                                    let mut url_usage = c1.url_usage.lock().unwrap();
                                    let entry = url_usage.entry(last_url.clone()).or_insert((last_title.clone(), last_domain.clone(), 0));
                                    entry.2 += 1;
                                }
                            } else {
                                {
                                    let mut last_guard = c1.last_real_url.lock().unwrap();
                                    *last_guard = Some((url.clone(), title_clean_final.clone(), domain.clone()));
                                }
                                let mut url_usage = c1.url_usage.lock().unwrap();
                                let entry = url_usage.entry(url).or_insert((title_clean_final, domain, 0));
                                entry.2 += 1;
                            }
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });

    
    #[cfg(target_os = "linux")]
    {
        let is_wayland = std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.to_lowercase() == "wayland")
            .unwrap_or(false);
        if is_wayland {
            start_evdev_tracking(counter.clone());
        }
    }

    // 2. Thread for basic input tracking
    let c2 = counter.clone();
    std::thread::spawn(move || {
        let device_state = DeviceState::new();
        let mut last_kb_tick = chrono::Local::now();
        let mut last_mouse_tick = chrono::Local::now();
        let mut last_combined_tick = chrono::Local::now();
        
        // Initial mouse position
        let mut last_mouse_pos = device_state.get_mouse().coords;
        let mut last_sys_idle = get_idle_seconds();

        loop {
            if c2.is_tracking.load(Ordering::SeqCst) {
                let keys = device_state.get_keys();
                let mouse = device_state.get_mouse();
                let current_mouse_pos = mouse.coords;
                let current_sys_idle = get_idle_seconds();
                
                let mut has_input_this_tick = false;

                if !keys.is_empty() {
                    // Update key count (absolute)
                    c2.keys_count.fetch_add(keys.len() as i32, Ordering::SeqCst);
                    c2.idle_seconds.store(0, Ordering::SeqCst);
                    
                    // Increment kb_active_seconds only once per second
                    let now = chrono::Local::now();
                    if (now - last_kb_tick).num_seconds() >= 1 {
                        c2.kb_active_seconds.fetch_add(1, Ordering::SeqCst);
                        last_kb_tick = now;
                    }
                    has_input_this_tick = true;
                }

                let mouse_clicked = mouse.button_pressed.iter().any(|&b| b);
                let mouse_moved = current_mouse_pos != last_mouse_pos;
                // If system idle is 0, it means there is systemic input (could be scroll)
                let sys_active_proxy = current_sys_idle == 0 && last_sys_idle > 0;

                if mouse_clicked || mouse_moved || sys_active_proxy {
                    if mouse_clicked {
                        c2.clicks_count.fetch_add(1, Ordering::SeqCst);
                    }
                    c2.idle_seconds.store(0, Ordering::SeqCst);
                    
                    // Increment mouse_active_seconds only once per second
                    let now = chrono::Local::now();
                    if (now - last_mouse_tick).num_seconds() >= 1 {
                        c2.mouse_active_seconds.fetch_add(1, Ordering::SeqCst);
                        last_mouse_tick = now;
                    }
                    has_input_this_tick = true;
                    last_mouse_pos = current_mouse_pos;
                }
                last_sys_idle = current_sys_idle;

                if has_input_this_tick {
                    let now = chrono::Local::now();
                    if (now - last_combined_tick).num_seconds() >= 1 {
                        c2.combined_active_seconds.fetch_add(1, Ordering::SeqCst);
                        last_combined_tick = now;
                    }
                }
            }
            // Poll much faster (20Hz) to not miss keyboard/mouse events
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    });
}

fn is_noise_window(title: &str, lower_app: &str) -> bool {
    // 1. App-based noise
    if lower_app.contains("searchhost")
        || lower_app.contains("shellexperiencehost")
        || lower_app.contains("startmenu")
        || lower_app.contains("taskmgr")
        || lower_app.contains("lockapp")
        || lower_app.contains("logonui")
    {
        return true;
    }

    // 2. Explorer-specific noise (Desktop / Taskbar)
    if lower_app.contains("explorer") {
        let t = title.to_lowercase();
        // Hubstaff/RescueTime standard noise titles for explorer
        return t == "program manager" 
            || t == "taskbar" 
            || t == "task switching" 
            || t == "desktop"
            || t.is_empty()
            || t == "search";
    }
    
    false
}

#[allow(dead_code)]
fn is_browser(lower_app: &str) -> bool {
    lower_app.contains("chrome")
        || lower_app.contains("edge")
        || lower_app.contains("msedge")
        || lower_app.contains("firefox")
        || lower_app.contains("brave")
        || lower_app.contains("opera")
        || lower_app.contains("vivaldi")
}

fn normalize_url(title_clean: &str, url: &str, app_name: &str) -> (String, String, bool) {
    let lower_title = title_clean.to_lowercase();
    
    // 1. Check for Private Browsing
    if lower_title.contains("incognito") || lower_title.contains("inprivate") || lower_title.contains("private browsing") {
        return ("Private Browsing".to_string(), "Private Browsing".to_string(), false);
    }

    let is_transient = lower_title.contains("new tab") 
        || lower_title.contains("tab baru")
        || url.starts_with("chrome://")
        || url.starts_with("edge://")
        || url.starts_with("about:blank")
        || lower_title == "google chrome"
        || lower_title == "microsoft edge";

    // Domain Extraction Logic (Matches C# ActivityTracker.ExtractDomain)
    
    // A. Priority: URL Host
    let mut domain = if !url.is_empty() {
        let mut target_url = url.to_string();
        if !target_url.contains("://") {
            target_url = format!("http://{}", target_url);
        }
        if let Ok(parsed) = url::Url::parse(&target_url) {
            parsed.host_str().unwrap_or("web").trim_start_matches("www.").to_string()
        } else { "web".to_string() }
    } else { "".to_string() };

    // B. Fallback 1: Title Regex
    if domain.is_empty() || domain == "web" {
        let re = Regex::new(r"(?:https?://)?(?:www\.)?([a-zA-Z0-9-]+\.[a-z]{2,}(?::\d+)?)\b").unwrap();
        if let Some(caps) = re.captures(title_clean) {
            domain = caps.get(1).map_or(String::new(), |m| m.as_str().to_lowercase());
        }
    }

    // C. Fallback 2: Browser Name
    if domain.is_empty() || domain == "web" {
        let lower_app = app_name.to_lowercase();
        if lower_app.contains("chrome") { domain = "Google Chrome".to_string(); }
        else if lower_app.contains("edge") { domain = "Microsoft Edge".to_string(); }
        else if lower_app.contains("firefox") { domain = "Mozilla Firefox".to_string(); }
        else if lower_app.contains("brave") { domain = "Brave".to_string(); }
        else { domain = "Web Browsing".to_string(); }
    }

    (title_clean.to_string(), domain, is_transient)
}

fn clean_window_title(title: &str) -> String {
    if title.is_empty() { return String::from("Untitled"); }
    
    let patterns = [
        r"\s+and\s+\d+\s+more\s+pages",
        r"\s+-\s+\d+\s+tabs?",
        r"\s+-\s+(?:Personal\s+-\s+)?Microsoft\??\s+Edge$",
        r"\s+-\s+Google\s+Chrome$",
        r"\s+-\s+Mozilla\s+Firefox$",
        r"\s+-\s+Brave$",
        r"\s+—\s+(?:Google\s+Chrome|Mozilla\s+Firefox|Brave)$",
    ];
    
    let mut cleaned = title.to_string();
    for p in patterns {
        if let Ok(re) = Regex::new(p) {
            cleaned = re.replace(&cleaned, "").to_string();
        }
    }
    
    // Alt-Tab noise
    if cleaned.eq_ignore_ascii_case("Task Switching") {
        return String::new();
    }
    
    cleaned.trim().to_string()
}

#[cfg(target_os = "windows")]
fn get_browser_url(_app_name: &str, _window_title: &str) -> Option<String> {
    use uiautomation::UIAutomation;
    use uiautomation::types::UIProperty;

    let automation = UIAutomation::new().ok()?;
    let root = automation.get_root_element().ok()?;
    
    // 1. Try finding by Name (Quickest)
    let matcher = automation.create_matcher()
        .from(root.clone())
        .timeout(500)
        .depth(10)
        .name("Address and search bar");
    
    if let Ok(element) = matcher.find_first() {
        if let Ok(v) = element.get_property_value(UIProperty::ValueValue) {
            let val = v.get_string().unwrap_or_default();
            if !val.is_empty() {
                log_event(&format!("DEBUG URL SUCCESS: {}", val));
                return Some(val);
            }
        }
    }

    // 2. Fallback for Firefox/others (Search all elements)
    let all_elements = automation.create_matcher()
        .from(root.clone())
        .timeout(1000)
        .depth(30)
        .find_all();

    if let Ok(elements) = all_elements {
        for element in &elements {
            let name = element.get_name().unwrap_or_default();
            let id = if let Ok(v) = element.get_property_value(UIProperty::AutomationId) {
                v.get_string().unwrap_or_else(|_| v.to_string())
            } else {
                "".to_string()
            };

            let n_low = name.to_lowercase();
            let id_low = id.to_lowercase();

            let is_address_bar = id_low == "urlbar-input"
                || id_low == "urlbar"
                || id_low == "addressedit61"
                || id_low == "address-edit-box"
                || n_low == "search or enter address"
                || n_low == "address and search bar";

            if is_address_bar {
                if let Ok(v) = element.get_property_value(UIProperty::ValueValue) {
                    let mut val = v.get_string().unwrap_or_default();
                    if val.starts_with("STRING(") && val.ends_with(")") {
                        val = val.trim_start_matches("STRING(").trim_end_matches(')').to_string();
                    }
                    if !val.is_empty() && (val.contains(".") || val.contains("://")) {
                        return Some(val);
                    }
                }
            }
        }
    }

    None
}

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.gnome.Mutter.IdleMonitor",
    default_service = "org.gnome.Mutter.IdleMonitor",
    default_path = "/org/gnome/Mutter/IdleMonitor/Core"
)]
trait GNOMEIdleMonitor {
    fn get_idletime(&self) -> zbus::Result<u64>;
}

fn get_idle_seconds() -> u64 {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        unsafe {
            if GetLastInputInfo(&mut lii) != 0 {
                let now_ms = windows_sys::Win32::System::SystemInformation::GetTickCount64();
                return now_ms.saturating_sub(lii.dwTime as u64) / 1000;
            } else {
                return 0;
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        let result: zbus::Result<u64> = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async {
                let connection = zbus::Connection::session().await?;
                let proxy = GNOMEIdleMonitorProxy::new(&connection).await?;
                let idle_ms = proxy.get_idletime().await?;
                Ok(idle_ms)
            });

        match result {
            Ok(ms) => ms / 1000,
            Err(_) => {
                // Fallback to xprintidle for non-GNOME X11
                if let Ok(output) = std::process::Command::new("xprintidle").output() {
                    let time_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if let Ok(ms) = time_str.parse::<u64>() {
                        return ms / 1000;
                    }
                }
                0
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    { 0 }
}

#[cfg(target_os = "linux")]
fn start_evdev_tracking(counter: Arc<ActivityCounter>) {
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

    let paths = match read_dir("/dev/input") {
        Ok(entries) => entries,
        Err(_) => {
            log_event("evdev: Cannot read /dev/input directory");
            return;
        }
    };

    for entry in paths {
        if let Ok(entry) = entry {
            let path = entry.path();
            let file_name = path.file_name().unwrap_or_default().to_string_lossy();
            if file_name.starts_with("event") {
                let path_clone = path.clone();
                let counter_clone = counter.clone();
                std::thread::spawn(move || {
                    let mut file = match File::open(&path_clone) {
                        Ok(f) => f,
                        Err(_) => {
                            // Silent fail: some devices won't be readable or keyboard/mouse-related
                            return;
                        }
                    };

                    log_event(&format!("evdev: Successfully opened input device {:?}", path_clone));

                    let event_size = std::mem::size_of::<InputEvent>();
                    let mut buf = vec![0u8; event_size];

                    let mut last_kb_tick = chrono::Local::now();
                    let mut last_mouse_tick = chrono::Local::now();
                    let mut last_combined_tick = chrono::Local::now();
                    
                    while file.read_exact(&mut buf).is_ok() {
                        if !counter_clone.is_tracking.load(Ordering::SeqCst) {
                            continue;
                        }

                        let event: InputEvent = unsafe { std::ptr::read(buf.as_ptr() as *const _) };
                        
                        let mut has_input = false;
                        // EV_KEY is 1
                        if event.type_ == 1 {
                            if event.value == 1 {
                                let is_mouse_btn = event.code >= 272 && event.code <= 280; // BTN_LEFT to BTN_TASK
                                if is_mouse_btn {
                                    counter_clone.clicks_count.fetch_add(1, Ordering::SeqCst);
                                    let now = chrono::Local::now();
                                    if (now - last_mouse_tick).num_seconds() >= 1 {
                                        counter_clone.mouse_active_seconds.fetch_add(1, Ordering::SeqCst);
                                        last_mouse_tick = now;
                                    }
                                } else {
                                    counter_clone.keys_count.fetch_add(1, Ordering::SeqCst);
                                    let now = chrono::Local::now();
                                    if (now - last_kb_tick).num_seconds() >= 1 {
                                        counter_clone.kb_active_seconds.fetch_add(1, Ordering::SeqCst);
                                        last_kb_tick = now;
                                    }
                                }
                                counter_clone.idle_seconds.store(0, Ordering::SeqCst);
                                has_input = true;
                            }
                        } else if event.type_ == 2 || event.type_ == 3 {
                            // EV_REL (2) or EV_ABS (3) relative or absolute pointer movement
                            counter_clone.idle_seconds.store(0, Ordering::SeqCst);
                            let now = chrono::Local::now();
                            if (now - last_mouse_tick).num_seconds() >= 1 {
                                counter_clone.mouse_active_seconds.fetch_add(1, Ordering::SeqCst);
                                last_mouse_tick = now;
                            }
                            has_input = true;
                        }

                        if has_input {
                            let now = chrono::Local::now();
                            if (now - last_combined_tick).num_seconds() >= 1 {
                                counter_clone.combined_active_seconds.fetch_add(1, Ordering::SeqCst);
                                last_combined_tick = now;
                            }
                        }
                    }
                });
            }
        }
    }
}

