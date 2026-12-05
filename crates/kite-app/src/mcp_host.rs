//! The local MCP server (kite-mcp over Streamable HTTP) on 127.0.0.1 with a
//! random port and token. `mcp.json` (0600) tells `kite mcp` where it is.
use crate::{approvals::KiteApprover, browser_api::KiteBrowser, control::KiteControl, store_glue::KiteMemory};
use std::{io::Read, io::Write, os::unix::fs::OpenOptionsExt, sync::Arc, sync::OnceLock};

static SERVER: OnceLock<(u16, String)> = OnceLock::new();

/// Start the server (once). Returns the port.
pub fn start() -> u16 {
    // Bound once and handed to the server: no window for another process to take the port.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut bytes = [0u8; 24];
    std::fs::File::open("/dev/urandom").unwrap().read_exact(&mut bytes).unwrap();
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let server_token = token.clone();
    std::thread::spawn(move || {
        if let Err(e) = kite_mcp::serve_http(listener, server_token, Arc::new(KiteBrowser), Arc::new(KiteApprover), Arc::new(KiteMemory), Arc::new(KiteControl)) {
            eprintln!("kite: mcp server: {e:#}");
        }
    });
    let config = serde_json::to_string(&kite_mcp::McpConfig { port, token: token.clone() }).unwrap();
    let path = kite_mcp::config_path();
    let _ = std::fs::remove_file(&path);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).unwrap();
    file.write_all(config.as_bytes()).unwrap();
    SERVER.set((port, token)).unwrap();
    eprintln!("kite: mcp server on 127.0.0.1:{port}");
    port
}

/// (url, token) for agents Kite starts.
pub fn endpoint() -> (String, String) {
    let (port, token) = SERVER.get().unwrap();
    (format!("http://127.0.0.1:{port}/mcp"), token.clone())
}

/// On quit: other agents can no longer reach this Kite.
pub fn stop() {
    let _ = std::fs::remove_file(kite_mcp::config_path());
}
