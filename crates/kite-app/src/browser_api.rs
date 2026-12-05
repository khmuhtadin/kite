//! kite-mcp's `Browser` on Kite's tabs. The tab model lives on the main
//! thread; these methods run on MCP server threads, so they read the
//! published snapshot and hand requests over.
use crate::{cdp::TabCdp, main_thread, tabs};
use kite_automation::Cdp;
use kite_mcp::{Browser, TabId, TabInfo};
use std::sync::Arc;

pub struct KiteBrowser;

impl Browser for KiteBrowser {
    fn tabs(&self) -> Vec<TabInfo> {
        tabs::SNAPSHOT.lock().unwrap().clone()
    }

    fn open(&self, url: &str) -> anyhow::Result<TabId> {
        let id = tabs::next_id();
        let url = tabs::fix_url(url);
        // Runs before any CDP message for this tab (main_thread keeps order).
        main_thread::run(move || {
            tabs::with(|t| t.open(id, &url));
        });
        Ok(id)
    }

    fn cdp(&self, tab: TabId) -> anyhow::Result<Arc<dyn Cdp>> {
        Ok(Arc::new(TabCdp { tab }))
    }

    fn close(&self, tab: TabId) -> anyhow::Result<()> {
        main_thread::run(move || {
            tabs::with(|t| t.close(tab));
        });
        Ok(())
    }
}
