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

            // Try CLI fallback if D-Bus screenshot wasn't successful or available
            if let Some(cli_ss) = capture_wayland_cli() {
                log_event("Captured silent screenshot via Wayland CLI fallback");
                return Some(vec![cli_ss]);
            }
        }
        None
    } else {
        Some(all_screens_data)
    }
}

#[cfg(target_os = "linux")]
fn capture_wayland_cli() -> Option<Vec<u8>> {
    let temp_path = std::env::temp_dir().join(format!("ubig_ss_{}.png", chrono::Utc::now().timestamp()));
    let temp_str = temp_path.to_string_lossy().to_string();

    let mut captured = false;

    // 1. Try gnome-screenshot
    if std::process::Command::new("gnome-screenshot")
        .args(&["-f", &temp_str])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        captured = true;
    }

    // 2. Try spectacle (KDE) if not captured
    if !captured {
        if std::process::Command::new("spectacle")
            .args(&["-b", "-n", "-o", &temp_str])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            captured = true;
        }
    }

    // 3. Try grim (wlroots/sway/hyprland) if not captured
    if !captured {
        if std::process::Command::new("grim")
            .arg(&temp_str)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            captured = true;
        }
    }

    if captured {
        if let Ok(img) = screenshots::image::open(&temp_str) {
            let mut jpeg_data = Vec::new();
            let mut encoder = screenshots::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_data, 60);
            if encoder.encode_image(&img).is_ok() {
                let _ = std::fs::remove_file(&temp_str);
                return Some(jpeg_data);
            }
        }
        let _ = std::fs::remove_file(&temp_str);
    }

    None
}

pub fn capture_and_process(blur: bool) -> Result<Vec<Vec<u8>>, String> {
    let factor = if blur { Some(10) } else { None };
    capture_screen(factor).ok_or_else(|| "Failed to capture screen".to_string())
}
