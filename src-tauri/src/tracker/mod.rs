use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use crate::logging::log_event;
use crate::tracking::ActivityCounter;

pub mod permissions;
pub mod keyboard;
pub mod mouse;
pub mod idle;
pub mod active_window;
pub mod screenshot;
pub mod browser;
pub mod common;

pub mod linux;

#[cfg(target_os = "windows")]
pub mod windows;


#[cfg(test)]
pub mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackerSource {
    Extension,
    AtSpi,
    WindowTitle,
}

#[derive(Debug, Clone)]
pub enum TrackerEvent {
    KeyboardActive(u32),
    MouseActive { clicks: u32, #[allow(dead_code)] moves: u32 },
    WindowChanged { app: String, title: String },
    IdleUpdated(u32),
    #[allow(dead_code)]
    ScreenshotTaken(Vec<u8>),
    URLChanged { url: String, source: TrackerSource },
}

pub trait TrackerPlugin: Send + Sync {
    fn name(&self) -> &'static str;
    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String>;
    fn stop(&self) -> Result<(), String>;
    fn priority(&self, caps: &permissions::SystemCapabilities) -> u32;
    fn is_supported(&self, caps: &permissions::SystemCapabilities) -> bool;
}

pub struct TrackerManager {
    counter: Arc<ActivityCounter>,
    is_running: Arc<AtomicBool>,
    event_tx: std::sync::Mutex<UnboundedSender<TrackerEvent>>,
    event_rx: std::sync::Mutex<Option<UnboundedReceiver<TrackerEvent>>>,
    active_plugins: std::sync::Mutex<Vec<Arc<dyn TrackerPlugin>>>,
    health_thread: std::sync::Mutex<Option<JoinHandle<()>>>,
    aggregator_running: Arc<AtomicBool>,
}

impl TrackerManager {
    pub fn new(counter: Arc<ActivityCounter>) -> Self {
        let (tx, rx) = unbounded_channel();
        Self {
            counter,
            is_running: Arc::new(AtomicBool::new(false)),
            event_tx: std::sync::Mutex::new(tx),
            event_rx: std::sync::Mutex::new(Some(rx)),
            active_plugins: std::sync::Mutex::new(Vec::new()),
            health_thread: std::sync::Mutex::new(None),
            aggregator_running: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn start(&self, ext_state: Arc<crate::server::ExtensionState>, record_activity: bool, track_apps_urls: bool) {
        if self.is_running.swap(true, Ordering::SeqCst) {
            log_event("TrackerManager: Already running.");
            return;
        }

        log_event("TrackerManager: Starting event aggregator and plugins...");

        // Buat channel baru setiap kali start() dipanggil.
        // Ini memastikan aggregator loop SELALU fresh setelah stop-start cycle.
        // Thread aggregator lama akan berhenti sendiri ketika aggregator_running = false.
        let (new_tx, new_rx) = unbounded_channel::<TrackerEvent>();
        {
            let mut tx_guard = self.event_tx.lock().unwrap();
            *tx_guard = new_tx;
        }
        {
            let mut rx_guard = self.event_rx.lock().unwrap();
            *rx_guard = Some(new_rx);
        }

        // Ambil rx dari slot yang baru saja diisi
        let mut rx_opt = self.event_rx.lock().unwrap();
        let mut rx = match rx_opt.take() {
            Some(r) => r,
            None => {
                log_event("TrackerManager Error: Event receiver unexpectedly missing after channel creation!");
                return;
            }
        };
        drop(rx_opt);

        // Stop aggregator lama (jika ada)
        self.aggregator_running.store(false, Ordering::SeqCst);
        // Tandai aggregator baru sebagai running
        self.aggregator_running.store(true, Ordering::SeqCst);
        let aggregator_flag = self.aggregator_running.clone();

        // Spawns Event Aggregator loop FOREVER (or until channel disconnected / flag false)
        let counter_clone = self.counter.clone();
        
        std::thread::spawn(move || {
            let mut last_kb_sec: i64 = 0;
            let mut last_mouse_sec: i64 = 0;
            let mut last_combined_sec: i64 = 0;
            
            loop {
                // Hentikan loop kalau flag sudah dimatikan (start() dipanggil lagi)
                if !aggregator_flag.load(Ordering::SeqCst) {
                    log_event("TrackerManager: Aggregator exiting (superseded by new start).");
                    break;
                }
                match rx.try_recv() {
                    Ok(event) => {
                        if !counter_clone.is_tracking.load(Ordering::SeqCst) {
                            continue;
                        }
                    let mut has_input = false;
                    match event {
                        TrackerEvent::KeyboardActive(count) => {
                            crate::tracker::idle::record_input_activity();
                            counter_clone.keys_count.fetch_add(count as i32, Ordering::SeqCst);
                            counter_clone.idle_seconds.store(0, Ordering::SeqCst);
                            let current_sec = chrono::Utc::now().timestamp();
                            if current_sec > last_kb_sec {
                                counter_clone.kb_active_seconds.fetch_add(1, Ordering::SeqCst);
                                last_kb_sec = current_sec;
                            }
                            has_input = true;
                        }
                        TrackerEvent::MouseActive { clicks, moves: _ } => {
                            crate::tracker::idle::record_input_activity();
                            if clicks > 0 {
                                counter_clone.clicks_count.fetch_add(clicks as i32, Ordering::SeqCst);
                            }
                            counter_clone.idle_seconds.store(0, Ordering::SeqCst);
                            let current_sec = chrono::Utc::now().timestamp();
                            if current_sec > last_mouse_sec {
                                counter_clone.mouse_active_seconds.fetch_add(1, Ordering::SeqCst);
                                last_mouse_sec = current_sec;
                            }
                            has_input = true;
                        }
                        TrackerEvent::WindowChanged { app, title } => {
                            let mut last_win = counter_clone.last_window.lock().unwrap();
                            *last_win = Some(format!("{} - {}", app, title));
                            
                            let mut last_app = counter_clone.last_track_app.lock().unwrap();
                            *last_app = Some(app);
                        }
                        TrackerEvent::IdleUpdated(secs) => {
                            counter_clone.idle_seconds.store(secs as i32, Ordering::SeqCst);
                        }
                        TrackerEvent::ScreenshotTaken(_data) => {
                            // Handled by manual scheduling
                        }
                        TrackerEvent::URLChanged { url, source } => {
                            let mut accept = true;
                            {
                                let last_src = counter_clone.last_url_source.lock().unwrap();
                                let last_ts = counter_clone.last_url_timestamp.lock().unwrap();
                                
                                match source {
                                    TrackerSource::Extension => { accept = true; }
                                    TrackerSource::AtSpi => {
                                        if let Some(src) = last_src.as_ref() {
                                            if src == &TrackerSource::Extension {
                                                if let Some(ts) = last_ts.as_ref() {
                                                    if ts.elapsed().as_secs() as i64 <= crate::tracker::common::browser_extension::URL_FRESHNESS_THRESHOLD_SECS {
                                                        accept = false;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    TrackerSource::WindowTitle => {
                                        if let Some(src) = last_src.as_ref() {
                                            if src == &TrackerSource::Extension || src == &TrackerSource::AtSpi {
                                                if let Some(ts) = last_ts.as_ref() {
                                                    if ts.elapsed().as_secs() as i64 <= crate::tracker::common::browser_extension::URL_FRESHNESS_THRESHOLD_SECS {
                                                        accept = false;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            if accept {
                                let mut last_url = counter_clone.last_real_url.lock().unwrap();
                                
                                let title = {
                                    let lock = counter_clone.last_window.lock().unwrap();
                                    lock.clone().unwrap_or_else(|| url.clone())
                                };
                                
                                let domain = {
                                    let mut check_url = url.clone();
                                    if !check_url.starts_with("http") {
                                        check_url = format!("http://{}", check_url);
                                    }
                                    if let Ok(parsed) = url::Url::parse(&check_url) {
                                        if let Some(host) = parsed.host_str() {
                                            host.trim_start_matches("www.").to_string()
                                        } else {
                                            url.clone()
                                        }
                                    } else {
                                        url.clone()
                                    }
                                };
                                
                                *last_url = Some((url, title, domain));
                                *counter_clone.last_url_source.lock().unwrap() = Some(source);
                                *counter_clone.last_url_timestamp.lock().unwrap() = Some(std::time::Instant::now());
                            }
                        }
                    }

                    if has_input {
                        let current_sec = chrono::Utc::now().timestamp();
                        if current_sec > last_combined_sec {
                            counter_clone.combined_active_seconds.fetch_add(1, Ordering::SeqCst);
                            last_combined_sec = current_sec;
                        }
                    }
                    } // closes Ok(event) => {
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                        log_event("TrackerManager: Event aggregator channel disconnected. Exiting loop.");
                        break;
                    }
                }
            }
        });

        // Initialize and start plugins (gunakan tx terbaru)
        crate::logging::log_event(&format!("[TrackerManager] start: record_activity={}, track_apps_urls={}", record_activity, track_apps_urls));
        self.initialize_and_start_plugins(ext_state, record_activity, track_apps_urls);

        // Supervisor loop every 30s
        let manager_tx = self.event_tx.lock().unwrap().clone();
        let is_running_h = self.is_running.clone();
        let active_plugins_h = self.active_plugins.lock().unwrap().clone();
        let handle = std::thread::spawn(move || {
            while is_running_h.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_secs(30));
                if !is_running_h.load(Ordering::SeqCst) {
                    break;
                }
                log_event("TrackerManager: Supervisor running health check...");
                for p in &active_plugins_h {
                    let name = p.name();
                    let res = std::panic::catch_unwind(|| {
                        // Place potential checks or pings on the plugin here
                    });
                    if res.is_err() {
                        log_event(&format!("TrackerManager: Supervisor detected crash in {}. Recovering...", name));
                        let _ = p.stop();
                        let _ = p.start(manager_tx.clone());
                    }
                }
            }
        });
        *self.health_thread.lock().unwrap() = Some(handle);
    }

    pub fn stop(&self) {
        if !self.is_running.swap(false, Ordering::SeqCst) {
            return;
        }
        log_event("TrackerManager: Stopping all workers and plugins...");
        // Sinyal ke aggregator thread untuk berhenti
        self.aggregator_running.store(false, Ordering::SeqCst);
        let mut plugins = self.active_plugins.lock().unwrap();
        for p in plugins.iter() {
            let _ = p.stop();
        }
        plugins.clear();
    }

    fn initialize_and_start_plugins(&self, ext_state: Arc<crate::server::ExtensionState>, record_activity: bool, track_apps_urls: bool) {
        let caps = permissions::get_capabilities();
        let mut active = self.active_plugins.lock().unwrap();
        active.clear();
        // Ambil tx terbaru untuk dikirim ke plugin
        let current_tx = self.event_tx.lock().unwrap().clone();

        #[cfg(target_os = "windows")]
        {
            let chosen = windows::active_plugins(ext_state, record_activity, track_apps_urls);
            for p in chosen {
                log_event(&format!("TrackerManager: Selecting active plugin '{}'", p.name()));
                match p.start(current_tx.clone()) {
                    Ok(_) => {
                        log_event(&format!("TrackerManager: Successfully started '{}'", p.name()));
                        active.push(p);
                    }
                    Err(err) => {
                        log_event(&format!("TrackerManager: Failed starting '{}': {}. Transitioning to fallback...", p.name(), err));
                    }
                }
            }
            return;
        }

        #[cfg(not(target_os = "windows"))]
        {
            let candidates: Vec<Arc<dyn TrackerPlugin>> = vec![
                // Keyboard
                Arc::new(keyboard::EvdevKeyboardTracker::new()),
                Arc::new(crate::tracker::common::keyboard_device_query::DeviceQueryKeyboardTracker::new()),

                // Mouse
                Arc::new(mouse::EvdevMouseTracker::new()),
                Arc::new(crate::tracker::common::mouse_device_query::DeviceQueryMouseTracker::new()),

                // Screenshots
                Arc::new(screenshot::PortalScreenshotCapturer::new()),
                Arc::new(screenshot::GnomeScreenshotCapturer::new()),
                Arc::new(crate::tracker::common::screenshot_crate::CrateScreenshotCapturer::new()),
                Arc::new(screenshot::GrimScreenshotCapturer::new()),
                Arc::new(screenshot::GnomeScreenshotCliCapturer::new()),
                Arc::new(screenshot::SpectacleScreenshotCapturer::new()),
                Arc::new(screenshot::ScrotScreenshotCapturer::new()),

                // Idle Detector
                Arc::new(idle::MutterIdleTracker::new()),
                Arc::new(idle::ScreenSaverIdleTracker::new()),
                Arc::new(idle::EvdevSoftwareIdleTracker::new()),

                // Active Window
                Arc::new(active_window::X11ActiveWindowTracker::new()),
                Arc::new(active_window::WaylandCompositorActiveWindowTracker::new()),

                // Browser
                Arc::new(browser::BrowserUrlTracker::new(ext_state.clone())),
                Arc::new(linux::browser_atspi::AtSpiBrowserTracker::new(ext_state)),
            ];

            let kb = if record_activity { select_best_plugin(&candidates, "keyboard", caps) } else { None };
            let ms = if record_activity { select_best_plugin(&candidates, "mouse", caps) } else { None };
            let ss = select_best_plugin(&candidates, "screenshot", caps);
            let id = select_best_plugin(&candidates, "idle", caps);
            let aw = if track_apps_urls { select_best_plugin(&candidates, "window", caps) } else { None };
            let mut chosen = Vec::new();
            if let Some(p) = kb { chosen.push(p); }
            if let Some(p) = ms { chosen.push(p); }
            if let Some(p) = ss { chosen.push(p); }
            if let Some(p) = id { chosen.push(p); }
            if let Some(p) = aw { chosen.push(p); }
            
            // For browsers, we want ALL supported plugins to run concurrently
            // because arbitration is handled inside the event aggregator.
            if track_apps_urls {
                for p in candidates.iter() {
                    if p.name().to_lowercase().contains("browser") && p.is_supported(caps) {
                        chosen.push(p.clone());
                    }
                }
            }

            for p in chosen {
                log_event(&format!("TrackerManager: Selecting active plugin '{}'", p.name()));
                match p.start(current_tx.clone()) {
                    Ok(_) => {
                        log_event(&format!("TrackerManager: Successfully started '{}'", p.name()));
                        active.push(p);
                    }
                    Err(err) => {
                        log_event(&format!("TrackerManager: Failed starting '{}': {}. Transitioning to fallback...", p.name(), err));
                    }
                }
            }
        }
    }
}

fn select_best_plugin(
    candidates: &[Arc<dyn TrackerPlugin>],
    feature: &str,
    caps: &permissions::SystemCapabilities,
) -> Option<Arc<dyn TrackerPlugin>> {
    let mut matching: Vec<Arc<dyn TrackerPlugin>> = candidates
        .iter()
        .filter(|p| p.name().to_lowercase().contains(feature) && p.is_supported(caps))
        .cloned()
        .collect();

    matching.sort_by_key(|b| std::cmp::Reverse(b.priority(caps)));
    matching.into_iter().next()
}

pub fn get_diagnostics_report() -> String {
    let caps = permissions::get_capabilities();
    serde_json::to_string_pretty(caps).unwrap_or_else(|_| "{}".to_string())
}

