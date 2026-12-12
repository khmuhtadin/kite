//! kite-mcp's `Browser` on Kite's tabs. The tab model lives on the main
//! thread; these methods run on MCP server threads, so they read the
//! published snapshot and hand requests over.
use crate::{boosts, cdp::TabCdp, dialogs, main_thread, private, profiles, tabs};
use kite_automation::Cdp;
use kite_mcp::{Browser, TabId, TabInfo};
use std::sync::Arc;

pub struct KiteBrowser;

impl Browser for KiteBrowser {
    fn tabs(&self) -> Vec<TabInfo> {
        tabs::SNAPSHOT.lock().unwrap().clone()
    }

    fn open(&self, url: &str, profile: &str) -> anyhow::Result<TabId> {
        let id = tabs::next_id();
        let url = tabs::fix_url(url);
        profiles::set_tab(id, profile);
        // Runs before any CDP message for this tab (main_thread keeps order).
        main_thread::run(move || {
            crate::activity::keep(|| {
                tabs::with(|t| t.open(id, &url));
            });
        });
        Ok(id)
    }

    fn chat_profile(&self, chat: Option<&str>) -> String {
        match chat.and_then(|c| c.parse().ok()) {
            Some(chat) => profiles::of_chat(chat),
            None => profiles::DEFAULT.into(),
        }
    }

    fn cdp(&self, tab: TabId) -> anyhow::Result<Arc<dyn Cdp>> {
        // Private tabs are not the agent's.
        anyhow::ensure!(!private::is_private(tab) && !kite_mcp::is_verifying(tab), "no tab {tab}");
        crate::vault::agent_used(tab);
        Ok(Arc::new(TabCdp { tab }))
    }

    fn close(&self, tab: TabId) -> anyhow::Result<()> {
        anyhow::ensure!(!private::is_private(tab) && !kite_mcp::is_verifying(tab), "no tab {tab}");
        main_thread::run(move || {
            crate::activity::keep(|| {
                if !kite_mcp::is_verifying(tab) { tabs::with(|t| t.close(tab)); }
            });
        });
        Ok(())
    }

    /// A browser step of a chat: the page as it is now goes to the step in the chat's timeline.
    fn acted(&self, chat: Option<&str>, tab: TabId, tool: &str) {
        let Some(chat) = chat.and_then(|c| c.parse().ok()) else { return };
        // No picture of a page Kite filled a saved login into (like `screenshot_allowed`).
        if kite_mcp::is_verifying(tab) || crate::vault::filled_page(tab) {
            return;
        }
        let Ok(jpeg) = kite_automation::Page::new(&TabCdp { tab }).thumbnail(480.0) else { return };
        if kite_mcp::is_verifying(tab) { return; }
        if crate::timeline::with(|t| t.add_shot(chat, tool, &jpeg)) {
            crate::activity::changed();
        }
    }

    fn dialog(&self, tab: TabId) -> Option<String> {
        if private::is_private(tab) || kite_mcp::is_verifying(tab) {
            return None;
        }
        dialogs::open_dialog(tab)
    }

    fn answer_dialog(&self, tab: TabId, accept: bool, text: Option<String>) -> anyhow::Result<()> {
        anyhow::ensure!(!private::is_private(tab) && !kite_mcp::is_verifying(tab) && dialogs::open_dialog(tab).is_some(), "no dialog is open in tab {tab}");
        main_thread::run(move || { if !kite_mcp::is_verifying(tab) { dialogs::respond(tab, accept, text, None); } });
        Ok(())
    }

    fn autofill(&self, tab: TabId, within: Option<&str>, approved_url: &str) -> anyhow::Result<String> {
        crate::vault::agent_fill(tab, within, approved_url)
    }

    fn new_password(&self, tab: TabId, refs: &[&str], username: &str, approved_url: &str) -> anyhow::Result<String> {
        crate::vault::agent_new_password(tab, refs, username, approved_url)
    }

    fn cards(&self) -> anyhow::Result<String> {
        crate::vault::cards_text()
    }

    fn autofill_card(&self, tab: TabId, card: i64, fields: &serde_json::Value, approved_url: &str) -> anyhow::Result<String> {
        crate::vault::agent_fill_card(tab, card, fields, approved_url)
    }

    fn sms_codes(&self, minutes: i64) -> anyhow::Result<String> {
        crate::vault::sms_codes(minutes)
    }

    fn screenshot_allowed(&self, tab: TabId) -> anyhow::Result<()> {
        anyhow::ensure!(!kite_mcp::is_verifying(tab), "tab unavailable");
        anyhow::ensure!(!crate::vault::filled_page(tab), "no screenshots of a page Kite filled a saved login into; use snapshot");
        Ok(())
    }

    fn scrub(&self, tab: TabId, text: String) -> String {
        crate::vault::scrub(tab, text)
    }

    fn save_boost(&self, host: &str, css: &str, js: &str) -> anyhow::Result<()> {
        boosts::save(&boosts::dir(), host, css, js)?;
        main_thread::run(boosts::publish);
        Ok(())
    }
}
