//! The password vault: `vault(id, origin, username, secret_enc, note, created, updated, last_used)` and the
//! sites the user said "Never" for. Secrets are sealed with AES-256-GCM under a 32-byte key kite-app keeps in the
//! Keychain; the entry's origin is the associated data, so a sealed secret moved to another row (another site)
//! does not open. Plaintext never goes in the database, in errors or in logs.
//! Also: Chrome's password CSV (import and export), a Chromium `Login Data` file, origin matching and scrubbing
//! secrets out of text that goes to agents.
pub mod credentials;

use std::path::Path;

use anyhow::{bail, Context};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{params, Connection, OptionalExtension};

use crate::{now, Store};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS vault (
    id INTEGER PRIMARY KEY,
    origin TEXT NOT NULL,
    username TEXT NOT NULL,
    secret_enc BLOB NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL,
    last_used INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS vault_origin ON vault(origin);
CREATE TABLE IF NOT EXISTS vault_never (origin TEXT PRIMARY KEY);
-- Secure input is intentionally separate from exportable, wildcard-matched logins.
CREATE TABLE IF NOT EXISTS secure_credentials (
    id TEXT PRIMARY KEY NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    profile TEXT NOT NULL,
    generation TEXT NOT NULL,
    origin TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('password', 'api_key')),
    secret_enc BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS credential_scope ON secure_credentials(profile, generation, origin, kind);
CREATE TABLE IF NOT EXISTS vault_info (kind TEXT PRIMARY KEY, data_enc BLOB NOT NULL, updated INTEGER NOT NULL);
";

/// Entries keep the Kite `profile` they were saved in (imports tag theirs); an older kite.db gets the column at open.
pub(crate) fn migrate(conn: &Connection) -> anyhow::Result<()> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info('vault')")?;
    let columns: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if !columns.iter().any(|c| c == "profile") {
        conn.execute_batch("ALTER TABLE vault ADD COLUMN profile TEXT NOT NULL DEFAULT 'default'")?;
    }
    Ok(())
}

/// The vault key. No Debug or Display: it is never printed.
pub struct VaultKey(pub [u8; 32]);

/// A saved login without its secret.
#[derive(Debug, Clone, PartialEq)]
pub struct VaultEntry {
    pub id: i64,
    /// `https://example.com`, or `https://*.example.com` for the site and its subdomains.
    pub origin: String,
    pub username: String,
    pub note: String,
    pub created: i64,
    pub updated: i64,
    /// Unix seconds of the last fill; 0 = never.
    pub last_used: i64,
    /// The Kite profile it was saved or imported in.
    pub profile: String,
}

/// A login read from a CSV export or another browser. Debug prints no password.
#[derive(Clone, PartialEq)]
pub struct Login {
    pub origin: String,
    pub username: String,
    pub password: String,
    pub note: String,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Login({} {:?})", self.origin, self.username)
    }
}

fn aead(key: &VaultKey) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key.0).expect("32-byte key"))
}

/// `nonce (12 bytes) || ciphertext || tag`, bound to `origin`.
pub fn seal(key: &VaultKey, origin: &str, secret: &str) -> Vec<u8> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).expect("system random");
    let mut data = secret.as_bytes().to_vec();
    aead(key)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(origin.as_bytes()), &mut data)
        .expect("seal");
    let mut out = nonce.to_vec();
    out.extend(data);
    out
}

/// The secret `seal` made for `origin`. Fails on a wrong key, another origin, or a changed blob.
pub fn open(key: &VaultKey, origin: &str, blob: &[u8]) -> anyhow::Result<String> {
    if blob.len() < NONCE_LEN {
        bail!("vault entry is damaged");
    }
    let (nonce, sealed) = blob.split_at(NONCE_LEN);
    let mut data = sealed.to_vec();
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| anyhow::anyhow!("vault entry is damaged"))?;
    let plain = aead(key)
        .open_in_place(nonce, Aad::from(origin.as_bytes()), &mut data)
        .map_err(|_| anyhow::anyhow!("vault entry does not open with this key"))?;
    String::from_utf8(plain.to_vec()).context("vault entry is not text")
}

