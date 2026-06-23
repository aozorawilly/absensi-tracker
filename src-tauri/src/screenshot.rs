use crate::logging::log_event;
use screenshots::image::DynamicImage;
use screenshots::Screen;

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
        None
    } else {
        Some(all_screens_data)
    }
}

pub fn capture_and_process(blur: bool) -> Result<Vec<Vec<u8>>, String> {
    let factor = if blur { Some(10) } else { None };
    capture_screen(factor).ok_or_else(|| "Failed to capture screen".to_string())
}
