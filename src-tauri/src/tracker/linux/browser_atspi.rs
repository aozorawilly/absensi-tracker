use crate::tracker::{TrackerEvent, TrackerPlugin, TrackerSource};
use crate::tracker::permissions::SystemCapabilities;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_os = "windows"))]
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use crate::logging::log_event;

#[cfg(not(target_os = "windows"))]
pub struct AtSpiBrowserTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    ext_state: Arc<crate::server::ExtensionState>,
}

#[cfg(not(target_os = "windows"))]
impl AtSpiBrowserTracker {
    pub fn new(ext_state: Arc<crate::server::ExtensionState>) -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
            ext_state,
        }
    }
}

#[cfg(not(target_os = "windows"))]
impl TrackerPlugin for AtSpiBrowserTracker {
    fn name(&self) -> &'static str {
        "Browser_AT_SPI_Tracker"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        50
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.atspi_bus_available && caps.atspi_enabled
    }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let running_clone = self.running.clone();
        let tx_clone = tx.clone();
        let ext_state_clone = self.ext_state.clone();

        let handle = std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    log_event(&format!("[AT-SPI] Failed to build tokio runtime: {}", e));
                    return;
                }
            };

            rt.block_on(async move {
                #[cfg(target_os = "linux")]
                {
                    use atspi::connection::AccessibilityConnection;
                    use futures_util::StreamExt;
                    use std::time::Duration;
                    use active_win_pos_rs::get_active_window;
                    use atspi::proxy::accessible::AccessibleProxy;
                    use atspi::proxy::text::TextProxy;
                    use atspi::{Role, State};
                    use std::collections::VecDeque;
                    
                    let conn = match AccessibilityConnection::new().await {
                        Ok(c) => c,
                        Err(e) => {
                            log_event(&format!("[AT-SPI] Failed to connect to AT-SPI: {}", e));
                            return;
                        }
                    };
                    
                    let mut events = conn.event_stream();
                    
                    while running_clone.load(Ordering::SeqCst) {
                        // 500ms timeout for yielding control back to the while loop check
                        match tokio::time::timeout(Duration::from_millis(500), events.next()).await {
                            Ok(Some(Ok(ev))) => {
                                let ev_str = format!("{:?}", ev).to_lowercase();
                                if ev_str.contains("window:activate") || ev_str.contains("state-changed:focused") {
                                    
                                    // 1. Short-circuit check
                                    if crate::tracker::common::browser_extension::poll_extension_url(&ext_state_clone).is_some() {
                                        continue;
                                    }
                                    
                                    // 2. Active Window Whitelist Check
                                    let active_window = match get_active_window() {
                                        Ok(w) => w,
                                        Err(_) => continue,
                                    };
                                    
                                    let app_name = active_window.app_name.to_lowercase();
                                    if !app_name.contains("firefox") && !app_name.contains("chrome") && !app_name.contains("brave") && !app_name.contains("chromium") && !app_name.contains("edge") {
                                        continue;
                                    }
                                    
                                    // 3. BFS Traversal wrapped in 1500ms timeout
                                    let bfs_future = async {
                                        if let Ok(root) = conn.root_accessible_on_registry().await {
                                            if let Ok(apps) = root.get_children().await {
                                                let mut target_app = None;
                                                for app_ref in apps {
                                                    if let Ok(app_proxy) = AccessibleProxy::builder(conn.connection())
                                                        .destination(app_ref.name().unwrap().to_string()).unwrap()
                                                        .path(app_ref.path().clone()).unwrap()
                                                        .build().await 
                                                    {
                                                        if let Ok(name) = app_proxy.name().await {
                                                            let name_lower = name.to_lowercase();
                                                            if name_lower.contains("firefox") || name_lower.contains("chrome") || name_lower.contains("brave") || name_lower.contains("chromium") || name_lower.contains("edge") {
                                                                target_app = Some(app_proxy);
                                                                break;
                                                            }
                                                        }
                                                    }
                                                }
                                                
                                                if let Some(app) = target_app {
                                                    let mut queue = VecDeque::new();
                                                    queue.push_back((app, 0));
                                                    let mut nodes_visited = 0;
                                                    
                                                    while let Some((node, depth)) = queue.pop_front() {
                                                        nodes_visited += 1;
                                                        if nodes_visited > 200 {
                                                            log_event("[AT-SPI] BFS max nodes (200) reached. Aborting.");
                                                            break;
                                                        }
                                                        
                                                        if let Ok(role) = node.get_role().await {
                                                            if role == Role::Entry {
                                                                if let Ok(states) = node.get_state().await {
                                                                    if states.contains(State::Editable) {
                                                                        // Try extracting text
                                                                        if let Ok(text_proxy) = TextProxy::builder(conn.connection())
                                                                            .destination(node.inner().destination()).unwrap()
                                                                            .path(node.inner().path()).unwrap()
                                                                            .build().await 
                                                                        {
                                                                            if let Ok(text) = text_proxy.get_text(0, -1).await {
                                                                                if text.starts_with("http") || text.contains(".") {
                                                                                    let _ = tx_clone.send(TrackerEvent::URLChanged { 
                                                                                        url: text,
                                                                                        source: TrackerSource::AtSpi 
                                                                                    });
                                                                                    break;
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        
                                                        if depth < 10 {
                                                            if let Ok(children) = node.get_children().await {
                                                                for child_ref in children {
                                                                    if let Ok(child_proxy) = AccessibleProxy::builder(conn.connection())
                                                                        .destination(child_ref.name().unwrap().to_string()).unwrap()
                                                                        .path(child_ref.path().clone()).unwrap()
                                                                        .build().await 
                                                                    {
                                                                        queue.push_back((child_proxy, depth + 1));
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    };
                                    
                                    match tokio::time::timeout(Duration::from_millis(1500), bfs_future).await {
                                        Ok(_) => {}
                                        Err(_) => {
                                            log_event("[AT-SPI] Timeout (1500ms) during BFS traversal.");
                                        }
                                    }
                                }
                            }
                            Ok(Some(Err(_))) | Ok(None) => {}
                            Err(_) => {}
                        }
                    }
                }
            });
        });

        *self.thread.lock().unwrap() = Some(handle);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        if let Some(h) = self.thread.lock().unwrap().take() {
            let _ = h.join();
        }
        Ok(())
    }
}
