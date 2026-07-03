use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::{self, SystemCapabilities};
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::logging::log_event;
use screenshots::Screen;
use screenshots::image::DynamicImage;

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.gnome.Shell.Screenshot",
    default_service = "org.gnome.Shell.Screenshot",
    default_path = "/org/gnome/Shell/Screenshot"
)]
trait GNOMEScreenshot {
    fn screenshot(&self, include_cursor: bool, flash: bool, filename: &str) -> zbus::Result<(bool, String)>;
}

// Helper to convert images to standard JPEG for supabase
fn to_jpeg_buffer(img: &DynamicImage) -> Option<Vec<u8>> {
    let mut jpeg_data = Vec::new();
    let mut encoder = screenshots::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_data, 60);
    if encoder.encode_image(img).is_ok() {
        Some(jpeg_data)
    } else {
        None
    }
}

// 1. Portal Screenshot
pub struct PortalScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl PortalScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for PortalScreenshotCapturer {
    fn name(&self) -> &'static str {
        "Screenshot_Portal"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        100
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.portal_available
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        let _running_clone = self.running.clone();
        
        std::thread::spawn(move || {
            // Screen tracking schedules captures on-demand. In our plugin manager,
            // we will let the main loop or events request a screenshot, or the plugin
            // can poll. Wait! Screenshots are taken at randomized times triggered by lib.rs scheduler,
            // NOT continuously!
            // Wait, how does the Scheduler trigger a screenshot?
            // The scheduler calls `take_screenshot`. If we are using the plugin architecture,
            // the TrackerManager can expose a Method: `pub fn capture_screenshot(&self) -> Result<Vec<u8>, String>`
            // which queries the best active screenshot plugin to immediately capture and return the buffer!
            // This is perfect because it doesn't run continuously on a thread, but is triggered on-demand!
        });
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// 2. Gnome Screenshot D-Bus
pub struct GnomeScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl GnomeScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for GnomeScreenshotCapturer {
    fn name(&self) -> &'static str {
        "Screenshot_GnomeDBus"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        90
    }

