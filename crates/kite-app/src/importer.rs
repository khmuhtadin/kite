//! `import_all`: everything from another browser on this Mac, every profile: bookmarks, history, saved passwords
//! (into the vault), sign-ins (cookies, into a Kite profile) and its extensions (copied into Kite's, loaded at the
//! next launch). Runs on a worker thread and publishes `kite.import` as it goes. Cookie and password values are never
//! logged or shown, only counts.
use crate::{agent_runner, cookies_import, import_more, library, main_thread, vault};
use serde_json::{json, Value as Json};
use std::sync::atomic::{AtomicBool, Ordering};

/// One import at a time (each may ask the Keychain).
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Start importing from `from` (a `kite.browsers` id); sign-ins go to Kite profile `into`.
pub fn start(from: String, into: String) {
    let chromium = library::BROWSERS.iter().find(|b| b.0 == from).map(|b| b.1);
    let name = chromium.unwrap_or_else(|| import_more::name(&from));
    if chromium.is_none() && !import_more::handles(&from) || RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut st = json!({"from": from, "name": name, "running": true, "step": "bookmarks", "counts": {}, "errors": {}, "extensions": []});
    publish(&st);
    std::thread::spawn(move || {
        if chromium.is_none() {
            match import_more::import_now(&from) {
                Ok((marks, visits)) => {
                    st["counts"]["bookmarks"] = json!(marks);
                    st["counts"]["history"] = json!(visits);
                }
                Err(e) => st["errors"]["history"] = json!(format!("{e:#}")),
            }
            return finish(st);
        }
        for dir in library::profiles(&from) {
            let has: Vec<&str> = ["Bookmarks", "History", "Login Data", "Cookies", "Network/Cookies", "Extensions"]
                .into_iter()
                .filter(|f| dir.join(f).exists())
                .collect();
            eprintln!("kite: import: {from} profile {}: {has:?}", dir.display());
        }
        record(&mut st, "bookmarks", library::import_bookmarks(&from));
        // Nothing readable (Full Disk Access, no profile): the rest would fail the same way.
        if st["errors"]["bookmarks"].is_string() {
            return finish(st);
        }
        step(&mut st, "history");
        record(&mut st, "history", library::import_history(&from));
        step(&mut st, "extensions");
        let disabled = crate::extensions::disabled_dir();
        if let Err(e) = crate::extensions::import_from(&library::profiles(&from), &crate::extensions::dir(), |id| disabled.join(id).exists()) {
            st["errors"]["extensions"] = json!(format!("{e:#}"));
        }
        main_thread::run(crate::extensions::publish);
        let extensions = extensions(&from);
        st["counts"]["extensions"] = json!(extensions.len());
        st["extensions"] = Json::Array(extensions);
        // One Keychain question for both: the browser's key opens its passwords and its cookies.
        step(&mut st, "passwords");
        let key = match cookies_import::keychain_password(&from, name) {
            Ok(key) => key,
            Err(e) => {
                let e = format!("{e:#}");
                st["errors"]["passwords"] = json!(e);
                st["errors"]["cookies"] = json!(e);
                return finish(st);
            }
        };
        record(&mut st, "passwords", vault::import_logins(&from, &key).map(|(added, updated)| added + updated));
        step(&mut st, "cookies");
        let cookies = cookies_import::read_all(&from, &key);
        match cookies {
            // CEF's cookie manager lives on the main thread.
            Ok(cookies) => main_thread::run(move || {
                st["counts"]["cookies"] = json!(cookies_import::set_all(&cookies, &into));
                finish(st);
            }),
            Err(e) => {
                st["errors"]["cookies"] = json!(format!("{e:#}"));
                finish(st);
            }
        }
    });
}

fn record(st: &mut Json, kind: &str, result: anyhow::Result<usize>) {
    match result {
        Ok(n) => st["counts"][kind] = json!(n),
        Err(e) => st["errors"][kind] = json!(format!("{e:#}")),
    }
}

fn step(st: &mut Json, kind: &str) {
    st["step"] = json!(kind);
    publish(st);
}

fn publish(st: &Json) {
    let st = st.clone();
    main_thread::run(move || agent_runner::set_shared("kite.import", st));
}

/// The extensions of every profile, once each: { {id, name} }.
fn extensions(from: &str) -> Vec<Json> {
    let mut out: Vec<Json> = Vec::new();
    for dir in library::profiles(from) {
        for (id, name) in kite_store::import_more::chrome_extensions(&dir) {
            if !out.iter().any(|e| e["id"] == id.as_str()) {
                out.push(json!({"id": id, "name": name}));
            }
        }
    }
    out
}

fn finish(mut st: Json) {
    RUNNING.store(false, Ordering::Release);
    st["running"] = json!(false);
    st["step"] = json!("");
    let text = summary(&st);
    eprintln!("kite: import: {text}");
    let kind = if st["errors"].as_object().is_some_and(|e| !e.is_empty()) { "warning" } else { "success" };
    publish(&st);
    main_thread::run(move || agent_runner::notice(json!({"text": text, "kind": kind})));
}

/// "Imported from Arc: 12 bookmarks, 9,250 history entries, ..." with what failed (counts only, never values).
pub fn summary(st: &Json) -> String {
    const KINDS: [(&str, &str); 5] = [
        ("bookmarks", "bookmarks"),
        ("history", "history entries"),
        ("passwords", "passwords"),
        ("cookies", "sign-in cookies"),
        ("extensions", "extensions found"),
    ];
    let parts: Vec<String> = KINDS
        .iter()
        .filter_map(|(k, words)| st["counts"][k].as_u64().map(|n| format!("{} {words}", thousands(n))))
        .collect();
    let failed: Vec<&str> = KINDS.iter().filter(|(k, _)| st["errors"][k].is_string()).map(|(k, _)| *k).collect();
    let mut text = format!("Imported from {}: {}", st["name"].as_str().unwrap_or("?"), if parts.is_empty() { "nothing".into() } else { parts.join(", ") });
    if !failed.is_empty() {
        text.push_str(&format!(". Not imported: {}", failed.join(", ")));
    }
    text
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_and_failures() {
        let st = json!({"name": "Arc", "counts": {"bookmarks": 12, "history": 9250, "extensions": 8}, "errors": {"passwords": "refused", "cookies": "refused"}});
        assert_eq!(summary(&st), "Imported from Arc: 12 bookmarks, 9,250 history entries, 8 extensions found. Not imported: passwords, cookies");
        let st = json!({"name": "Safari", "counts": {}, "errors": {"history": "Full Disk Access"}});
        assert_eq!(summary(&st), "Imported from Safari: nothing. Not imported: history");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(999), "999");
    }
}
