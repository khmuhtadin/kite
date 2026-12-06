//! Cookies from a Chromium-family browser's `Cookies` sqlite file, decrypted with the browser's
//! "<Name> Safe Storage" Keychain password (macOS `v10` format: AES-128-CBC, PBKDF2-SHA1 key).
//! Crypto is CommonCrypto (in libSystem).
use std::ffi::c_char;
use std::path::Path;

use rusqlite::Connection;

#[derive(Debug, Clone, PartialEq)]
pub struct ChromeCookie {
    pub host: String,
    pub name: String,
    pub value: String,
    pub path: String,
    /// Microseconds since 1601-01-01 (0: a session cookie).
    pub expires_utc: i64,
    pub secure: bool,
    pub httponly: bool,
    /// Chromium's: -1 unspecified, 0 none, 1 lax, 2 strict.
    pub samesite: i64,
}

unsafe extern "C" {
    fn CCKeyDerivationPBKDF(
        algorithm: u32,
        password: *const c_char,
        password_len: usize,
        salt: *const u8,
        salt_len: usize,
        prf: u32,
        rounds: u32,
        derived: *mut u8,
        derived_len: usize,
    ) -> i32;
    fn CCCrypt(
        op: u32,
        alg: u32,
        options: u32,
        key: *const u8,
        key_len: usize,
        iv: *const u8,
        data_in: *const u8,
        data_in_len: usize,
        data_out: *mut u8,
        data_out_available: usize,
        data_out_moved: *mut usize,
    ) -> i32;
}

/// The AES key from the Keychain password.
pub fn chrome_key(password: &str) -> [u8; 16] {
    let mut key = [0u8; 16];
    let salt = b"saltysalt";
    // kCCPBKDF2 = 2, kCCPRFHmacAlgSHA1 = 1
    let r = unsafe {
        CCKeyDerivationPBKDF(2, password.as_ptr().cast(), password.len(), salt.as_ptr(), salt.len(), 1, 1003, key.as_mut_ptr(), 16)
    };
    assert_eq!(r, 0, "CCKeyDerivationPBKDF failed");
    key
}

/// Decrypt one `encrypted_value`. `hashed`: the DB is version 24 or later, where the plaintext starts
/// with SHA-256 of the host (32 bytes). None for anything that is not `v10` or does not decrypt.
pub fn decrypt(key: &[u8; 16], encrypted: &[u8], hashed: bool) -> Option<String> {
    let data = encrypted.strip_prefix(b"v10")?;
    let iv = [b' '; 16];
    let mut out = vec![0u8; data.len() + 16];
    let mut moved = 0usize;
    // kCCDecrypt = 1, kCCAlgorithmAES = 0, kCCOptionPKCS7Padding = 1
    let r = unsafe {
        CCCrypt(1, 0, 1, key.as_ptr(), 16, iv.as_ptr(), data.as_ptr(), data.len(), out.as_mut_ptr(), out.len(), &mut moved)
    };
    if r != 0 {
        return None;
    }
    out.truncate(moved);
    let plain = if hashed { out.get(32..)?.to_vec() } else { out };
    String::from_utf8(plain).ok()
}

/// Every cookie of a `Cookies` file (copied first: the browser may hold a lock). Cookies that do not
/// decrypt are skipped.
pub fn read_chrome_cookies(path: &Path, password: &str) -> anyhow::Result<Vec<ChromeCookie>> {
    let dir = tempfile::tempdir()?;
    let copy = dir.path().join("Cookies");
    std::fs::copy(path, &copy)?;
    let wal = path.with_file_name("Cookies-wal");
    if wal.exists() {
        std::fs::copy(&wal, dir.path().join("Cookies-wal"))?;
    }
    let db = Connection::open(&copy)?;
    let version: i64 = db
        .query_row("SELECT value FROM meta WHERE key = 'version'", [], |r| r.get::<_, String>(0))
        .map(|v| v.parse().unwrap_or(0))
        .unwrap_or(0);
    let key = chrome_key(password);
    let mut stmt = db.prepare(
        "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, samesite FROM cookies",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Vec<u8>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, i64>(8)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (host, name, value, enc, path, expires_utc, secure, httponly, samesite) = row?;
        let value = if enc.is_empty() { Some(value) } else { decrypt(&key, &enc, version >= 24) };
        if let Some(value) = value {
            out.push(ChromeCookie { host, name, value, path, expires_utc, secure: secure != 0, httponly: httponly != 0, samesite });
        }
    }
    Ok(out)
}