/// A new random password for a sign-up or a reset: 20 characters with a lower and an upper case letter, a digit
/// and a symbol (the symbols most sites accept).
pub fn generate_password() -> String {
    const CHARS: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789!@#-_";
    let rng = SystemRandom::new();
    loop {
        let mut bytes = [0u8; 20];
        rng.fill(&mut bytes).expect("system random");
        // 248 is a multiple of CHARS.len() (62): no bias.
        if bytes.iter().any(|b| *b >= 248) {
            continue;
        }
        let pw: String = bytes.iter().map(|b| CHARS[*b as usize % CHARS.len()] as char).collect();
        let has = |f: fn(&char) -> bool| pw.chars().any(|c| f(&c));
        if has(char::is_ascii_lowercase) && has(char::is_ascii_uppercase) && has(char::is_ascii_digit) && has(|c| "!@#-_".contains(*c)) {
            return pw;
        }
    }
}

/// A fresh random key (for the Keychain item, made on first use).
pub fn new_key() -> VaultKey {
    let mut k = [0u8; 32];
    SystemRandom::new().fill(&mut k).expect("system random");
    VaultKey(k)
}

/// `https://Example.com:443/login?x` -> `https://example.com`. Only http(s); None for anything else.
pub fn origin_of(url: &str) -> Option<String> {
    let url = url.trim().replace('\\', "/");
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("").to_lowercase();
    let host = match (scheme.as_str(), host.strip_suffix(":443"), host.strip_suffix(":80")) {
        ("https", Some(h), _) | ("http", _, Some(h)) => h.to_string(),
        _ => host,
    };
    if host.is_empty() || host.starts_with(':') {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

/// Whether a saved origin fills on a page's origin: the same origin, or a saved `scheme://*.site` on that site
/// or any of its subdomains (same scheme and port).
pub fn origin_matches(saved: &str, page: &str) -> bool {
    if saved == page {
        return true;
    }
    let (Some((s_scheme, s_host)), Some((p_scheme, p_host))) = (saved.split_once("://"), page.split_once("://")) else {
        return false;
    };
    let Some(base) = s_host.strip_prefix("*.") else { return false };
    s_scheme == p_scheme && !base.is_empty() && (p_host == base || p_host.ends_with(&format!(".{base}")))
}

/// A saved origin as typed in Settings: a URL, or `*.site` / `https://*.site` for subdomains too. None: not a site.
pub fn saved_origin(text: &str) -> Option<String> {
    let text = text.trim();
    let with_scheme = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
    let (scheme, rest) = with_scheme.split_once("://")?;
    match rest.strip_prefix("*.") {
        // A wildcard needs a site under it, never a bare suffix like `*.com`.
        Some(rest) => origin_of(&format!("{scheme}://{rest}")).filter(|o| o.contains('.')).map(|o| o.replacen("://", "://*.", 1)),
        None => origin_of(&with_scheme),
    }
}

// ---------------------------------------------------------------- CSV

/// Rows of a CSV text (RFC 4180: quoted fields hold commas, quotes as `""` and newlines).
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].is_empty()));
    rows
}

/// Chrome / Edge / Brave "Export passwords": `name,url,username,password,note` (note may be missing). Rows that
/// are not a web site (android apps) or have no password are skipped.
pub fn parse_chrome_csv(text: &str) -> anyhow::Result<Vec<Login>> {
    let mut rows = csv_rows(text).into_iter();
    let header: Vec<String> = rows.next().context("the file is empty")?.iter().map(|h| h.trim().to_lowercase()).collect();
    let col = |name: &str| header.iter().position(|h| h == name);
    let (Some(url), Some(user), Some(pass)) = (col("url"), col("username"), col("password")) else {
        bail!("not a password export: the first line needs url, username and password columns");
    };
    let note = col("note");
    let mut out = Vec::new();
    for r in rows {
        let get = |i: usize| r.get(i).cloned().unwrap_or_default();
        let Some(origin) = origin_of(&get(url)) else { continue };
        let password = get(pass);
        if password.is_empty() {
            continue;
        }
        out.push(Login { origin, username: get(user), password, note: note.map(get).unwrap_or_default() });
    }
    Ok(out)
}

