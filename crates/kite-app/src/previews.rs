//! Tab hover previews. `capture_preview(tab, browser)` (main thread) asks the
//! page for a screenshot while it is still shown (call it just before hiding
//! the tab, as tabs.rs does for its sleep screenshot) and registers it, a
//! quarter of its size, as the image `host:preview<tab>`, which it returns.
//! `forget(tab)` drops it when the tab closes.
use crate::tabs::TabId;
use cef::*;
use serde_json::json;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// Our DevTools message id: clear of cdp.rs (counts up from 1) and tabs.rs (1 << 30, + 1).
const PREVIEW_ID: i32 = (1 << 30) + 16;

thread_local! {
    static OBSERVERS: RefCell<HashMap<TabId, Registration>> = RefCell::new(HashMap::new());
}

pub fn capture_preview(tab: TabId, browser: &Browser) -> String {
    let host = browser.host().unwrap();
    OBSERVERS.with(|o| {
        o.borrow_mut().entry(tab).or_insert_with(|| {
            host.add_dev_tools_message_observer(Some(&mut Preview::new(tab))).expect("devtools observer")
        });
    });
    let message = json!({"id": PREVIEW_ID, "method": "Page.captureScreenshot", "params": {"format": "jpeg", "quality": 60}});
    host.send_dev_tools_message(Some(message.to_string().as_bytes()));
    format!("host:preview{tab}")
}

pub fn forget(tab: TabId) {
    OBSERVERS.with(|o| o.borrow_mut().remove(&tab));
    if let Some(host) = crate::pages::host() {
        host.image(&format!("preview{tab}"), None);
    }
}

/// A JPEG at a quarter of its width and height (box filter).
fn decode_small(jpeg: &[u8]) -> Option<zgx::image::ImageData> {
    let image = image_create()?;
    image.add_jpeg(1.0, Some(jpeg));
    let (mut w, mut h) = (0, 0);
    let bitmap = image.as_bitmap(1.0, ColorType::RGBA_8888, AlphaType::OPAQUE, Some(&mut w), Some(&mut h))?;
    let mut full = vec![0u8; bitmap.size()];
    bitmap.data(Some(&mut full), 0);
    Some(shrink(&full, w as usize, h as usize, 4))
        .and_then(|(px, sw, sh)| zgx::image::ImageData::new(sw as u32, sh as u32, px).ok())
}

/// RGBA pixels shrunk `by` times in each direction.
fn shrink(full: &[u8], w: usize, h: usize, by: usize) -> (Vec<u8>, usize, usize) {
    let (sw, sh) = (w / by, h / by);
    let mut out = vec![0u8; sw * sh * 4];
    for y in 0..sh {
        for x in 0..sw {
            for c in 0..4 {
                let mut sum = 0u32;
                for dy in 0..by {
                    for dx in 0..by {
                        sum += full[((y * by + dy) * w + x * by + dx) * 4 + c] as u32;
                    }
                }
                out[(y * sw + x) * 4 + c] = (sum / (by * by) as u32) as u8;
            }
        }
    }
    (out, sw, sh)
}

wrap_dev_tools_message_observer! {
    struct Preview {
        tab: TabId,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, message_id: i32, success: i32, result: Option<&[u8]>) {
            if message_id != PREVIEW_ID || success != 1 {
                return;
            }
            let result: serde_json::Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or_default();
            let Some(data) = result["data"].as_str() else { return };
            let Some(bytes) = base64_decode(Some(&CefString::from(data))) else { return };
            let mut jpeg = vec![0u8; bytes.size()];
            bytes.data(Some(&mut jpeg), 0);
            let Some(image) = decode_small(&jpeg) else { return };
            let tab = self.tab;
            // On the run loop: zgx may be borrowed under this callback.
            crate::engine::run_after(std::time::Duration::ZERO, move || {
                if let Some(host) = crate::pages::host() {
                    host.image(&format!("preview{tab}"), Some(Arc::new(image)));
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shrink_averages() {
        let px: Vec<u8> = (0..4 * 4).flat_map(|i| [i as u8 * 10, 0, 0, 255]).collect();
        let (out, w, h) = super::shrink(&px, 4, 4, 2);
        assert_eq!((w, h), (2, 2));
        assert_eq!(&out[0..4], &[25, 0, 0, 255]); // (0+10+40+50)/4
    }
}
