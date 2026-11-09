use crate::tracker::{TrackerEvent, TrackerPlugin};
use crate::tracker::permissions::SystemCapabilities;
use crate::tracker::screenshot::ScreenshotCapturerSpecific;
use crate::tracker::common::image_utils::to_webp_buffer;
use tokio::sync::mpsc::UnboundedSender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use screenshots::Screen;
use screenshots::image::DynamicImage;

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

impl ScreenshotCapturerSpecific for CrateScreenshotCapturer {
    fn capture(&self, blur_factor: Option<u32>) -> Result<Vec<Vec<u8>>, String> {
        let screens = Screen::all().map_err(|e| e.to_string())?;
        
        if screens.is_empty() {
            return Err("No screens available inside screenshots crate".to_string());
        }

        let mut results = Vec::new();
        
        for screen in &screens {
            if let Ok(buffer) = screen.capture() {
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
                        dynamic_image = small.resize(width, height, screenshots::image::imageops::FilterType::Triangle);
                    }
                }
                
                if let Some(webp) = to_webp_buffer(&dynamic_image) {
                    results.push(webp);
                }
            }
        }
        
        if results.is_empty() {
            Err("Failed to capture any screen".to_string())
        } else {
            Ok(results)
        }
    }
}
