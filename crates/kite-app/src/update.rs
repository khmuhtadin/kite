//! Updates: Kite reads a small feed, offers the newer version it names, and on one click downloads it, swaps
//! the app and opens it again.
//!
//! The feed (`FEED`, or `KITE_UPDATE_FEED`) is JSON:
//!   { "version": "0.2.0", "url": "https://…/Kite-0.2.0.dmg", "sha256": "<hex>", "signature": "<base64>",
//!     "notes": "one line" }
//! `signature` is Ed25519 over "<version>\n<sha256>", made by scripts/release.sh with the release key; Kite
//! holds the public half (`PUBLIC_KEY`). A feed that doesn't verify is ignored, and a download whose SHA-256
//! differs is thrown away, so whoever can write to the download server still can't make Kite run their app.
//!
//! Publishes `kite.update`: null (nothing newer), or
//!   { version, notes, state: "available" | "downloading" | "installing" | "failed", progress: 0..1, error? }.
//! Actions: `check_update` (no arg; a notice says so when there is nothing newer), `install_update` (no arg).
use crate::{agent_runner, main_thread, tabs};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};
use zgx_script::ScriptHost;

const FEED: &str = "https://dl.khaisa.studio/kite/latest.json";
/// The release key's public half (scripts/release.sh signs with the private one).
const PUBLIC_KEY: &str = "U6mEY2C2mm1aXsNM/W4FCBCGI34LQeSY/FPTlkCh6AQ=";

pub const ACTIONS: &[&str] = &["check_update", "install_update"];

#[derive(Deserialize, Clone)]
struct Release {
    version: String,
    url: String,
    sha256: String,
    signature: String,
    #[serde(default)]
    notes: String,
}

/// The newer release the feed last named.
static FOUND: Mutex<Option<Release>> = Mutex::new(None);
/// An install is under way: no second one starts, and a check leaves the shown state alone.
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |_| invoke(name));
    }
    agent_runner::set_shared("kite.update", Json::Null);
    // Once a little after launch, then every six hours.
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(20));
        check(false);
        std::thread::sleep(Duration::from_secs(6 * 3600));
    });
}

pub fn invoke(name: &str) {
    match name {
        "check_update" => drop(std::thread::spawn(|| check(true))),
        "install_update" => {
            if !BUSY.swap(true, Ordering::SeqCst) {
                std::thread::spawn(|| {
                    if let Err(e) = download_and_swap() {
                        publish("failed", 0.0, Some(format!("{e:#}")));
                    }
                    BUSY.store(false, Ordering::SeqCst);
                });
            }
        }
        _ => {}
    }
}

/// Read the feed. `asked`: the user pressed "Check for updates", so say when there is nothing.
fn check(asked: bool) {
    if BUSY.load(Ordering::SeqCst) {
        return;
    }
    let found = match newer() {
        Ok(found) => found,
        Err(e) => {
            eprintln!("kite: update: {e:#}");
            if asked {
                notice(format!("Couldn't check for updates: {e:#}"), "error");
            }
            return;
        }
    };
    let (new, version) = {
        let mut held = FOUND.lock().unwrap();
        let new = found.as_ref().map(|r| &r.version) != held.as_ref().map(|r| &r.version);
        *held = found.clone();
        (new, found.map(|r| r.version))
    };
    match version {
        Some(version) if new => {
            publish("available", 0.0, None);
            notice(format!("Kite {version} is available. Update in Settings › About."), "info");
        }
        None if asked => notice(format!("Kite {} is the latest version", env!("CARGO_PKG_VERSION")), "success"),
        _ => {}
    }
}

/// The feed's release when it is signed by the release key and newer than this build.
fn newer() -> anyhow::Result<Option<Release>> {
    let feed = std::env::var("KITE_UPDATE_FEED").unwrap_or_else(|_| FEED.into());
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build().into();
    let text = agent.get(&feed).call()?.body_mut().read_to_string()?;
    let release: Release = serde_json::from_str(&text)?;
    anyhow::ensure!(signed(&release), "the update feed is not signed by Kite's release key");
    Ok((numbers(&release.version) > numbers(env!("CARGO_PKG_VERSION"))).then_some(release))
}

fn signed(r: &Release) -> bool {
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Ok(key), Ok(signature)) = (b64.decode(PUBLIC_KEY), b64.decode(&r.signature)) else { return false };
    let message = format!("{}\n{}", r.version, r.sha256);
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(message.as_bytes(), &signature).is_ok()
}

/// "0.10.2" as [0, 10, 2], to compare versions.
fn numbers(version: &str) -> Vec<u64> {
    let core = version.trim().split(['-', '+']).next().unwrap_or("");
    core.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

/// Kite.app, when this binary runs from a bundle Kite may replace.
fn bundle() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let app = exe.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app"));
    let app = app.ok_or_else(|| anyhow::anyhow!("this Kite doesn't run from an app bundle"))?;
    // macOS runs an app opened straight from its disk image from a read-only copy.
    anyhow::ensure!(!app.to_string_lossy().contains("/AppTranslocation/"), "move Kite to Applications first, then update");
    let parent = app.parent().ok_or_else(|| anyhow::anyhow!("this Kite has no folder to update in"))?;
    let probe = parent.join(".kite-update-probe");
    std::fs::File::create(&probe).map_err(|_| anyhow::anyhow!("Kite can't change {}: move it to Applications to update", parent.display()))?;
    let _ = std::fs::remove_file(probe);
    Ok(app.to_path_buf())
}