fn csv_field(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Chrome's CSV format, every field quoted. `logins`: (entry, its secret).
pub fn export_csv(logins: &[(VaultEntry, String)]) -> String {
    let mut out = String::from("name,url,username,password,note\n");
    for (e, secret) in logins {
        let host = e.origin.split_once("://").map_or(e.origin.as_str(), |(_, h)| h);
        let url = e.origin.replacen("://*.", "://", 1);
        let fields = [host, url.as_str(), e.username.as_str(), secret.as_str(), e.note.as_str()];
        out.push_str(&fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------- Chromium Login Data

/// Every saved password in a Chromium `Login Data` file (copied first: the browser may hold a lock), decrypted
/// with the browser's "Safe Storage" Keychain password (the same `v10` scheme as its cookies). Entries that do not
/// decrypt, have no password, or are not web sites are skipped.
pub fn read_chrome_logins(path: &Path, password: &str) -> anyhow::Result<Vec<Login>> {
    let dir = tempfile::tempdir()?;
    let copy = dir.path().join("Login Data");
    std::fs::copy(path, &copy)?;
    let wal = path.with_file_name("Login Data-wal");
    if wal.exists() {
        std::fs::copy(&wal, dir.path().join("Login Data-wal"))?;
    }
    let db = Connection::open(&copy)?;
    let key = crate::cookies::chrome_key(password);
    let mut stmt = db.prepare("SELECT origin_url, username_value, password_value FROM logins WHERE blacklisted_by_user = 0")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (url, username, enc) = row?;
        let (Some(origin), Some(password)) = (origin_of(&url), crate::cookies::decrypt(&key, &enc, false)) else { continue };
        if !password.is_empty() {
            out.push(Login { origin, username, password, note: String::new() });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- scrubbing

/// What a secret is replaced with.
pub const MASK: &str = "••••";

fn percent(s: &str, keep: &str, plus_for_space: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || keep.as_bytes().contains(&b) {
            out.push(b as char);
        } else if b == b' ' && plus_for_space {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `text` with every secret replaced by [`MASK`]: as is, JSON-escaped, URL-encoded and form-encoded (how a
/// password shows in `eval` results, `network` request bodies and query strings).
pub fn scrub(text: &str, secrets: &[String]) -> String {
    let mut forms: Vec<String> = Vec::new();
    for s in secrets.iter().filter(|s| !s.is_empty()) {
        let json = serde_json::to_string(s).unwrap();
        for f in [
            s.clone(),
            json[1..json.len() - 1].to_string(),
            percent(s, "-_.!~*'()", false),
            percent(s, "-_.*", true),
        ] {
            if !forms.contains(&f) {
                forms.push(f);
            }
        }
    }
    forms.sort_by_key(|f| std::cmp::Reverse(f.len()));
    let mut out = text.to_string();
    for f in forms {
        out = out.replace(&f, MASK);
    }
    out
}

// ---------------------------------------------------------------- the store

fn entry(r: &rusqlite::Row) -> rusqlite::Result<VaultEntry> {
    Ok(VaultEntry {
        id: r.get(0)?,
        origin: r.get(1)?,
        username: r.get(2)?,
        note: r.get(3)?,
        created: r.get(4)?,
        updated: r.get(5)?,
        last_used: r.get(6)?,
        profile: r.get(7)?,
    })
}

const COLUMNS: &str = "id, origin, username, note, created, updated, last_used, profile";

impl Store {
    pub fn vault_add(&self, key: &VaultKey, origin: &str, username: &str, secret: &str, note: &str) -> anyhow::Result<i64> {
        let t = now();
        self.conn.execute(
            "INSERT INTO vault (origin, username, secret_enc, note, created, updated) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![origin, username, seal(key, origin, secret), note, t],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Every entry, by origin then username.
    pub fn vault_entries(&self) -> anyhow::Result<Vec<VaultEntry>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {COLUMNS} FROM vault ORDER BY origin, username"))?;
        let rows = stmt.query_map([], entry)?.collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// The entries that fill on a page of `page_origin`, the most recently used first.
    pub fn vault_matching(&self, page_origin: &str) -> anyhow::Result<Vec<VaultEntry>> {
        let mut all: Vec<VaultEntry> = self.vault_entries()?.into_iter().filter(|e| origin_matches(&e.origin, page_origin)).collect();
        all.sort_by_key(|e| std::cmp::Reverse((e.last_used, e.updated)));
        Ok(all)
    }

    /// `vault_matching`, the entries of Kite profile `profile` first.
    pub fn vault_matching_in(&self, page_origin: &str, profile: &str) -> anyhow::Result<Vec<VaultEntry>> {
        let mut all = self.vault_matching(page_origin)?;
        all.sort_by_key(|e| e.profile != profile);
        Ok(all)
    }

    pub fn vault_entry(&self, id: i64) -> anyhow::Result<Option<VaultEntry>> {
        let sql = format!("SELECT {COLUMNS} FROM vault WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], entry).optional()?)
    }

    /// The entry saved for exactly `origin` and `username`.
    pub fn vault_find(&self, origin: &str, username: &str) -> anyhow::Result<Option<VaultEntry>> {
        let sql = format!("SELECT {COLUMNS} FROM vault WHERE origin = ?1 AND username = ?2");
        Ok(self.conn.query_row(&sql, [origin, username], entry).optional()?)
    }

    /// The decrypted secret of entry `id`.
    pub fn vault_secret(&self, key: &VaultKey, id: i64) -> anyhow::Result<String> {
        let (origin, blob): (String, Vec<u8>) =
            self.conn.query_row("SELECT origin, secret_enc FROM vault WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        open(key, &origin, &blob)
    }

    /// Change an entry. `secret` None keeps the old one (sealed again for a new origin).
    pub fn vault_update(&self, key: &VaultKey, id: i64, origin: &str, username: &str, secret: Option<&str>, note: &str) -> anyhow::Result<()> {
        let secret = match secret {
            Some(s) => s.to_string(),
            None => self.vault_secret(key, id)?,
        };
        let n = self.conn.execute(
            "UPDATE vault SET origin = ?2, username = ?3, secret_enc = ?4, note = ?5, updated = ?6 WHERE id = ?1",
            params![id, origin, username, seal(key, origin, &secret), note, now()],
        )?;
        if n == 0 {
            bail!("no vault entry {id}");
        }
        Ok(())
    }

    pub fn vault_delete(&self, id: i64) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM vault WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Entry `id` was just filled.
    pub fn vault_used(&self, id: i64) -> anyhow::Result<()> {
        self.conn.execute("UPDATE vault SET last_used = ?2 WHERE id = ?1", params![id, now()])?;
        Ok(())
    }

    /// Add logins (an import); one saved for the same origin and username gets the new password and note.
    /// Returns (added, updated).
    pub fn vault_import(&mut self, key: &VaultKey, logins: &[Login]) -> anyhow::Result<(usize, usize)> {
        self.vault_import_in(key, logins, "default")
    }

    /// `vault_import` into Kite profile `profile`: the same origin and username in another profile is its own entry.
    pub fn vault_import_in(&mut self, key: &VaultKey, logins: &[Login], profile: &str) -> anyhow::Result<(usize, usize)> {
        let tx = self.conn.transaction()?;
        let (mut added, mut updated) = (0, 0);
        let t = now();
        for l in logins {
            let blob = seal(key, &l.origin, &l.password);
            let n = tx.execute(
                "UPDATE vault SET secret_enc = ?3, note = ?4, updated = ?5 WHERE origin = ?1 AND username = ?2 AND profile = ?6",
                params![l.origin, l.username, blob, l.note, t, profile],
            )?;
            if n > 0 {
                updated += 1;
            } else {
                tx.execute(
                    "INSERT INTO vault (origin, username, secret_enc, note, created, updated, profile) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                    params![l.origin, l.username, blob, l.note, t, profile],
                )?;
                added += 1;
            }
        }
        tx.commit()?;
        Ok((added, updated))
    }

    /// "Never for this site": no save offer on `origin` again.
    /// Save the details the user gave in a form of `kind` ("address", "contact", ...): `data` is JSON
    /// `{field key: value}`, sealed like a password. One per kind; a new save replaces it.
    pub fn vault_info_save(&self, key: &VaultKey, kind: &str, data: &str) -> anyhow::Result<()> {
        let sealed = seal(key, &format!("kite-info:{kind}"), data);
        self.conn.execute(
            "INSERT INTO vault_info (kind, data_enc, updated) VALUES (?1, ?2, ?3)
             ON CONFLICT(kind) DO UPDATE SET data_enc = excluded.data_enc, updated = excluded.updated",
            params![kind, sealed, now()],
        )?;
        Ok(())
    }

    /// The saved details of `kind` (JSON), if any.
    pub fn vault_info(&self, key: &VaultKey, kind: &str) -> anyhow::Result<Option<String>> {
        let blob: Option<Vec<u8>> = self.conn.query_row("SELECT data_enc FROM vault_info WHERE kind = ?1", [kind], |r| r.get(0)).optional()?;
        blob.map(|b| open(key, &format!("kite-info:{kind}"), &b)).transpose()
    }

    pub fn vault_never_add(&self, origin: &str) -> anyhow::Result<()> {
        self.conn.execute("INSERT OR IGNORE INTO vault_never (origin) VALUES (?1)", [origin])?;
        Ok(())
    }

    pub fn vault_never_remove(&self, origin: &str) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM vault_never WHERE origin = ?1", [origin])?;
        Ok(())
    }

    pub fn vault_never(&self) -> anyhow::Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT origin FROM vault_never ORDER BY origin")?;
        let rows = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(b: u8) -> VaultKey {
        VaultKey([b; 32])
    }

    #[test]
    fn saved_details_are_sealed_per_kind_and_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("kite.db")).unwrap();
        let k = key(5);
        assert_eq!(s.vault_info(&k, "address").unwrap(), None);
        s.vault_info_save(&k, "address", r#"{"city":"Batam"}"#).unwrap();
        s.vault_info_save(&k, "address", r#"{"city":"Medan"}"#).unwrap();
        assert_eq!(s.vault_info(&k, "address").unwrap().as_deref(), Some(r#"{"city":"Medan"}"#));
        assert!(s.vault_info(&key(6), "address").is_err());
        s.conn.execute("UPDATE vault_info SET kind = 'contact'", []).unwrap();
        assert!(s.vault_info(&k, "contact").is_err(), "sealed to its kind");
    }

    #[test]
    fn generated_passwords_are_long_mixed_and_different() {
        let a = generate_password();
        assert_eq!(a.len(), 20);
        assert!(a.chars().any(|c| c.is_ascii_uppercase()) && a.chars().any(|c| c.is_ascii_digit()) && a.chars().any(|c| "!@#-_".contains(c)));
        assert_ne!(a, generate_password());
    }

    #[test]
    fn seal_open_round_trip() {
        let k = key(7);
        let blob = seal(&k, "https://a.com", "hunter2 ✓");
        assert!(!blob.windows(7).any(|w| w == b"hunter2"), "no plaintext in the blob");
        assert_eq!(open(&k, "https://a.com", &blob).unwrap(), "hunter2 ✓");
        assert_ne!(seal(&k, "https://a.com", "x"), seal(&k, "https://a.com", "x"), "fresh nonce each time");
        assert!(open(&key(8), "https://a.com", &blob).is_err(), "wrong key");
        assert!(open(&k, "https://evil.com", &blob).is_err(), "bound to its origin");
        let mut bad = blob.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open(&k, "https://a.com", &bad).is_err(), "tampered");
        assert!(open(&k, "https://a.com", &[1, 2]).is_err());
        let err = format!("{:#}", open(&key(8), "https://a.com", &blob).unwrap_err());
        assert!(!err.contains("hunter2"));
    }

    #[test]
    fn origins() {
        assert_eq!(origin_of("https://Accounts.Google.com/signin?x=1").as_deref(), Some("https://accounts.google.com"));
        assert_eq!(origin_of("https://a.com:443/").as_deref(), Some("https://a.com"));
        assert_eq!(origin_of("http://a.com:8080").as_deref(), Some("http://a.com:8080"));
        assert_eq!(origin_of("https://user:pw@a.com/x").as_deref(), Some("https://a.com"));
        assert_eq!(origin_of("android://abc@com.app/"), None);
        assert_eq!(origin_of("javascript:alert(1)"), None);
        assert_eq!(origin_of("https://"), None);
        assert_eq!(saved_origin("*.example.com").as_deref(), Some("https://*.example.com"));
        assert_eq!(saved_origin("http://*.Example.com/x").as_deref(), Some("http://*.example.com"));
        assert_eq!(saved_origin("example.com/login").as_deref(), Some("https://example.com"));
        assert_eq!(saved_origin("ftp://x"), None);
        assert_eq!(saved_origin("*.com"), None, "no wildcard over a bare suffix");
        assert_eq!(origin_of(r"https://evil.com\@a.com/").as_deref(), Some("https://evil.com"));
    }

    #[test]
    fn matching() {
        assert!(origin_matches("https://a.com", "https://a.com"));
        assert!(!origin_matches("https://a.com", "https://login.a.com"), "subdomains only when saved so");
        assert!(!origin_matches("https://a.com", "http://a.com"), "scheme matters");
        assert!(!origin_matches("https://a.com", "https://a.com.evil.net"));
        assert!(origin_matches("https://*.a.com", "https://login.a.com"));
        assert!(origin_matches("https://*.a.com", "https://x.y.a.com"));
        assert!(origin_matches("https://*.a.com", "https://a.com"));
        assert!(!origin_matches("https://*.a.com", "https://evila.com"));
        assert!(!origin_matches("https://*.a.com", "https://a.com.evil.net"));
        assert!(!origin_matches("https://*.a.com", "http://login.a.com"));
        assert!(!origin_matches("https://*.", "https://x."));
    }

    #[test]
    fn chrome_csv_with_quotes_commas_and_newlines() {
        let text = "\u{feff}name,url,username,password,note\r\n\
            a.com,https://a.com/login,ann,\"p,a\"\"ss\",\"line1\nline2\"\r\n\
            app,android://hash@com.app/,bob,pw,\n\
            b.com,https://b.com/,carl,,\n\
            c.com,https://C.com:443/x,\"dan, jr\",s3cret\n";
        let got = parse_chrome_csv(text).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].origin, "https://a.com");
        assert_eq!(got[0].username, "ann");
        assert_eq!(got[0].password, "p,a\"ss");
        assert_eq!(got[0].note, "line1\nline2");
        assert_eq!(got[1].origin, "https://c.com");
        assert_eq!(got[1].username, "dan, jr");
        assert_eq!(got[1].note, "");
        // Four columns (older exports), any order.
        let got = parse_chrome_csv("url,name,password,username\nhttps://d.com,d,pw,eve").unwrap();
        assert_eq!((got[0].username.as_str(), got[0].password.as_str()), ("eve", "pw"));
        assert!(parse_chrome_csv("a,b\n1,2").is_err());
        assert!(parse_chrome_csv("").is_err());
        assert!(!format!("{:?}", got[0]).contains("pw"), "Debug prints no password");
    }

    #[test]
    fn export_then_import() {
        let e = |origin: &str, username: &str, note: &str| VaultEntry {
            id: 1,
            origin: origin.into(),
            username: username.into(),
            note: note.into(),
            created: 0,
            updated: 0,
            last_used: 0,
            profile: "default".into(),
        };
        let csv = export_csv(&[(e("https://a.com", "ann", "n,1"), "p\"w,\n2".into()), (e("https://*.b.com", "bo", ""), "x".into())]);
        assert!(csv.starts_with("name,url,username,password,note\n\"a.com\",\"https://a.com\""));
        let back = parse_chrome_csv(&csv).unwrap();
        assert_eq!(back[0].password, "p\"w,\n2");
        assert_eq!(back[0].note, "n,1");
        assert_eq!(back[1].origin, "https://b.com");
    }

    #[test]
    fn scrubbing() {
        let secrets = vec!["p@ss w\"rd".to_string(), String::new()];
        let text = r#"raw p@ss w"rd json "p@ss w\"rd" url p%40ss%20w%22rd form p%40ss+w%22rd"#;
        let out = scrub(text, &secrets);
        assert_eq!(out, "raw •••• json \"••••\" url •••• form ••••");
        assert_eq!(scrub("nothing here", &secrets), "nothing here");
        // A longer secret that contains a shorter one goes first.
        assert_eq!(scrub("abcdef", &["abc".into(), "abcdef".into()]), "••••");
    }

    #[test]
    fn store_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("kite.db")).unwrap();
        let k = key(3);
        let a = s.vault_add(&k, "https://a.com", "ann", "pw-a", "").unwrap();
        let w = s.vault_add(&k, "https://*.b.com", "bo", "pw-b", "work").unwrap();
        let raw: Vec<u8> = s.conn.query_row("SELECT secret_enc FROM vault WHERE id = ?1", [a], |r| r.get(0)).unwrap();
        assert!(!raw.windows(4).any(|x| x == b"pw-a"));
        assert_eq!(s.vault_secret(&k, a).unwrap(), "pw-a");
        assert!(s.vault_secret(&key(4), a).is_err());
        assert_eq!(s.vault_matching("https://a.com").unwrap().len(), 1);
        assert_eq!(s.vault_matching("https://sso.b.com").unwrap()[0].id, w);
        assert!(s.vault_matching("https://evil.com").unwrap().is_empty());
        // Moving a sealed secret to another origin's row does not open it there.
        s.conn.execute("UPDATE vault SET origin = 'https://evil.com' WHERE id = ?1", [a]).unwrap();
        assert!(s.vault_secret(&k, a).is_err());
        s.conn.execute("UPDATE vault SET origin = 'https://a.com' WHERE id = ?1", [a]).unwrap();
        // Editing the origin seals again; editing the password keeps the origin.
        s.vault_update(&k, a, "https://*.a.com", "ann", None, "moved").unwrap();
        assert_eq!(s.vault_secret(&k, a).unwrap(), "pw-a");
        s.vault_update(&k, a, "https://*.a.com", "ann", Some("new"), "").unwrap();
        assert_eq!(s.vault_secret(&k, a).unwrap(), "new");
        assert_eq!(s.vault_find("https://*.a.com", "ann").unwrap().unwrap().id, a);
        s.vault_used(a).unwrap();
        assert!(s.vault_entry(a).unwrap().unwrap().last_used > 0);
        let l = |o: &str, u: &str, p: &str| Login { origin: o.into(), username: u.into(), password: p.into(), note: String::new() };
        let (added, updated) = s.vault_import(&k, &[l("https://*.b.com", "bo", "imp"), l("https://c.com", "cy", "c")]).unwrap();
        assert_eq!((added, updated), (1, 1));
        assert_eq!(s.vault_secret(&k, w).unwrap(), "imp");
        s.vault_delete(a).unwrap();
        assert!(s.vault_entry(a).unwrap().is_none());
        assert_eq!(s.vault_entries().unwrap().len(), 2);
        s.vault_never_add("https://x.com").unwrap();
        s.vault_never_add("https://x.com").unwrap();
        assert_eq!(s.vault_never().unwrap(), vec!["https://x.com".to_string()]);
        s.vault_never_remove("https://x.com").unwrap();
        assert!(s.vault_never().unwrap().is_empty());
    }

    #[test]
    fn reads_login_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Login Data");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB, blacklisted_by_user INTEGER);",
        )
        .unwrap();
        // "session=abc123" from cookies.rs's test vector (AES-128-CBC under chrome_key("peanuts")).
        let mut v10 = b"v10".to_vec();
        v10.extend([0x7f, 0x69, 0xb9, 0x45, 0xfd, 0x3a, 0x63, 0x64, 0x26, 0x0c, 0x8e, 0xab, 0x4a, 0xd7, 0x39, 0x0c]);
        db.execute("INSERT INTO logins VALUES ('https://a.com/login', 'ann', ?1, 0)", [&v10]).unwrap();
        db.execute("INSERT INTO logins VALUES ('https://never.com/', 'x', ?1, 1)", [&v10]).unwrap();
        db.execute("INSERT INTO logins VALUES ('android://h@app/', 'x', ?1, 0)", [&v10]).unwrap();
        db.execute("INSERT INTO logins VALUES ('https://b.com/', 'x', x'763130ffff', 0)", []).unwrap();
        drop(db);
        let got = read_chrome_logins(&path, "peanuts").unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].origin.as_str(), got[0].username.as_str(), got[0].password.as_str()), ("https://a.com", "ann", "session=abc123"));
    }
}
