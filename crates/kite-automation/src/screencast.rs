//! A tab's live picture: `Page.startScreencast` sends `Page.screencastFrame` events, and the next frame comes
//! only after the last one was acknowledged, so delaying the ack sets the frame rate.
//!
//!   cdp.subscribe(FRAME, ...);  cdp.send("Page.startScreencast", params());
//!   per event: frame(params) -> (jpeg, session); after Throttle::delay: Page.screencastFrameAck {sessionId}
use base64::Engine;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const FRAME: &str = "Page.screencastFrame";

/// At most 5 frames a second.
const GAP: Duration = Duration::from_millis(200);

/// `Page.startScreencast` params: JPEG, at most 640 px on a side.
pub fn params() -> Value {
    json!({"format": "jpeg", "quality": 60, "maxWidth": 640, "maxHeight": 640})
}

/// A `Page.screencastFrame` event's JPEG and the session id to acknowledge.
pub fn frame(params: &Value) -> Option<(Vec<u8>, i64)> {
    let jpeg = base64::engine::general_purpose::STANDARD.decode(params["data"].as_str()?).ok()?;
    Some((jpeg, params["sessionId"].as_i64()?))
}

/// Spaces a tab's acks `GAP` apart.
#[derive(Default)]
pub struct Throttle {
    /// When the last ack goes (or went) out.
    last: Option<Instant>,
}

impl Throttle {
    /// A frame arrived at `now`: how long to wait before acknowledging it.
    pub fn delay(&mut self, now: Instant) -> Duration {
        let at = match self.last {
            Some(last) => (last + GAP).max(now),
            None => now,
        };
        self.last = Some(at);
        at - now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acks_are_spaced_a_fifth_of_a_second() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut t = Throttle::default();
        assert_eq!(t.delay(start), ms(0));
        // The next frame came 30 ms later: its ack waits for the gap.
        assert_eq!(t.delay(start + ms(30)), ms(170));
        // That ack goes out at 200 ms; a frame at 250 waits until 400.
        assert_eq!(t.delay(start + ms(250)), ms(150));
        // A quiet page: a late frame is acknowledged at once.
        assert_eq!(t.delay(start + ms(2000)), ms(0));
    }

    #[test]
    fn frame_decodes_data_and_session() {
        assert_eq!(frame(&json!({"data": "a2l0ZQ==", "sessionId": 7})), Some((b"kite".to_vec(), 7)));
        assert_eq!(frame(&json!({"data": "a2l0ZQ=="})), None);
    }
}
