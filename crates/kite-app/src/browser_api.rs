#![allow(dead_code)]
//! Integration point for kite-mcp: `KiteBrowser` implements the shape of
//! kite-mcp's `Browser` trait (INTERFACES.md) on Kite's tabs. Once kite-mcp
//! lands, replace the local trait below with `kite_mcp::Browser`.
//!
//! The tab model lives on the main thread; these methods are called from
//! MCP server threads, so they read a snapshot and send requests over to it.
use crate::tabs::{self, Ev, TabId};
use kite_automation::Cdp;
use std::{ffi::c_void, sync::Arc};

#[derive(Clone, Debug)]
pub struct TabInfo {
    pub id: TabId,
    pub url: String,
    pub title: String,
    pub active: bool,
}

/// Mirror of `kite_mcp::Browser` until kite-app depends on kite-mcp.
pub trait Browser: Send + Sync {
    fn tabs(&self) -> Vec<TabInfo>;
    fn open(&self, url: &str) -> anyhow::Result<TabId>;
    fn cdp(&self, tab: TabId) -> anyhow::Result<Arc<dyn Cdp>>;
    fn close(&self, tab: TabId) -> anyhow::Result<()>;
}

pub struct KiteBrowser;

impl Browser for KiteBrowser {
    fn tabs(&self) -> Vec<TabInfo> {
        tabs::SNAPSHOT.lock().unwrap().clone()
    }

    fn open(&self, url: &str) -> anyhow::Result<TabId> {
        let id = tabs::next_id();
        on_main(Ev::Open(id, tabs::fix_url(url)));
        Ok(id)
    }

    fn cdp(&self, _tab: TabId) -> anyhow::Result<Arc<dyn Cdp>> {
        // Next: BrowserHost::send_dev_tools_message + a DevToolsMessageObserver
        // matching replies by id (PLAN.md §3.1, no remote debugging port).
        anyhow::bail!("CDP over CEF is not wired yet")
    }

    fn close(&self, tab: TabId) -> anyhow::Result<()> {
        on_main(Ev::Close(tab));
        Ok(())
    }
}

// Hand an event to the main thread's tab model.
#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}
unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

extern "C" fn deliver(context: *mut c_void) {
    let ev = unsafe { Box::from_raw(context as *mut Ev) };
    tabs::send(*ev);
}

fn on_main(ev: Ev) {
    let context = Box::into_raw(Box::new(ev)) as *mut c_void;
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, context, deliver) };
}
