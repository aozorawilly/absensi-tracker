use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::logging::log_event;
use active_win_pos_rs::get_active_window;

// ─── X11 Active Window Tracker ───────────────────────────────────────────────

pub struct X11ActiveWindowTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl X11ActiveWindowTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for X11ActiveWindowTracker {
    fn name(&self) -> &'static str { "ActiveWindow_X11" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 100 }
    fn is_supported(&self, caps: &SystemCapabilities) -> bool { caps.session == "x11" }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) { return Ok(()); }
        let running_clone = self.running.clone();
        let tx_clone = tx.clone();
        let handle = std::thread::spawn(move || {
            while running_clone.load(Ordering::SeqCst) {
                match get_active_window() {
                    Ok(win) => {
                        let app = win.process_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let _ = tx_clone.send(TrackerEvent::WindowChanged { app, title: win.title });
                    }
                    Err(e) => {
                        log_event(&format!("ActiveWindow_X11: Failed: {:?}", e));
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
        *self.thread.lock().unwrap() = Some(handle);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        if let Some(h) = self.thread.lock().unwrap().take() { let _ = h.join(); }
        Ok(())
    }
}

// ─── Wayland Active Window Tracker ───────────────────────────────────────────
// Priority fallback chain:
//   1. Hyprland  → hyprctl activewindow -j            [100% reliable]
//   2. Sway      → swaymsg -t get_tree                [100% reliable]
//   3. xdotool   → getactivewindow (XWayland apps)    [GNOME/KDE]
//   4. GNOME     → gdbus Shell.Eval                   [GNOME <45]
//   5. KDE       → qdbus + wmctrl                     [KDE fallback]
//   6. /proc     → process scan                       [Last resort]

pub struct WaylandCompositorActiveWindowTracker {
    running: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl WaylandCompositorActiveWindowTracker {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl TrackerPlugin for WaylandCompositorActiveWindowTracker {
    fn name(&self) -> &'static str { "ActiveWindow_WaylandCompositor" }
    fn priority(&self, _caps: &SystemCapabilities) -> u32 { 50 }
    fn is_supported(&self, caps: &SystemCapabilities) -> bool { caps.session == "wayland" }

    fn start(&self, tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) { return Ok(()); }
        let running_clone = self.running.clone();
        let tx_clone = tx.clone();

        let handle = std::thread::spawn(move || {
            let caps = crate::tracker::permissions::get_capabilities();
            let mut last_app = String::new();
            let mut last_title = String::new();

            log_event(&format!(
                "ActiveWindow_Wayland: Starting. Hyprland={} Sway={} xdotool={} KWin={} DE={}",
                caps.hyprland_available, caps.sway_available,
                caps.xdotool_available, caps.kwin_dbus_available, caps.desktop
            ));

            while running_clone.load(Ordering::SeqCst) {
                if let Some((app, title)) = get_wayland_active_window(caps) {
                    if app != last_app || title != last_title {
                        last_app = app.clone();
                        last_title = title.clone();
                        let _ = tx_clone.send(TrackerEvent::WindowChanged { app, title });
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });

        *self.thread.lock().unwrap() = Some(handle);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        if let Some(h) = self.thread.lock().unwrap().take() { let _ = h.join(); }
        Ok(())
    }
}

// ─── Master dispatcher ────────────────────────────────────────────────────────

fn get_wayland_active_window(caps: &'static SystemCapabilities) -> Option<(String, String)> {
    if caps.hyprland_available {
        if let Some(r) = get_hyprland_active_window() { return Some(r); }
    }
    if caps.sway_available {
        if let Some(r) = get_sway_active_window() { return Some(r); }
    }
    if caps.xdotool_available {
        if let Some(r) = get_xdotool_active_window() { return Some(r); }
    }
    if caps.desktop == "gnome" {
        if let Some(r) = get_gnome_shell_active_window() { return Some(r); }
    }
    if caps.kwin_dbus_available {
        if let Some(r) = get_kwin_active_window() { return Some(r); }
    }
    get_proc_active_process()
}

// ─── 1. Hyprland ─────────────────────────────────────────────────────────────

fn get_hyprland_active_window() -> Option<(String, String)> {
    let output = std::process::Command::new("hyprctl")
        .args(["activewindow", "-j"])
        .output().ok()?;

    if !output.status.success() || output.stdout.is_empty() { return None; }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let class = json.get("class")?.as_str().unwrap_or("").to_string();
    let title = json.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if class.is_empty() { return None; }
    Some((class, title))
}

// ─── 2. Sway / wlroots ───────────────────────────────────────────────────────

fn get_sway_active_window() -> Option<(String, String)> {
    let output = std::process::Command::new("swaymsg")
        .args(["-t", "get_tree"])
        .output().ok()?;

    if !output.status.success() || output.stdout.is_empty() { return None; }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    find_sway_focused_node(&json)
}

fn find_sway_focused_node(node: &serde_json::Value) -> Option<(String, String)> {
    let focused = node.get("focused").and_then(|v| v.as_bool()).unwrap_or(false);
    let node_type = node.get("type").and_then(|v| v.as_str()).unwrap_or("");

    if focused && (node_type == "con" || node_type == "floating_con") {
        let app = node.get("app_id")
            .and_then(|v| v.as_str()).filter(|s| !s.is_empty())
            .or_else(|| {
                node.get("window_properties")
                    .and_then(|wp| wp.get("class"))
                    .and_then(|v| v.as_str()).filter(|s| !s.is_empty())
            })
            .unwrap_or("unknown")
            .to_string();
        let title = node.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        return Some((app, title));
    }

    for key in &["nodes", "floating_nodes"] {
        if let Some(children) = node.get(key).and_then(|v| v.as_array()) {
            for child in children {
                if let Some(r) = find_sway_focused_node(child) { return Some(r); }
            }
        }
    }
    None
}

// ─── 3. xdotool (XWayland — GNOME/KDE) ──────────────────────────────────────

fn get_xdotool_active_window() -> Option<(String, String)> {
    let id_out = std::process::Command::new("xdotool")
        .arg("getactivewindow").output().ok()?;
    if !id_out.status.success() || id_out.stdout.is_empty() { return None; }

    let win_id = String::from_utf8_lossy(&id_out.stdout).trim().to_string();

    let title = std::process::Command::new("xdotool")
        .args(["getwindowname", &win_id]).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let app = std::process::Command::new("xdotool")
        .args(["getwindowclassname", &win_id]).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    if app.is_empty() && title.is_empty() { return None; }
    Some((if app.is_empty() { "unknown".to_string() } else { app }, title))
}

// ─── 4. GNOME Shell D-Bus Eval ───────────────────────────────────────────────

fn get_gnome_shell_active_window() -> Option<(String, String)> {
    let class_out = std::process::Command::new("gdbus")
        .args([
            "call", "--session",
            "--dest", "org.gnome.Shell",
            "--object-path", "/org/gnome/Shell",
            "--method", "org.gnome.Shell.Eval",
            "let a=global.get_window_actors().find(w=>w.meta_window.has_focus()); a?a.meta_window.get_wm_class():''"
        ]).output().ok()?;

    if !class_out.status.success() { return None; }
    let app = parse_gdbus_result(&String::from_utf8_lossy(&class_out.stdout))?;
    if app.is_empty() { return None; }

    let title_out = std::process::Command::new("gdbus")
        .args([
            "call", "--session",
            "--dest", "org.gnome.Shell",
            "--object-path", "/org/gnome/Shell",
            "--method", "org.gnome.Shell.Eval",
            "let a=global.get_window_actors().find(w=>w.meta_window.has_focus()); a?a.meta_window.get_title():''"
        ]).output().ok()?;

    let title = if title_out.status.success() {
        parse_gdbus_result(&String::from_utf8_lossy(&title_out.stdout)).unwrap_or_default()
    } else { String::new() };

    Some((app, title))
}

/// Parse `(true, 'Firefox',)` → `"Firefox"`
fn parse_gdbus_result(raw: &str) -> Option<String> {
    let inner = raw.trim().trim_start_matches('(').trim_end_matches(')').trim_end_matches(',');
    let val = inner.splitn(2, ',').nth(1)?.trim().trim_matches('\'').trim_matches('"').to_string();
    if val.is_empty() { None } else { Some(val) }
}

// ─── 5. KDE KWin + wmctrl ────────────────────────────────────────────────────

fn get_kwin_active_window() -> Option<(String, String)> {
    // Verify KWin responds
    let kwin_check = std::process::Command::new("qdbus")
        .args(["org.kde.KWin", "/KWin", "org.kde.KWin.activeWindow"])
        .output().ok()?;
    if !kwin_check.status.success() { return None; }

    // Use wmctrl to list windows and pick the focused one
    let wmctrl_out = std::process::Command::new("wmctrl")
        .args(["-lx"]).output().ok()?;
    if !wmctrl_out.status.success() { return None; }

    // wmctrl -lx: <wid> <desktop> <class.instance> <host> <title>
    // To find truly focused window, use xdotool as oracle and match
    let focused_id = std::process::Command::new("xdotool")
        .arg("getactivewindow").output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let output_str = String::from_utf8_lossy(&wmctrl_out.stdout);

    for line in output_str.lines() {
        let parts: Vec<&str> = line.splitn(5, ' ').collect();
        if parts.len() < 5 { continue; }

        let wid = parts[0];
        // Convert wmctrl hex id (0x...) to decimal for comparison with xdotool
        let wid_dec = u64::from_str_radix(wid.trim_start_matches("0x"), 16)
            .map(|n| n.to_string())
            .unwrap_or_default();

        if !focused_id.is_empty() && wid_dec != focused_id { continue; }

        let class_full = parts[2]; // e.g. "firefox.Firefox"
        let app = class_full.split('.').next().unwrap_or(class_full).to_string();
        let title = parts[4].to_string();
        if !app.is_empty() { return Some((app, title)); }
    }
    None
}

// ─── 6. /proc process scan (last resort) ─────────────────────────────────────

fn get_proc_active_process() -> Option<(String, String)> {
    let known = [
        "firefox", "chrome", "chromium", "brave", "vivaldi", "opera",
        "code", "cursor", "nvim", "vim", "emacs", "nano",
        "thunderbird", "slack", "discord", "telegram-desktop", "element",
        "nautilus", "dolphin", "thunar", "nemo", "pcmanfm",
        "gnome-terminal", "konsole", "kitty", "alacritty", "xterm", "foot",
        "libreoffice", "gimp", "inkscape", "obs",
    ];

    let proc = std::fs::read_dir("/proc").ok()?;
    for entry in proc.flatten() {
        let pid_str = entry.file_name().to_string_lossy().to_string();
        if !pid_str.chars().all(|c| c.is_ascii_digit()) { continue; }

        let comm_path = format!("/proc/{}/comm", pid_str);
        if let Ok(comm) = std::fs::read_to_string(&comm_path) {
            let pname = comm.trim().to_lowercase();
            for &k in &known {
                if pname.contains(k) {
                    return Some((k.to_string(), format!("{} (running)", k)));
                }
            }
        }
    }
    None
}