    fn is_supported(&self, caps: &SystemCapabilities) -> bool {
        caps.gnome_idle_available
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// 3. Screen Crate Screenshot
pub struct CrateScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl CrateScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for CrateScreenshotCapturer {
    fn name(&self) -> &'static str {
        "Screenshot_ScreenshotsCrate"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        80
    }

    fn is_supported(&self, _caps: &SystemCapabilities) -> bool {
        true
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// 4. Grim Screenshot (wlroots CLI)
pub struct GrimScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl GrimScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for GrimScreenshotCapturer {
    fn name(&self) -> &'static str {
        "Screenshot_Grim"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        70
    }

    fn is_supported(&self, _caps: &SystemCapabilities) -> bool {
        // Checked dynamically at run
        true
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// 5. Gnome Screenshot CLI
pub struct GnomeScreenshotCliCapturer {
    running: Arc<AtomicBool>,
}

impl GnomeScreenshotCliCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for GnomeScreenshotCliCapturer {
    fn name(&self) -> &'static str {
        "Screenshot_GnomeScreenshotCli"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        60
    }

    fn is_supported(&self, _caps: &SystemCapabilities) -> bool {
        true
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// 6. Spectacle Screenshot CLI
pub struct SpectacleScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl SpectacleScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for SpectacleScreenshotCapturer {
    fn name(&self) -> &'static str {
        "Screenshot_Spectacle"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        50
    }

    fn is_supported(&self, _caps: &SystemCapabilities) -> bool {
        true
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// 7. Scrot Screenshot CLI
pub struct ScrotScreenshotCapturer {
    running: Arc<AtomicBool>,
}

impl ScrotScreenshotCapturer {
    pub fn new() -> Self {
        Self { running: Arc::new(AtomicBool::new(false)) }
    }
}

impl TrackerPlugin for ScrotScreenshotCapturer {
    fn name(&self) -> &'static str {
        "Screenshot_Scrot"
    }

    fn priority(&self, _caps: &SystemCapabilities) -> u32 {
        45
    }

    fn is_supported(&self, _caps: &SystemCapabilities) -> bool {
        true
    }

    fn start(&self, _tx: UnboundedSender<TrackerEvent>) -> Result<(), String> {
        self.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

// Expose execution capability for screenshots
pub trait ScreenshotCapturerSpecific {
    fn capture(&self, blur_factor: Option<u32>) -> Result<Vec<u8>, String>;
}

impl ScreenshotCapturerSpecific for PortalScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
        #[cfg(target_os = "linux")]
        {
            let temp_path = std::env::temp_dir().join(format!("portal_ss_{}.png", chrono::Utc::now().timestamp()));
            let temp_str = temp_path.to_string_lossy().to_string();

            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let conn = rt.block_on(async { zbus::Connection::session().await }).map_err(|e| e.to_string())?;

            // DBus Portal Screenshot API call org.freedesktop.portal.Screenshot to capture screen
            // Since we need to wait for interactive approvals if not pre-approved, we set a 3-second timeout
            let res = rt.block_on(async {
                tokio::time::timeout(std::time::Duration::from_millis(3000), conn.call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.Screenshot"),
                    "Screenshot",
                    // parent_window (str), options (dict/table)
                    &("", std::collections::HashMap::<String, zbus::zvariant::Value>::new()),
                )).await
            });

            match res {
                Ok(Ok(_reply)) => {
                    // Portals usually save to a standard path or send an image path back.
                    // If successfully captured, we check if the file exists and read it.
                    if let Ok(img) = screenshots::image::open(&temp_str) {
                        let data = to_jpeg_buffer(&img).ok_or("Failed converting Portal png to Jpeg")?;
                        let _ = std::fs::remove_file(&temp_str);
                        return Ok(data);
                    }
                    Err("Portal screenshot succeeded but image file unreachable".to_string())
                }
                Ok(Err(e)) => Err(format!("Portal screenshot call error: {}", e)),
                Err(_) => Err("Portal screenshot call timed out".to_string()),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err("Portal not supported on Windows/macOS".to_string())
        }
    }
}

impl ScreenshotCapturerSpecific for GnomeScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
        #[cfg(target_os = "linux")]
        {
            let temp_path = format!("{}/gnome_ss.png", std::env::temp_dir().to_string_lossy());
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            let conn = rt.block_on(async { zbus::Connection::session().await }).map_err(|e| e.to_string())?;
            
            let proxy = rt.block_on(async { GNOMEScreenshotProxy::new(&conn).await }).map_err(|e| e.to_string())?;
            let res = rt.block_on(async {
                tokio::time::timeout(std::time::Duration::from_millis(2000), proxy.screenshot(true, false, &temp_path)).await
            });

            if let Ok(Ok((success, path))) = res {
                if success {
                    if let Ok(img) = screenshots::image::open(&path) {
                        if let Some(jpg) = to_jpeg_buffer(&img) {
                            let _ = std::fs::remove_file(&path);
                            return Ok(jpg);
                        }
                    }
                    let _ = std::fs::remove_file(&path);
                }
            }
            Err("Gnome D-Bus screenshot failed".to_string())
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err("Gnome D-Bus not supported on Windows/macOS".to_string())
        }
    }
}

impl ScreenshotCapturerSpecific for CrateScreenshotCapturer {
    fn capture(&self, blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
        let screens = Screen::all().map_err(|e| e.to_string())?;
        if let Some(screen) = screens.first() {
            let buffer = screen.capture().map_err(|e| e.to_string())?;
            let mut dynamic_image = DynamicImage::ImageRgba8(buffer);
            
            if let Some(factor) = blur_factor {
                if factor > 1 {
                    let width = dynamic_image.width();
                    let height = dynamic_image.height();
                    let small = dynamic_image.resize(
                        (width / factor).max(1),
                        (height / factor).max(1),
                        screenshots::image::imageops::FilterType::Triangle,
                    );
                    dynamic_image = small.resize(width, height, screenshots::image::imageops::FilterType::Nearest);
                }
            }

            to_jpeg_buffer(&dynamic_image).ok_or_else(|| "Failed converting capture to JPEG".to_string())
        } else {
            Err("No screens available inside screenshots crate".to_string())
        }
    }
}

impl ScreenshotCapturerSpecific for GrimScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
        let temp_path = std::env::temp_dir().join(format!("grim_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("grim")
            .arg(&temp_str)
            .output()
            .map_err(|e| format!("Grim launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(jpg) = to_jpeg_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(jpg);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err("Grim capture failed or tool not installed".to_string())
    }
}

impl ScreenshotCapturerSpecific for GnomeScreenshotCliCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
        let temp_path = std::env::temp_dir().join(format!("gnome_cli_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("gnome-screenshot")
            .args(["-f", &temp_str])
            .output()
            .map_err(|e| format!("gnome-screenshot CLI launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(jpg) = to_jpeg_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(jpg);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err("gnome-screenshot CLI capture failed".to_string())
    }
}

impl ScreenshotCapturerSpecific for SpectacleScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
        let temp_path = std::env::temp_dir().join(format!("spectacle_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("spectacle")
            .args(["-b", "-n", "-o", &temp_str])
            .output()
            .map_err(|e| format!("Spectacle launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(jpg) = to_jpeg_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(jpg);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err("Spectacle capture failed".to_string())
    }
}

impl ScreenshotCapturerSpecific for ScrotScreenshotCapturer {
    fn capture(&self, _blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
        let temp_path = std::env::temp_dir().join(format!("scrot_ss_{}.png", chrono::Utc::now().timestamp()));
        let temp_str = temp_path.to_string_lossy().to_string();

        let output = std::process::Command::new("scrot")
            .arg(&temp_str)
            .output()
            .map_err(|e| format!("Scrot launch failed: {}", e))?;

        if output.status.success() {
            if let Ok(img) = screenshots::image::open(&temp_str) {
                if let Some(jpg) = to_jpeg_buffer(&img) {
                    let _ = std::fs::remove_file(&temp_str);
                    return Ok(jpg);
                }
            }
            let _ = std::fs::remove_file(&temp_str);
        }
        Err("Scrot capture failed".to_string())
    }
}

#[allow(dead_code)]
fn is_command_available(_cmd: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("which")
            .arg(_cmd)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

pub fn capture_screen_with_fallbacks(blur_factor: Option<u32>) -> Result<Vec<u8>, String> {
    let caps = permissions::get_capabilities();
    let mut errors = Vec::new();
    
    // Ordered candidate plugins (Portal -> Gnome D-Bus -> screenshots crate -> grim -> gnome-screenshot -> spectacle -> scrot)
    let candidates: Vec<(Arc<dyn ScreenshotCapturerSpecific>, &'static str)> = vec![
        (Arc::new(PortalScreenshotCapturer::new()), "Screenshot_Portal"),
        (Arc::new(GnomeScreenshotCapturer::new()), "Screenshot_GnomeDBus"),
        (Arc::new(CrateScreenshotCapturer::new()), "Screenshot_ScreenshotsCrate"),
        (Arc::new(GrimScreenshotCapturer::new()), "Screenshot_Grim"),
        (Arc::new(GnomeScreenshotCliCapturer::new()), "Screenshot_GnomeScreenshotCli"),
        (Arc::new(SpectacleScreenshotCapturer::new()), "Screenshot_Spectacle"),
        (Arc::new(ScrotScreenshotCapturer::new()), "Screenshot_Scrot"),
    ];

    for (plugin, name) in candidates {
        let is_ok = match name {
            "Screenshot_Portal" => caps.portal_available,
            "Screenshot_GnomeDBus" => caps.gnome_idle_available,
            "Screenshot_ScreenshotsCrate" => true,
            "Screenshot_Grim" => is_command_available("grim"),
            "Screenshot_GnomeScreenshotCli" => is_command_available("gnome-screenshot"),
            "Screenshot_Spectacle" => is_command_available("spectacle"),
            "Screenshot_Scrot" => is_command_available("scrot"),
            _ => false,
        };

        if is_ok {
            log_event(&format!("ScreenshotManager: Trying screenshot via {}", name));
            match plugin.capture(blur_factor) {
                Ok(data) => {
                    log_event(&format!("ScreenshotManager: Successfully captured screenshot via {}", name));
                    return Ok(data);
                }
                Err(err) => {
                    let err_msg = format!("{}: {}", name, err);
                    log_event(&format!("ScreenshotManager: Error taking screenshot: {} -> Trying fallback...", err_msg));
                    errors.push(err_msg);
                }
            }
        }
    }
    
    let all_errs = errors.join("; ");
    log_event(&format!("ScreenshotManager: All screenshot methods failed! Error stack: {}", all_errs));
    Err(format!("All screenshot methods failed: {}", all_errs))
}

