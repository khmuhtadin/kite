//! "No signing in again": cookies from a Chromium-family browser into Kite's CEF cookie store.
//! The browser encrypts them with a password in the login Keychain ("<Name> Safe Storage"); reading
//! it makes macOS ask the user once. Values are never logged.
use crate::{agent_runner, library, main_thread};
use cef::*;
use kite_store::cookies::{read_chrome_cookies, ChromeCookie};
use serde_json::json;

/// The Keychain service holding a browser's cookie password.
pub(crate) fn service(id: &str, name: &str) -> String {
    match id {
        "chrome" => "Chrome Safe Storage".into(),
        "edge" => "Microsoft Edge Safe Storage".into(),
        _ => format!("{name} Safe Storage"),
    }
}

/// `security find-generic-password -w -s <service>` (by service only: account names differ).
pub(crate) fn keychain_password(service: &str) -> anyhow::Result<String> {
    let out = std::process::Command::new("/usr/bin/security").args(["find-generic-password", "-w", "-s", service]).output()?;
    if !out.status.success() {
        anyhow::bail!("no Keychain item {service:?} (or access was refused)");
    }
    Ok(String::from_utf8(out.stdout)?.trim_end_matches('\n').to_string())
}

/// Read every profile's cookies on a worker thread, then set them in Kite profile `into` on the main thread.
pub fn import(from: String, into: String) {
    let Some(&(id, name, _)) = library::BROWSERS.iter().find(|b| b.0 == from) else { return };
    std::thread::spawn(move || {
        let result = (|| -> anyhow::Result<Vec<ChromeCookie>> {
            let password = keychain_password(&service(id, name))?;
            let mut all = Vec::new();
            for dir in library::profiles(id) {
                let file = [dir.join("Network/Cookies"), dir.join("Cookies")].into_iter().find(|p| p.exists());
                if let Some(file) = file {
                    all.extend(read_chrome_cookies(&file, &password)?);
                }
            }
            Ok(all)
        })();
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

/// Main thread. Returns how many CEF accepted. Expired cookies are skipped.
fn set_all(cookies: &[ChromeCookie], into: &str) -> usize {
    let Some(manager) = crate::profiles::cookie_manager(into) else { return 0 };
    let now = now_1601();
    let mut n = 0;
    for c in cookies.iter().filter(|c| c.expires_utc == 0 || c.expires_utc > now) {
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
        if manager.set_cookie(Some(&CefString::from(url.as_str())), Some(&cookie), None) == 1 {
            n += 1;
        }
    }
    manager.flush_store(None);
    n
}
