use crate::logging::log_event;
use screenshots::image::DynamicImage;
use screenshots::Screen;

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.gnome.Shell.Screenshot",
    default_service = "org.gnome.Shell.Screenshot",
    default_path = "/org/gnome/Shell/Screenshot"
)]
trait GNOMEScreenshot {
    fn screenshot(&self, include_cursor: bool, flash: bool, filename: &str) -> zbus::Result<(bool, String)>;
}

#[cfg(target_os = "linux")]
#[zbus::proxy(
    interface = "org.freedesktop.portal.Screenshot",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait PortalScreenshot {
    /// Request a screenshot. This is the universal Wayland way.
    /// Note: This will trigger a system dialog asking for permission.
    fn screenshot(
        &self,
        parent_window: &str,
        options: std::collections::HashMap<&str, zbus::zvariant::Value<'_>>,
    ) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

/// Captures all screens and returns a list of JPEG buffers (one per screen).
pub fn capture_screen(blur_factor: Option<u32>) -> Option<Vec<Vec<u8>>> {
    let screens = Screen::all().ok()?;
    let mut all_screens_data = Vec::new();

    for (i, screen) in screens.into_iter().enumerate() {
        match screen.capture() {
            Ok(image_buffer) => {
                let mut dynamic_image = DynamicImage::ImageRgba8(image_buffer);

                // --- Blurring Logic (C#-style pixelation) ---
                if let Some(factor) = blur_factor {
                    if factor > 1 {
                        let width = dynamic_image.width();
                        let height = dynamic_image.height();
                        let small_width = (width / factor).max(1);
                        let small_height = (height / factor).max(1);

                        // Scale down (Bilinear)
                        let small = dynamic_image.resize(
                            small_width,
                            small_height,
                            screenshots::image::imageops::FilterType::Triangle,
                        );
                        // Scale up (Nearest)
                        dynamic_image = small.resize(
                            width,
                            height,
                            screenshots::image::imageops::FilterType::Nearest,
                        );
                    }
                }

                let mut jpeg_data = Vec::new();
                {
                    let mut encoder = screenshots::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_data, 60);
                    let _ = encoder.encode_image(&dynamic_image);
                }

                if !jpeg_data.is_empty() {
                    log_event(&format!(
                        "Captured Screen {} (Size: {} KB)",
                        i + 1,
                        jpeg_data.len() / 1024
                    ));
                    all_screens_data.push(jpeg_data);
                }
            }
            Err(e) => {
                log_event(&format!("Failed to capture screen {}: {}", i + 1, e));
            }
        }
    }

    if all_screens_data.is_empty() {
        // Fallback or specific implementation for Linux silent screenshots
        #[cfg(target_os = "linux")]
        {
            let temp_path = format!("{}/temp_ss.png", std::env::temp_dir().to_string_lossy());
            let result: zbus::Result<(bool, String)> = tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(async {
                    let connection = zbus::Connection::session().await?;
                    let proxy = GNOMEScreenshotProxy::new(&connection).await?;
                    proxy.screenshot(true, false, &temp_path).await
                });

            if let Ok((success, path)) = result {
                if success {
                    if let Ok(img) = screenshots::image::open(&path) {
                        let mut jpeg_data = Vec::new();
                        let mut encoder = screenshots::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_data, 60);
                        if encoder.encode_image(&img).is_ok() {
                            log_event("Captured silent screenshot via GNOME D-Bus");
                            let _ = std::fs::remove_file(&path);
                            return Some(vec![jpeg_data]);
                        }
                    }
                    let _ = std::fs::remove_file(&path);
                }
            }

            // 2. Standard XDG Portal Fallback (Works on KDE, Sway, and Wayland)
            let portal_result: zbus::Result<zbus::zvariant::OwnedObjectPath> = tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(async {
                    let connection = zbus::Connection::session().await?;
                    let proxy = PortalScreenshotProxy::new(&connection).await?;
                    let mut options = std::collections::HashMap::new();
                    options.insert("handle_token", zbus::zvariant::Value::from("ubig_ss_token"));
                    options.insert("interactive", zbus::zvariant::Value::from(false)); // Non-interactive if possible
                    proxy.screenshot("", options).await
                });

            if portal_result.is_ok() {
                log_event("Triggered XDG Desktop Portal screenshot request.");
                // NOTE: Portal returns a Request path. The image is saved to a location based on user choice/default.
                // For a fully silent tracker, Portal is the 'last resort' as it often prompts.
            }
        }
        None
    } else {
        Some(all_screens_data)
    }
}

pub fn capture_and_process(blur: bool, active_window: Option<&str>) -> Result<Vec<Vec<u8>>, String> {
    let factor = if blur { Some(10) } else { None };
    let screens = capture_screen(factor).ok_or_else(|| "Failed to capture screen".to_string())?;

    // Security check: filter out any suspiciously small screenshots or black-screen isolation
    let validated: Vec<Vec<u8>> = screens
        .into_iter()
        .filter(|data| {
            // Decode JPEG to check actual image dimensions
            if let Ok(img) = screenshots::image::load_from_memory(data) {
                let (w, h) = (img.width(), img.height());
                if !crate::security_checker::verify_screenshot_integrity(w, h, data, active_window) {
                    log_event(&format!(
                        "Screenshot DROPPED ({}x{}) — potential Wayland-isolation or black-screen bypass.",
                        w, h
                    ));
                    return false;
                }
            }
            true
        })
        .collect();

    if validated.is_empty() {
        Err("All screenshots were rejected by integrity check.".to_string())
    } else {
        Ok(validated)
    }
}
