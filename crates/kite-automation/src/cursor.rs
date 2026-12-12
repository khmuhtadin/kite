//! The agent's cursor: a Kite-orange arrow drawn over the page that glides to where the agent is about to click,
//! type, hover or select, with a ripple on a click. It lives in a closed shadow root made from an isolated world,
//! so the page can neither style nor reach it; it takes no pointer events, no focus and no room in the layout.
use crate::Page;
use anyhow::Context;
use serde_json::{json, Value};
use std::time::Duration;

/// Removes the cursor (any world): run it when the agent hands the tab to the user.
pub const REMOVE_JS: &str = "(document.querySelector('kite-cursor') || {remove(){}}).remove()";

const STEPS: usize = 8;

/// The move from `from` to `to`: points evenly spaced in time (ease-out cubic: quick off the mark, settling on the
/// target) and how long it takes in ms (about 250; shorter for a hop, longer across the page).
pub fn path(from: (f64, f64), to: (f64, f64)) -> (Vec<(f64, f64)>, u64) {
    let points = (0..=STEPS)
        .map(|i| {
            let t = i as f64 / STEPS as f64;
            let e = 1.0 - (1.0 - t).powi(3);
            (from.0 + (to.0 - from.0) * e, from.1 + (to.1 - from.1) * e)
        })
        .collect();
    let distance = (to.0 - from.0).hypot(to.1 - from.1);
    (points, (150.0 + distance * 0.25).min(350.0) as u64)
}

/// Makes the cursor if the document has none and returns where it is, `[x, y]`. No innerHTML and no <style>: a
/// page's CSP (Trusted Types, style-src) would refuse them.
const ENSURE_JS: &str = r#"(() => {
  let host = document.querySelector('kite-cursor');
  if (!host || !host.kite) {
    if (host) host.remove();
    host = document.createElement('kite-cursor');
    host.setAttribute('aria-hidden', 'true');
    host.style.cssText = 'all:initial!important;position:fixed!important;left:0!important;top:0!important;' +
      'width:0!important;height:0!important;z-index:2147483647!important;pointer-events:none!important';
    const root = host.attachShadow({mode: 'closed'});
    const arrow = document.createElement('div');
    const x = innerWidth / 2, y = innerHeight / 2;
    arrow.style.cssText = `position:absolute;left:0;top:0;pointer-events:none;will-change:transform;transform:translate(${x}px,${y}px)`;
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('width', '22');
    svg.setAttribute('height', '22');
    svg.setAttribute('viewBox', '0 0 22 22');
    svg.style.cssText = 'position:absolute;left:-1px;top:-1px;overflow:visible;filter:drop-shadow(0 1px 2px rgba(0,0,0,.4))';
    const shape = document.createElementNS(ns, 'path');
    shape.setAttribute('d', 'M1 1L1 17L5.5 13L8.5 19.5L11.2 18.3L8.2 12L14 12Z');
    shape.setAttribute('fill', '#ff5a1f');
    shape.setAttribute('stroke', '#fff');
    shape.setAttribute('stroke-width', '1.5');
    shape.setAttribute('stroke-linejoin', 'round');
    svg.appendChild(shape);
    const ring = document.createElement('div');
    ring.style.cssText = 'position:absolute;left:-16px;top:-16px;width:32px;height:32px;box-sizing:border-box;' +
      'border-radius:50%;border:2px solid #ff5a1f;background:rgba(255,90,31,.18);opacity:0';
    arrow.append(ring, svg);
    root.appendChild(arrow);
    host.kite = {arrow, ring, x, y};
    document.documentElement.appendChild(host);
  }
  return [host.kite.x, host.kite.y];
})()"#;