fn download_and_swap() -> anyhow::Result<()> {
    let release = FOUND.lock().unwrap().clone().ok_or_else(|| anyhow::anyhow!("no update to install"))?;
    let app = bundle()?;
    let dir = crate::data_dir().join("update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let dmg = dir.join("Kite.dmg");

    publish("downloading", 0.0, None);
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(15))).timeout_recv_body(Some(Duration::from_secs(30))).build().into();
    let mut response = agent.get(&release.url).call()?;
    let total = response.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<f64>().ok());
    let mut body = response.body_mut().with_config().limit(2 << 30).reader();
    let (mut file, mut hash, mut done, mut shown) = (std::fs::File::create(&dmg)?, Sha256::new(), 0f64, 0f64);
    let mut chunk = vec![0u8; 1 << 16];
    loop {
        let n = body.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        file.write_all(&chunk[..n])?;
        hash.update(&chunk[..n]);
        done += n as f64;
        let progress = total.map_or(0.0, |t| done / t);
        if progress - shown >= 0.01 {
            shown = progress;
            publish("downloading", progress, None);
        }
    }
    drop(file);
    let sha: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    anyhow::ensure!(sha == release.sha256.to_lowercase(), "the download doesn't match the release (it was thrown away)");

    publish("installing", 1.0, None);
    let mount = dir.join("mount");
    let attached = Command::new("hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&mount).arg(&dmg).output()?;
    anyhow::ensure!(attached.status.success(), "the disk image didn't open: {}", String::from_utf8_lossy(&attached.stderr).trim());
    let new = mount.join("Kite.app");
    if !new.is_dir() {
        let _ = Command::new("hdiutil").args(["detach", "-quiet"]).arg(&mount).status();
        anyhow::bail!("the disk image holds no Kite.app");
    }
    swap_after_quit(&app, &new, &mount, &dir)?;
    main_thread::run(|| tabs::send(tabs::Ev::Quit));
    Ok(())
}

/// Leave a shell behind that waits for this Kite to exit, puts the new app in its place (the old one comes
/// back if the copy fails) and opens it.
fn swap_after_quit(app: &Path, new: &Path, mount: &Path, dir: &Path) -> anyhow::Result<()> {
    const SCRIPT: &str = r#"
while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
sleep 1
rm -rf "$2.old"
mv "$2" "$2.old" && { ditto "$3" "$2" && rm -rf "$2.old" || { rm -rf "$2"; mv "$2.old" "$2"; }; }
hdiutil detach -quiet "$4"
rm -rf "$5"
open "$2"
"#;
    Command::new("/bin/sh")
        .args(["-c", SCRIPT, "kite-update"])
        .arg(std::process::id().to_string())
        .args([app, new, mount, dir])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(())
}

fn publish(state: &'static str, progress: f64, error: Option<String>) {
    let Some(release) = FOUND.lock().unwrap().clone() else { return };
    let value = json!({"version": release.version, "notes": release.notes, "state": state, "progress": progress, "error": error});
    main_thread::run(move || agent_runner::set_shared("kite.update", value));
}

fn notice(text: String, kind: &'static str) {
    main_thread::run(move || agent_runner::notice(json!({"text": text, "kind": kind})));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        assert!(numbers("1.0") > numbers("0.99.99"));
        assert!(numbers("0.1.0") == numbers("0.1.0"));
        assert!(numbers("0.1.10") > numbers("0.1.9"));
        assert!(numbers("0.2.0-beta.1") == numbers("0.2.0"));
        assert!(numbers(" 0.1.3\n") == numbers("0.1.3"));
    }

    #[test]
    fn a_feed_parses_with_or_without_notes() {
        let full = r#"{"version":"0.2.0","url":"u","sha256":"ab","signature":"s","notes":"n"}"#;
        assert_eq!(serde_json::from_str::<Release>(full).unwrap().notes, "n");
        let bare = r#"{"version":"0.2.0","url":"u","sha256":"ab","signature":"s"}"#;
        assert_eq!(serde_json::from_str::<Release>(bare).unwrap().notes, "");
        assert!(serde_json::from_str::<Release>(r#"{"version":"0.2.0"}"#).is_err());
    }

    #[test]
    fn a_real_signature_verifies_only_for_its_own_message() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let b64 = base64::engine::general_purpose::STANDARD;
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let sig = b64.encode(pair.sign(b"1.0.0\nabc").as_ref());
        let key = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pair.public_key().as_ref());
        assert!(key.verify(b"1.0.0\nabc", &b64.decode(&sig).unwrap()).is_ok());
        assert!(key.verify(b"1.0.1\nabc", &b64.decode(&sig).unwrap()).is_err());
    }

    #[test]
    fn only_the_release_key_signs_a_feed() {
        let release = |signature: &str| Release { version: "9.9.9".into(), url: String::new(), sha256: "00".into(), signature: signature.into(), notes: String::new() };
        assert!(!signed(&release("")));
        assert!(!signed(&release("AAAA")));
        assert!(!signed(&release(&"A".repeat(88))));
    }
}
