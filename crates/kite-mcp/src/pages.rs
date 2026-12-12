//! Page tools: `dialog` (the page's alert/confirm/prompt, which blocks the
//! page until answered) and `boost_save` (CSS/JS for a site; kite-perm asks
//! every time, as for config).
use crate::tools::{s, text, tool};
use crate::Server;
use anyhow::bail;
use serde_json::{json, Value};

pub fn list() -> Vec<Value> {
    vec![
        tool("dialog", "The page's open alert, confirm, prompt or leave-page dialog. While one is open the page is frozen and other tools fail. Without `accept` it reports the dialog; with `accept` it answers it (true = OK, false = Cancel), `text` filling a prompt.",
            json!({
                "accept": {"type": "boolean", "description": "Answer the dialog: true = OK / Leave, false = Cancel."},
                "text": {"type": "string", "description": "What to type into a prompt dialog."}
            }), &[], false),
        tool("boost_save", "Save a boost for a site: CSS and/or JavaScript Kite injects into every page of that host from now on (empty strings remove that part). The user approves every boost.",
            json!({
                "host": {"type": "string", "description": "The site's host, e.g. news.ycombinator.com"},
                "css": {"type": "string", "description": "CSS added to every page of the host."},
                "js": {"type": "string", "description": "JavaScript run after every page of the host loads."}
            }), &["host"], false),
    ]
}

impl Server {
    /// Runs `dialog` and `boost_save`; None for any other tool.
    pub(crate) fn page_tool(&self, name: &str, args: &Value, chat: Option<&str>) -> anyhow::Result<Option<Value>> {
        match name {
            "dialog" => {
                let target = self.tab(args, chat)?;
                let tab = target.id;
                let _lease = self.lease(tab)?;
                let mut checked = args.clone();
                checked["url"] = json!(target.url);
                self.check(name, checked, chat)?;
                self.recheck(&target, chat)?;
                self.set_current(chat, tab);
                let Some(dialog) = self.browser.dialog(tab).map(|d| self.browser.scrub(tab, d)) else {
                    return Ok(Some(text("No dialog is open.")));
                };
                let Some(accept) = args["accept"].as_bool() else {
                    return Ok(Some(text(format!("Open dialog: {dialog}"))));
                };
                self.browser.answer_dialog(tab, accept, args["text"].as_str().map(str::to_string))?;
                Ok(Some(text(format!("Answered {} the dialog: {dialog}", if accept { "OK to" } else { "Cancel to" }))))
            }
            "boost_save" => {
                let host = s(args, "host")?;
                if host.is_empty() {
                    bail!("empty host");
                }
                self.check(name, args.clone(), chat)?;
                let css = args["css"].as_str().unwrap_or("");
                let js = args["js"].as_str().unwrap_or("");
                self.browser.save_boost(host, css, js)?;
                Ok(Some(text(format!("Saved the boost for {host}; it applies from the next page load."))))
            }
            _ => Ok(None),
        }
    }
}
