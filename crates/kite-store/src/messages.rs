//! Codes from text messages: the recent incoming messages in macOS Messages (`~/Library/Messages/chat.db`, iPhone
//! SMS forwarded to the Mac) that hold a one-time code. Read-only; Kite needs Full Disk Access to open the file.
use std::path::Path;

use anyhow::Context;
use rusqlite::{Connection, OpenFlags};

/// Messages stores dates as nanoseconds since 2001-01-01.
const APPLE_EPOCH: i64 = 978_307_200;

#[derive(Debug, Clone, PartialEq)]
pub struct CodeMessage {
    /// Unix seconds.
    pub at: i64,
    pub from: String,
    pub text: String,
}

/// Incoming messages since `since` (unix seconds), newest first, that hold a code of 4 to 8 digits.
pub fn recent_codes(db: &Path, since: i64) -> anyhow::Result<Vec<CodeMessage>> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("could not open {} (Kite needs Full Disk Access in System Settings › Privacy & Security)", db.display()))?;
    let mut stmt = conn.prepare(
        "SELECT m.date, COALESCE(h.id, ''), m.text, m.attributedBody FROM message m LEFT JOIN handle h ON h.ROWID = m.handle_id
         WHERE m.is_from_me = 0 AND m.date > ?1 ORDER BY m.date DESC LIMIT 30",
    )?;
    let rows = stmt.query_map([(since - APPLE_EPOCH) * 1_000_000_000], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<Vec<u8>>>(3)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (date, from, text, body) = row?;
        let Some(text) = text.filter(|t| !t.is_empty()).or_else(|| body.as_deref().and_then(body_text)) else { continue };
        if has_code(&text) {
            out.push(CodeMessage { at: date / 1_000_000_000 + APPLE_EPOCH, from, text });
        }
    }
    Ok(out)
}

/// The text in an `attributedBody` (an NSAttributedString archived as a typedstream): the bytes after
/// "NSString", a 5-byte header and a length (one byte, or 0x81 and two bytes little-endian).
fn body_text(blob: &[u8]) -> Option<String> {
    let at = blob.windows(8).position(|w| w == b"NSString")? + 8 + 5;
    let (len, start) = match *blob.get(at)? {
        0x81 => (u16::from_le_bytes([*blob.get(at + 1)?, *blob.get(at + 2)?]) as usize, at + 3),
        n => (n as usize, at + 1),
    };
    String::from_utf8(blob.get(start..start + len)?.to_vec()).ok()
}

/// Whether `text` has a run of 4 to 8 digits.
fn has_code(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit()).any(|run| (4..=8).contains(&run.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> Vec<u8> {
        let mut b = b"\x04\x0bstreamtyped\x81\xe8\x03\x84\x01@\x84\x84\x84\x12NSAttributedString\x00\x84\x84\x08NSObject\x00\x85\x92\x84\x84\x84\x08NSString".to_vec();
        b.extend_from_slice(b"\x01\x94\x84\x01+");
        if text.len() < 0x80 {
            b.push(text.len() as u8);
        } else {
            b.push(0x81);
            b.extend_from_slice(&(text.len() as u16).to_le_bytes());
        }
        b.extend_from_slice(text.as_bytes());
        b.extend_from_slice(b"\x86\x84\x02iI");
        b
    }

    #[test]
    fn reads_text_and_archived_bodies_with_codes_only() {
        let dir = std::env::temp_dir().join(format!("kite-messages-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("chat.db");
        let _ = std::fs::remove_file(&db);
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE handle (ROWID INTEGER PRIMARY KEY, id TEXT);
             CREATE TABLE message (ROWID INTEGER PRIMARY KEY, handle_id INTEGER, date INTEGER, is_from_me INTEGER, text TEXT, attributedBody BLOB);
             INSERT INTO handle VALUES (1, 'Oracle');",
        )
        .unwrap();
        let ns = |unix: i64| (unix - APPLE_EPOCH) * 1_000_000_000;
        let long = format!("Your code is 845120. {}", "x".repeat(200));
        let add = |date: i64, me: i64, text: Option<&str>, b: Option<Vec<u8>>| {
            conn.execute("INSERT INTO message (handle_id, date, is_from_me, text, attributedBody) VALUES (1, ?1, ?2, ?3, ?4)", rusqlite::params![date, me, text, b])
                .unwrap();
        };
        add(ns(2_000_000_100), 0, Some("OTP 4417 for your login"), None);
        add(ns(2_000_000_200), 0, None, Some(body(&long)));
        add(ns(2_000_000_300), 0, Some("see you at 5"), None);
        add(ns(2_000_000_400), 1, Some("my pin 9999"), None);
        add(ns(1_000_000_000), 0, Some("old 123456"), None);
        let got = recent_codes(&db, 2_000_000_000).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], CodeMessage { at: 2_000_000_200, from: "Oracle".into(), text: long });
        assert_eq!(got[1].text, "OTP 4417 for your login");
    }
}
