//! "No signing in again": cookies from a Chromium-family browser into Kite's CEF cookie store.
//! The browser encrypts them with a password in the login Keychain ("<Name> Safe Storage"); reading
//! it makes macOS ask the user once. Values are never logged.
use crate::{agent_runner, library, main_thread};
use cef::*;
use kite_store::cookies::{read_chrome_cookies, ChromeCookie};
use serde_json::json;

/// The Keychain item (service, account) holding a browser's cookie and password key. Most are found by service
/// alone; Ask keeps two items under its service, the key under the account "Chromium".
pub(crate) fn keychain_item(id: &str, name: &str) -> (String, Option<&'static str>) {
    match id {
        "chrome" => ("Chrome Safe Storage".into(), None),
        "edge" => ("Microsoft Edge Safe Storage".into(), None),
        "ask" => ("Ask Safe Storage Keys".into(), Some("Chromium")),
        _ => (format!("{name} Safe Storage"), None),
    }
}

/// `security find-generic-password -w -s <service> [-a <account>]`. macOS asks the user once (the item is the
/// other browser's). The value never leaves this process.
pub(crate) fn keychain_password(id: &str, name: &str) -> anyhow::Result<String> {
    let (service, account) = keychain_item(id, name);
    let mut cmd = std::process::Command::new("/usr/bin/security");
    cmd.args(["find-generic-password", "-w", "-s", &service]);
    if let Some(account) = account {
        cmd.args(["-a", account]);
    }
    let out = cmd.output()?;
    if !out.status.success() {
        anyhow::bail!("macOS didn't give Kite the Keychain password ({service}). Import again and choose Allow.");
    }
    Ok(String::from_utf8(out.stdout)?.trim_end_matches('\n').to_string())
}

/// Every profile's cookies, decrypted with the browser's key (a worker thread).
pub(crate) fn read_all(id: &str, password: &str) -> anyhow::Result<Vec<ChromeCookie>> {
    let mut all = Vec::new();
    for dir in library::profiles(id) {
        let file = [dir.join("Network/Cookies"), dir.join("Cookies")].into_iter().find(|p| p.exists());
        if let Some(file) = file {
            all.extend(read_chrome_cookies(&file, password)?);
        }
    }
    Ok(all)
}

/// Read every profile's cookies on a worker thread, then set them in Kite profile `into` on the main thread.
pub fn import(from: String, into: String) {
    let Some(&(id, name, _)) = library::BROWSERS.iter().find(|b| b.0 == from) else { return };
    std::thread::spawn(move || {
        let result = keychain_password(id, name).and_then(|password| read_all(id, &password));
        main_thread::run(move || match result {
            Ok(cookies) => {
                let n = set_all(&cookies, &into);
                agent_runner::notice(json!({"text": format!("Imported {n} cookies from {name}: sites stay signed in"), "kind": "success"}));
            }
            Err(e) => agent_runner::notice(json!({"text": format!("Could not import cookies from {name}: {e:#}"), "kind": "error"})),
        });
    });
}

/// Microseconds since 1601 (Chromium and CEF basetime).
fn now_1601() -> i64 {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros() as i64;
    unix + 11_644_473_600_000_000
}

/// Where imported cookies go: one Kite profile's cookie store (CEF), or a list in tests.
pub(crate) trait CookieWriter {
    /// False when the store refused it.
    fn set(&mut self, cookie: &ChromeCookie) -> bool;
    fn flush(&mut self) {}
}

/// Write the cookies not expired yet. Returns how many were accepted.
pub(crate) fn write_cookies(cookies: &[ChromeCookie], writer: &mut dyn CookieWriter) -> usize {
    let now = now_1601();
    let n = cookies.iter().filter(|c| c.expires_utc == 0 || c.expires_utc > now).filter(|c| writer.set(c)).count();
    writer.flush();
    n
}

/// A Kite profile's CEF cookie store (main thread).
pub(crate) struct CefCookies(CookieManager);

impl CefCookies {
    /// The store of `profile` (its own request context; `default` is the global one). None for a profile that is gone.
    pub(crate) fn of(profile: &str) -> Option<CefCookies> {
        crate::profiles::cookie_manager(profile).map(CefCookies)
    }
}

impl CookieWriter for CefCookies {
    fn set(&mut self, c: &ChromeCookie) -> bool {
        let host = c.host.trim_start_matches('.');
        let url = format!("{}://{host}{}", if c.secure { "https" } else { "http" }, c.path);
        let cookie = Cookie {
            name: CefString::from(c.name.as_str()),
            value: CefString::from(c.value.as_str()),
            // A leading dot is a domain cookie; without one, an empty domain makes a host cookie.
            domain: CefString::from(if c.host.starts_with('.') { c.host.as_str() } else { "" }),
            path: CefString::from(c.path.as_str()),
            secure: c.secure as i32,
            httponly: c.httponly as i32,
            has_expires: (c.expires_utc > 0) as i32,
            expires: Basetime { val: c.expires_utc },
            same_site: match c.samesite {
                0 => CookieSameSite::NO_RESTRICTION,
                1 => CookieSameSite::LAX_MODE,
                2 => CookieSameSite::STRICT_MODE,
                _ => CookieSameSite::UNSPECIFIED,
            },
            ..Default::default()
        };
        self.0.set_cookie(Some(&CefString::from(url.as_str())), Some(&cookie), None) == 1
    }

    fn flush(&mut self) {
        self.0.flush_store(None);
    }
}

/// Main thread. Returns how many CEF accepted. Expired cookies are skipped.
pub(crate) fn set_all(cookies: &[ChromeCookie], into: &str) -> usize {
    let Some(mut store) = CefCookies::of(into) else { return 0 };
    write_cookies(cookies, &mut store)
}