/// Every cookie of a Firefox or Zen profile's `cookies.sqlite` (not encrypted). Expiry becomes Chromium's time.
pub fn read_firefox_cookies(path: &Path) -> anyhow::Result<Vec<ChromeCookie>> {
    let (_dir, db) = crate::import_more::open_copy(path)?;
    let mut stmt = db.prepare("SELECT host, name, value, path, expiry, isSecure, isHttpOnly, sameSite FROM moz_cookies")?;
    let rows = stmt.query_map([], |r| {
        let expiry: i64 = r.get(4)?;
        // Seconds (newer Firefox: milliseconds) since 1970.
        let secs = if expiry > 100_000_000_000 { expiry / 1000 } else { expiry };
        Ok(ChromeCookie {
            host: r.get(0)?,
            name: r.get(1)?,
            value: r.get(2)?,
            path: r.get(3)?,
            // 0: a session cookie.
            expires_utc: if secs == 0 { 0 } else { (secs + 11_644_473_600) * 1_000_000 },
            secure: r.get::<_, i64>(5)? != 0,
            httponly: r.get::<_, i64>(6)? != 0,
            samesite: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    fn v10(ct: &str) -> Vec<u8> {
        let mut v = b"v10".to_vec();
        v.extend(hex(ct));
        v
    }

    // Made with: python hashlib.pbkdf2_hmac('sha1', b'peanuts', b'saltysalt', 1003, 16) and
    // `openssl enc -aes-128-cbc -K <key> -iv 20202020202020202020202020202020`.
    const KEY: &str = "d9a09d499b4e1b7461f28e67972c6dbd";
    const PLAIN: &str = "7f69b945fd3a6364260c8eab4ad7390c"; // "session=abc123"
    const HASHED: &str = "bfd1db3abcef87f1fa5a40b21d11eaaa9a030da41e8699c59583ed42e94a5d1cc54601b8fe3a475172f3f3822c38bcc5"; // sha256(".example.com") + "tok-42"

    #[test]
    fn key_and_decrypt_known_vector() {
        let key = chrome_key("peanuts");
        assert_eq!(key.to_vec(), hex(KEY));
        assert_eq!(decrypt(&key, &v10(PLAIN), false).as_deref(), Some("session=abc123"));
        assert_eq!(decrypt(&key, &v10(HASHED), true).as_deref(), Some("tok-42"));
        assert_eq!(decrypt(&key, &hex(PLAIN), false), None, "no v10 prefix");
        assert_eq!(decrypt(&chrome_key("wrong"), &v10(PLAIN), false), None);
    }

    #[test]
    fn reads_a_cookies_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Cookies");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE meta (key TEXT, value TEXT); INSERT INTO meta VALUES ('version', '24');
             CREATE TABLE cookies (host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, path TEXT,
               expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, samesite INTEGER);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO cookies VALUES ('.example.com', 'tok', '', ?1, '/', 13400000000000000, 1, 1, 1)",
            [v10(HASHED)],
        )
        .unwrap();
        db.execute("INSERT INTO cookies VALUES ('a.com', 'plain', 'p', x'', '/', 0, 0, 0, -1)", []).unwrap();
        db.execute("INSERT INTO cookies VALUES ('b.com', 'bad', '', x'763130ffff', '/', 0, 0, 0, -1)", []).unwrap();
        drop(db);
        let got = read_chrome_cookies(&path, "peanuts").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].value, "tok-42");
        assert!(got[0].secure && got[0].httponly);
        assert_eq!(got[1].value, "p");
    }

    #[test]
    fn reads_firefox_cookies() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cookies.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE moz_cookies (host TEXT, name TEXT, value TEXT, path TEXT, expiry INTEGER, isSecure INTEGER, isHttpOnly INTEGER, sameSite INTEGER);
             INSERT INTO moz_cookies VALUES ('.a.com', 'sid', 'v1', '/', 1700000000, 1, 1, 1);",
        )
        .unwrap();
        drop(db);
        let got = read_firefox_cookies(&path).unwrap();
        assert_eq!((got[0].value.as_str(), got[0].expires_utc, got[0].samesite), ("v1", 13_344_473_600_000_000, 1));
    }
}