/// `(points, ms, click)`: glide along the points, then ripple for a click.
const MOVE_JS: &str = r#"(points, ms, click) => {
  const k = document.querySelector('kite-cursor').kite;
  const at = p => `translate(${p[0]}px,${p[1]}px)`;
  const to = points[points.length - 1];
  k.arrow.style.transform = at(to);
  k.arrow.animate(points.map(p => ({transform: at(p)})), {duration: ms});
  [k.x, k.y] = to;
  if (click) k.ring.animate([{opacity: 1, transform: 'scale(.3)'}, {opacity: 0, transform: 'scale(1.5)'}],
    {duration: 400, delay: ms, easing: 'cubic-bezier(.2,.8,.2,1)'});
}"#;

impl Page<'_> {
    /// Glide the cursor to a viewport point and wait until it is there.
    pub(crate) fn cursor_to(&self, to: (f64, f64), click: bool) -> anyhow::Result<()> {
        let world = self.cursor_world()?;
        let from = self.eval_in(&world, ENSURE_JS)?;
        let from = (from[0].as_f64().context("no cursor")?, from[1].as_f64().context("no cursor")?);
        let (points, ms) = path(from, to);
        self.eval_in(&world, &format!("({MOVE_JS})({}, {ms}, {click})", json!(points)))?;
        std::thread::sleep(Duration::from_millis(ms));
        Ok(())
    }

    /// The cursor to the middle of an element. Best effort: an action never fails over its cursor.
    pub(crate) fn cursor_at(&self, id: i64) {
        if let Ok(point) = self.center(id) {
            let _ = self.cursor_to(point, false);
        }
    }

    /// Where the cursor's tip is in the viewport, None when the page has no cursor.
    pub fn cursor_position(&self) -> anyhow::Result<Option<(f64, f64)>> {
        let js = "(h => { if (!h || !h.kite) return null; const b = h.kite.arrow.getBoundingClientRect(); return [b.x, b.y]; })(document.querySelector('kite-cursor'))";
        let p = self.eval_in(&self.cursor_world()?, js)?;
        Ok(p[0].as_f64().zip(p[1].as_f64()))
    }

    pub fn remove_cursor(&self) -> anyhow::Result<()> {
        self.js(REMOVE_JS)?;
        Ok(())
    }

    /// The execution context of Kite's isolated world in the main frame (the same world each time).
    pub(super) fn cursor_world(&self) -> anyhow::Result<Value> {
        let tree = self.cdp.send("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"].as_str().context("no main frame")?;
        let world = self.cdp.send("Page.createIsolatedWorld", json!({"frameId": frame, "worldName": "kite"}))?;
        Ok(world["executionContextId"].clone())
    }

    fn eval_in(&self, context: &Value, expression: &str) -> anyhow::Result<Value> {
        let r = self.cdp.send("Runtime.evaluate", json!({"expression": expression, "contextId": context, "returnByValue": true}))?;
        if let Some(ex) = r.get("exceptionDetails") {
            anyhow::bail!("{}", ex["exception"]["description"].as_str().or(ex["text"].as_str()).unwrap_or("exception"));
        }
        Ok(r["result"]["value"].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::path;

    #[test]
    fn path_runs_from_start_to_target_easing_out() {
        let (points, ms) = path((0.0, 0.0), (400.0, 300.0));
        assert_eq!(points.len(), 9);
        assert_eq!(points[0], (0.0, 0.0));
        assert_eq!(points[8], (400.0, 300.0));
        // A straight line: every point keeps the 4:3 slope.
        assert!(points.iter().all(|p| (p.0 * 0.75 - p.1).abs() < 1e-9));
        // Ease-out: steps shrink, and half the time covers 7/8 of the way.
        let step = |i: usize| points[i + 1].0 - points[i].0;
        assert!((0..7).all(|i| step(i) > step(i + 1)));
        assert_eq!(points[4].0, 350.0);
        // 500 px: 150 + 125 ms.
        assert_eq!(ms, 275);
    }

    #[test]
    fn duration_grows_with_distance_up_to_a_cap() {
        assert_eq!(path((10.0, 10.0), (10.0, 10.0)).1, 150);
        assert_eq!(path((0.0, 0.0), (0.0, 400.0)).1, 250);
        assert_eq!(path((0.0, 0.0), (3000.0, 0.0)).1, 350);
    }
}
