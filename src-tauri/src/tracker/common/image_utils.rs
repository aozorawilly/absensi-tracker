use screenshots::image::DynamicImage;

// Helper to convert images to standard WEBP for supabase
pub fn to_webp_buffer(img: &DynamicImage) -> Option<Vec<u8>> {
    let width = img.width();
    let height = img.height();
    
    // Convert to RGBA8 format and take ownership of the raw pixel bytes
    let raw_pixels = img.to_rgba8().into_raw();
    
    // Pass the raw byte slice to webp crate to bypass 'image' crate version conflicts
    let encoder = webp::Encoder::from_rgba(&raw_pixels, width, height);
    let webp = encoder.encode(40.0); // Heavy compression for small file size
    Some(webp.to_vec())
}
