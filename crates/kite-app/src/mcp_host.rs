//! The local MCP server (kite-mcp over Streamable HTTP) on 127.0.0.1 with a
//! random port and token. `mcp.json` (0600) tells `kite mcp` where it is.
use crate::{approvals::KiteApprover, browser_api::KiteBrowser, control::KiteControl, memory::KiteMemory};
use std::{io::Read, io::Write, os::unix::fs::OpenOptionsExt, sync::Arc, sync::OnceLock};

static SERVER: OnceLock<(u16, String)> = OnceLock::new();

/// Start the server (once). Returns the port.
pub fn start() -> u16 {
    // Started before (AI turned off and on again): only tell other agents again.
    if let Some((port, token)) = SERVER.get() {
        write_config(*port, token);
        return *port;
    }
    // Bound once and handed to the server: no window for another process to take the port.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut bytes = [0u8; 24];
    std::fs::File::open("/dev/urandom").unwrap().read_exact(&mut bytes).unwrap();
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let server_token = token.clone();
    kite_mcp::set_panel(Arc::new(crate::rich::KitePanel));
    kite_mcp::tasks::set_tasks(Arc::new(crate::tasks::KiteTasks));
    std::thread::spawn(move || {
        if let Err(e) = kite_mcp::serve_http(listener, server_token, Arc::new(KiteBrowser), Arc::new(KiteApprover), Arc::new(KiteMemory), Arc::new(KiteControl)) {
            eprintln!("kite: mcp server: {e:#}");
        }
    });
    write_config(port, &token);
    SERVER.set((port, token)).unwrap();
    eprintln!("kite: mcp server on 127.0.0.1:{port}");
    port
}

fn write_config(port: u16, token: &str) {
    let config = serde_json::to_string(&kite_mcp::McpConfig { port, token: token.to_string() }).unwrap();
    let path = kite_mcp::config_path();
    let _ = std::fs::remove_file(&path);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).unwrap();
    file.write_all(config.as_bytes()).unwrap();
}

/// (url, token) for agents Kite starts.
pub fn endpoint(chat: i64) -> (String, String) {
    let (port, _) = SERVER.get().unwrap();
    // An unavailable RNG must fail authentication, never use the external token.
    let token = kite_mcp::chat_token(chat).unwrap_or_default();
    (format!("http://127.0.0.1:{port}/mcp"), token)
}

/// On quit: other agents can no longer reach this Kite.
pub fn stop() {
    let _ = std::fs::remove_file(kite_mcp::config_path());
}
