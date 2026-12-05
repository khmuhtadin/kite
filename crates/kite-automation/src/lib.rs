//! kite-automation: browser automation over CDP. See INTERFACES.md.
use serde_json::Value;

pub trait Cdp: Send + Sync {
    fn send(&self, method: &str, params: Value) -> anyhow::Result<Value>;
}
