//! "Show where it will click": outline the target element in the page and take a cropped
//! screenshot around it, for the approval card.
use crate::{parse_ref, Page};
use anyhow::Context;
use base64::Engine;
use serde_json::{json, Value};

const OVERLAY_ID: &str = "__kite_target";

impl Page<'_> {
    /// Scroll the element into view and draw an outline over it (does not take clicks).
    pub fn highlight(&self, r: &str) -> anyhow::Result<()> {
        let id = parse_ref(r)?;
        self.cdp.send("DOM.scrollIntoViewIfNeeded", json!({"backendNodeId": id}))?;
        self.call_on(
            id,
            &format!(
                r#"function(){{
                    let o = document.getElementById('{OVERLAY_ID}');
                    if (!o) {{ o = document.createElement('div'); o.id = '{OVERLAY_ID}'; document.documentElement.appendChild(o); }}
                    const b = this.getBoundingClientRect();
                    o.style.cssText = 'position:fixed;z-index:2147483647;pointer-events:none;border:3px solid #ff5a1f;' +
                      'border-radius:6px;box-shadow:0 0 0 4px rgba(255,90,31,.25);' +
                      `left:${{b.left - 4}}px;top:${{b.top - 4}}px;width:${{b.width + 8}}px;height:${{b.height + 8}}px`;
                }}"#
            ),
            json!(null),
        )?;
        Ok(())
    }

    /// Remove the outline.
    pub fn unhighlight(&self) -> anyhow::Result<()> {
        self.js(&format!("(document.getElementById('{OVERLAY_ID}') || {{remove(){{}}}}).remove()"))?;
        Ok(())
    }

    /// JPEG of the viewport area around the element (`pad` CSS pixels on each side), at most 800x500.
    pub fn capture_around(&self, r: &str, pad: f64) -> anyhow::Result<Vec<u8>> {
        let id = parse_ref(r)?;
        let b = self.cdp.send("DOM.getBoxModel", json!({"backendNodeId": id}))?;
        let q: Vec<f64> = b["model"]["border"].as_array().context("no box")?.iter().filter_map(Value::as_f64).collect();
        let m = self.cdp.send("Page.getLayoutMetrics", json!({}))?;
        let vp = &m["cssLayoutViewport"];
        let (vw, vh) = (vp["clientWidth"].as_f64().unwrap_or(800.0), vp["clientHeight"].as_f64().unwrap_or(600.0));
        let clip = crop(&q, pad, vw, vh).context("element has no box")?;
        // The box is viewport-relative; a clip is page-relative.
        let (px, py) = (m["cssVisualViewport"]["pageX"].as_f64().unwrap_or(0.0), m["cssVisualViewport"]["pageY"].as_f64().unwrap_or(0.0));
        let r = self.cdp.send(
            "Page.captureScreenshot",
            json!({"format": "jpeg", "quality": 80, "clip": {"x": clip.0 + px, "y": clip.1 + py, "width": clip.2, "height": clip.3, "scale": 1}}),
        )?;
        Ok(base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().context("no screenshot data")?)?)
    }
}

/// The clip rectangle (x, y, w, h) around a border quad, padded, inside the viewport, at most 800x500.
fn crop(quad: &[f64], pad: f64, vw: f64, vh: f64) -> Option<(f64, f64, f64, f64)> {
    if quad.len() != 8 {
        return None;
    }
    let xs = [quad[0], quad[2], quad[4], quad[6]];
    let ys = [quad[1], quad[3], quad[5], quad[7]];
    let (x0, x1) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max));
    let (y0, y1) = (ys.iter().cloned().fold(f64::MAX, f64::min), ys.iter().cloned().fold(f64::MIN, f64::max));
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let w = (x1 - x0 + 2.0 * pad).min(800.0).min(vw);
    let h = (y1 - y0 + 2.0 * pad).min(500.0).min(vh);
    let x = (cx - w / 2.0).clamp(0.0, (vw - w).max(0.0));
    let y = (cy - h / 2.0).clamp(0.0, (vh - h).max(0.0));
    Some((x.round(), y.round(), w.round(), h.round()))
}

#[cfg(test)]
mod tests {
    use super::crop;

    #[test]
    fn crop_stays_in_the_viewport() {
        // A 100x40 button at (10, 10): padded by 80, pushed back inside.
        assert_eq!(crop(&[10., 10., 110., 10., 110., 50., 10., 50.], 80., 1000., 800.), Some((0., 0., 260., 200.)));
        // Huge element: capped at 800x500, centered on it.
        assert_eq!(crop(&[0., 0., 2000., 0., 2000., 2000., 0., 2000.], 80., 1200., 900.), Some((400., 400., 800., 500.)));
        assert_eq!(crop(&[1., 2.], 80., 100., 100.), None);
    }
}
