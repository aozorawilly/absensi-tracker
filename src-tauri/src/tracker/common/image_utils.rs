use screenshots::image::{DynamicImage, imageops::FilterType};

const MAX_SCREENSHOT_WIDTH: u32 = 1280;

// Helper to resize (if wider than 1280px) and convert images to standard WEBP for supabase
pub fn to_webp_buffer(img: &DynamicImage) -> Option<Vec<u8>> {
    let resized;
    let target = if img.width() > MAX_SCREENSHOT_WIDTH {
        resized = img.resize(MAX_SCREENSHOT_WIDTH, u32::MAX, FilterType::Triangle);
        &resized
    } else {
        img
    };

    let width = target.width();
    let height = target.height();
    
    // Convert to RGBA8 format and take ownership of the raw pixel bytes
    let raw_pixels = target.to_rgba8().into_raw();
    
    // Pass the raw byte slice to webp crate to bypass 'image' crate version conflicts
    let encoder = webp::Encoder::from_rgba(&raw_pixels, width, height);
    let webp = encoder.encode(40.0); // Heavy compression for small file size
    Some(webp.to_vec())
}
