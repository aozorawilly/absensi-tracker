use crate::logging::log_event;
use active_win_pos_rs::get_active_window;
use regex::Regex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
pub struct ActivityCounter {
    pub keys_count: AtomicI32,
    pub clicks_count: AtomicI32,
    pub kb_active_seconds: AtomicI32,
    pub mouse_active_seconds: AtomicI32,
    pub combined_active_seconds: AtomicI32, // WAS active (input) this second
    pub tracked_seconds_since_sync: AtomicI32, // Wall clock seconds spent tracking
    pub idle_seconds: AtomicI32,
    pub last_kb_time: Mutex<chrono::DateTime<chrono::Local>>,
    pub last_mouse_time: Mutex<chrono::DateTime<chrono::Local>>,
    pub last_mouse_pos: Mutex<(i32, i32)>,
    pub is_tracking: std::sync::atomic::AtomicBool,
    pub last_window: Mutex<Option<String>>,
    pub last_track_app: Mutex<Option<String>>,
    pub app_usage: Mutex<HashMap<String, i32>>,
    pub app_sessions: Mutex<HashMap<String, i32>>,
    pub url_usage: Mutex<HashMap<String, (String, String, i32)>>,
    pub last_real_url: Mutex<Option<(String, String, String)>>,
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
                            "chrome.exe" => "Google Chrome".to_string(),
                            "msedge.exe" => "Microsoft Edge".to_string(),
                            "firefox.exe" => "Mozilla Firefox".to_string(),
                            "brave.exe" => "Brave".to_string(),
                            _ => raw_app.replace(".exe", ""),
                        };
                        
                        let lower_app = raw_app.to_lowercase();

                    // --- REAL IDLE DETECTION (C# Parity) ---
                    let last_input = get_last_input_time().unwrap_or(0);
                    let now_ms = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
                    let idle_ms = now_ms.saturating_sub(last_input);
                    let idle_secs = (idle_ms / 1000) as i32;
                    
                    // Update shared idle state for the UI popup
                    c1.idle_seconds.store(idle_secs, Ordering::SeqCst);

                    // --- Noise Filter (Hubstaff-style) ---
                    let clean_title = clean_window_title(&title);
                    
                    // If window is noise OR user is truly idle (> 15s), skip app increment
                    if is_noise_window(&clean_title, &lower_app) || idle_secs > 15 {
                        continue;
                    }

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

                        // URL Tracking for Browsers
                        if is_browser(&lower_app) {
                            log_event(&format!("DEBUG: Browser detected: {}. Attempting URL extraction...", lower_app));
                            if let Some(url) = get_browser_url(&lower_app, ext_state.clone()) {
                                let (title_clean_final, domain, is_transient) = normalize_url(&clean_title, &url, &app_name);
                                
                                if !ext_state.current_url.lock().unwrap().is_some() {
                                    log_event(&format!("URL Found SUCCESS (Final): {}", url));
                                }
                                if is_transient {
                                    // If it's a "New Tab" etc, check if we have a last real URL
                                    let last_guard = c1.last_real_url.lock().unwrap();
                                    if let Some((last_url, last_title, last_domain)) = last_guard.as_ref() {
                                        let mut url_usage = c1.url_usage.lock().unwrap();
                                        let entry = url_usage.entry(last_url.clone()).or_insert((last_title.clone(), last_domain.clone(), 0));
                                        entry.2 += 1;
                                    } else {
                                        // No last real URL, track as is
                                        let mut url_usage = c1.url_usage.lock().unwrap();
                                        let entry = url_usage.entry(url).or_insert((title_clean_final, domain, 0));
                                        entry.2 += 1;
                                    }
                                } else {
                                    // Real URL
                                    {
                                        let mut last_guard = c1.last_real_url.lock().unwrap();
                                        *last_guard = Some((url.clone(), title_clean_final.clone(), domain.clone()));
                                    }
                                    let mut url_usage = c1.url_usage.lock().unwrap();
                                    let entry = url_usage.entry(url).or_insert((title_clean_final, domain, 0));
                                    entry.2 += 1;
                                }
                            } else {
                                log_event("DEBUG: get_browser_url returned None");
                            }
                        }
                    }
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });

    // 2. Thread for basic input tracking
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let c2 = counter.clone();
        std::thread::spawn(move || {
            let mut last_combined_tick = chrono::Local::now();
            loop {
                if c2.is_tracking.load(Ordering::SeqCst) {
                    unsafe {
                        let mut has_input_this_tick = false;

                        // KB Check
                        let mut has_kb = false;
                        for key in 0..255 {
                            if GetAsyncKeyState(key as i32) as i16 & 0x8000u16 as i16 != 0 {
                                if key >= 0x08 {
                                    c2.keys_count.fetch_add(1, Ordering::SeqCst);
                                    has_kb = true;
                                    has_input_this_tick = true;
                                }
                            }
                        }
                        if has_kb {
                            c2.idle_seconds.store(0, Ordering::SeqCst);
                            let now = chrono::Local::now();
                            let mut last = c2.last_kb_time.lock().unwrap();
                            if (now - *last).num_seconds() >= 1 {
                                c2.kb_active_seconds.fetch_add(1, Ordering::SeqCst);
                                *last = now;
                            }
                        }

                        // Mouse Check
                        let mut has_mouse = false;
                        if GetAsyncKeyState(VK_LBUTTON as i32) as i16 & 0x8000u16 as i16 != 0 
                           || GetAsyncKeyState(VK_RBUTTON as i32) as i16 & 0x8000u16 as i16 != 0
                           || GetAsyncKeyState(VK_MBUTTON as i32) as i16 & 0x8000u16 as i16 != 0 {
                            c2.clicks_count.fetch_add(1, Ordering::SeqCst);
                            has_mouse = true;
                            has_input_this_tick = true;
                        }

                        // Mouse movement tracking
                        let mut curr_pos = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
                        if GetCursorPos(&mut curr_pos) != 0 {
                            let mut last_pos = c2.last_mouse_pos.lock().unwrap();
                            if curr_pos.x != last_pos.0 || curr_pos.y != last_pos.1 {
                                has_mouse = true;
                                has_input_this_tick = true;
                                *last_pos = (curr_pos.x, curr_pos.y);
                            }
                        }

                        if has_mouse {
                            c2.idle_seconds.store(0, Ordering::SeqCst);
                            let now = chrono::Local::now();
                            let mut last = c2.last_mouse_time.lock().unwrap();
                            if (now - *last).num_seconds() >= 1 {
                                c2.mouse_active_seconds.fetch_add(1, Ordering::SeqCst);
                                *last = now;
                            }
                        }

                        // Unified Activity Tracking (Prevents 100% bug by not over-counting overlapping input)
                        if has_input_this_tick {
                            let now = chrono::Local::now();
                            if (now - last_combined_tick).num_seconds() >= 1 {
                                c2.combined_active_seconds.fetch_add(1, Ordering::SeqCst);
                                last_combined_tick = now;
                            }
                        }
                    }
                } else {
                    // Reset combined tick if not tracking to ensure next start is clean
                    last_combined_tick = chrono::Local::now();
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
    }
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
fn get_browser_url(_lower_app: &str, ext_state: Arc<crate::server::ExtensionState>) -> Option<String> {
    // 0. Priority: Browser Extension
    if let Some(url) = ext_state.current_url.lock().unwrap().clone() {
        return Some(url.url);
    }

    // 1. UI Automation Fallback
    {
        use uiautomation::controls::ControlType;
        use uiautomation::core::UIAutomation;
        use uiautomation::types::UIProperty;

        let automation = match UIAutomation::new() {
            Ok(a) => a,
            Err(e) => {
                log_event(&format!("URL Error: UIAutomation::new() failed: {}", e));
                return None;
            }
        };

        // Get active window
        let active = match get_active_window() {
            Ok(a) => a,
            Err(e) => {
                log_event(&format!("URL Error: Failed to get active window: {:?}", e));
                return None;
            },
        };
        
        // Parse HWND from string like "HWND(197602)"
        let hwnd_str = active.window_id.clone();
        let hwnd_val: isize = if hwnd_str.starts_with("HWND(") {
            hwnd_str.trim_start_matches("HWND(").trim_end_matches(')').parse().unwrap_or(0)
        } else {
            hwnd_str.parse().unwrap_or(0)
        };

        if hwnd_val == 0 { 
            log_event(&format!("URL Error: Could not parse HWND value from '{}'", active.window_id));
            return None; 
        }
        
        log_event(&format!("DEBUG URL: Parsed HWND={}", hwnd_val));

        let root = match automation.element_from_handle(hwnd_val.into()) {
            Ok(r) => { r },
            Err(_) => {
                log_event("DEBUG URL: element_from_handle failed, using desktop root");
                automation.get_root_element().ok()?
            }
        };

        let matcher = automation.create_matcher()
            .from(root.clone())
            .timeout(1500)
            .depth(30)
            .control_type(ControlType::Edit.into());
        
        let elements = matcher.find_all();
        if let Ok(elements) = elements {
            log_event(&format!("DEBUG URL: Found {} Edit controls", elements.len()));
            let mut logged_count = 0;
            for element in elements {
                let name = element.get_name().unwrap_or_default();
                let id = if let Ok(v) = element.get_property_value(UIProperty::AutomationId) { 
                    v.get_string().unwrap_or_else(|_| v.to_string())
                } else { 
                    "".to_string() 
                };
                
                if logged_count < 20 {
                    log_event(&format!("URL Candidate: Name='{}', ID='{}'", name, id));
                    logged_count += 1;
                }

                let n_low = name.to_lowercase();
                let id_low = id.to_lowercase();
                
                let mut is_match = false;
                if id_low == "addressedit61" || id_low == "address-edit-box" || id_low.contains("url") || id_low.contains("address") {
                    is_match = true;
                }
                if !is_match {
                    if n_low.contains("address") || n_low.contains("alamat") || n_low.contains("url") 
                        || n_low.contains("penelusuran") || n_low.contains("pencarian") || n_low.contains("search") {
                        is_match = true;
                    }
                }

                if is_match {
                    // Try multiple ways to get the URL
                    let mut value = String::new();
                    
                    // 1. Standard Value
                    if let Ok(v) = element.get_property_value(UIProperty::ValueValue) {
                        value = v.get_string().unwrap_or_else(|_| v.to_string());
                    }
                    
                    // 2. Legacy IAccessible Value
                    if value.is_empty() {
                         if let Ok(v) = element.get_property_value(UIProperty::LegacyIAccessibleValue) {
                            value = v.get_string().unwrap_or_else(|_| v.to_string());
                        }
                    }
                    
                    // 3. Name (some browsers put URL in name)
                    if value.is_empty() {
                        value = name.clone();
                    }

                    // Clean up UIAutomation wrappers if any persist
                    if value.starts_with("STRING(") && value.ends_with(")") {
                        value = value.trim_start_matches("STRING(").trim_end_matches(')').to_string();
                    }

                    if !value.is_empty() && (value.contains(".") || value.contains("://") || value.contains("localhost") || value.contains("/")) {
                        log_event(&format!("DEBUG URL SUCCESS: {}", value));
                        return Some(value);
                    } else {
                        log_event(&format!("URL Candidate Rejected: value='{}'", value));
                    }
                }
            }
        } else {
             log_event("DEBUG URL: find_all failed");
        }

        // === PASS 2: Firefox-specific (type-agnostic, by known ID/Name) ===
        // Firefox does NOT expose its address bar as Edit type, so we search all elements
        let all_elements = automation.create_matcher()
            .from(root.clone())
            .timeout(1000)
            .depth(30)
            .find_all();

        if let Ok(elements) = all_elements {
            log_event(&format!("DEBUG URL Pass2: Checking {} all-type elements", elements.len()));
            for element in &elements {
                let name = element.get_name().unwrap_or_default();
                let id = if let Ok(v) = element.get_property_value(UIProperty::AutomationId) {
                    v.get_string().unwrap_or_else(|_| v.to_string())
                } else {
                    "".to_string()
                };

                let n_low = name.to_lowercase();
                let id_low = id.to_lowercase();

                // Only match strong/specific address bar identifiers to avoid false positives
                let is_address_bar = id_low == "urlbar-input"
                    || id_low == "urlbar"
                    || id_low == "addressedit61"
                    || id_low == "address-edit-box"
                    || n_low == "search or enter address"
                    || n_low == "cari atau masukkan alamat"
                    || n_low == "address and search bar";

                if is_address_bar {
                    log_event(&format!("Pass2 Match: Name='{}', ID='{}'", name, id));
                    let mut value = String::new();

                    if let Ok(v) = element.get_property_value(UIProperty::ValueValue) {
                        value = v.get_string().unwrap_or_else(|_| v.to_string());
                    }
                    if value.is_empty() {
                        if let Ok(v) = element.get_property_value(UIProperty::LegacyIAccessibleValue) {
                            value = v.get_string().unwrap_or_else(|_| v.to_string());
                        }
                    }

                    // Clean up wrappers
                    if value.starts_with("STRING(") && value.ends_with(")") {
                        value = value.trim_start_matches("STRING(").trim_end_matches(')').to_string();
                    }

                    if !value.is_empty() && (value.contains(".") || value.contains("://") || value.contains("/")) {
                        log_event(&format!("DEBUG URL SUCCESS (Pass2): {}", value));
                        return Some(value);
                    }
                }
            }
        }
    }

    None
}

fn get_last_input_time() -> Option<u64> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut lii) != 0 {
            Some(lii.dwTime as u64)
        } else {
            None
        }
    }
}
