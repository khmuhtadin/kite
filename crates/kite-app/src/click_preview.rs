//! The approval card's picture of where the agent will click: kite-mcp outlines the element and
//! sends a cropped JPEG (base64 in the action's `preview` arg); it shows as `host:preview_<id>`.
use base64::Engine;
use cef::*;
use std::sync::Arc;

/// A JPEG's pixels (main thread: CEF decodes it).
pub fn decode(jpeg: &[u8]) -> Option<zgx::image::ImageData> {
    let image = image_create()?;
    image.add_jpeg(1.0, Some(jpeg));
    let (mut w, mut h) = (0, 0);
    let bitmap = image.as_bitmap(1.0, ColorType::RGBA_8888, AlphaType::OPAQUE, Some(&mut w), Some(&mut h))?;
    let mut pixels = vec![0u8; bitmap.size()];
    bitmap.data(Some(&mut pixels), 0);
    zgx::image::ImageData::new(w as u32, h as u32, pixels).ok()
}

/// Decode and register the image for approval `id` (main thread). Returns its `host:` name.
pub fn show(id: &str, jpeg_base64: &str) -> Option<String> {
    let jpeg = base64::engine::general_purpose::STANDARD.decode(jpeg_base64).ok()?;
    let data = decode(&jpeg)?;
    let name = format!("preview_{id}");
    crate::agent_runner::set_image(&name, Some(Arc::new(data)));
    Some(format!("host:{name}"))
}

/// Drop the image once the card is answered (main thread).
pub fn clear(id: &str) {
    crate::agent_runner::set_image(&format!("preview_{id}"), None);
}
