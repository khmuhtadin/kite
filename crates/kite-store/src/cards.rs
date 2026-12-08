//! Payment cards in the vault: `vault_cards(id, name, brand, last4, exp_month, exp_year, secret_enc, created,
//! last_used)`. The number, the CVC and the name on the card are sealed together (like a password, see vault.rs);
//! the rest is what approval cards and the agent may see.
use anyhow::{bail, Context};
use rusqlite::{params, OptionalExtension};

use crate::vault::{open, seal, VaultKey};
use crate::{now, Store};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS vault_cards (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    brand TEXT NOT NULL,
    last4 TEXT NOT NULL,
    exp_month INTEGER NOT NULL,
    exp_year INTEGER NOT NULL,
    secret_enc BLOB NOT NULL,
    created INTEGER NOT NULL,
    last_used INTEGER NOT NULL DEFAULT 0
);
";

/// What may be shown: no number, no CVC.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub id: i64,
    pub name: String,
    pub brand: String,
    pub last4: String,
    pub exp_month: u32,
    /// Four digits.
    pub exp_year: u32,
    pub last_used: i64,
}

impl Card {
    /// "Visa •••• 4242".
    pub fn label(&self) -> String {
        format!("{} •••• {}", self.brand, self.last4)
    }
    /// "12/26".
    pub fn expires(&self) -> String {
        format!("{:02}/{:02}", self.exp_month, self.exp_year % 100)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardSecret {
    pub number: String,
    pub cvc: String,
    pub holder: String,
}

/// A new card as typed in Kite's card form, checked.
pub struct NewCard {
    pub name: String,
    pub holder: String,
    pub number: String,
    pub exp_month: u32,
    pub exp_year: u32,
    pub cvc: String,
}

/// Check what was typed: the number (spaces and dashes dropped, Luhn), "MM/YY" or "MM/YYYY", a CVC of 3 or 4 digits.
/// Errors say which field is wrong, never its value.
pub fn parse_card(name: &str, holder: &str, number: &str, expiry: &str, cvc: &str) -> anyhow::Result<NewCard> {
    let number: String = number.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    if !(12..=19).contains(&number.len()) || !number.chars().all(|c| c.is_ascii_digit()) || !luhn(&number) {
        bail!("the card number is not valid");
    }
    let (m, y) = expiry.trim().split_once('/').context("the expiry date should look like MM/YY")?;
    let exp_month: u32 = m.trim().parse().ok().filter(|m| (1..=12).contains(m)).context("the expiry month is not valid")?;
    let mut exp_year: u32 = y.trim().parse().context("the expiry year is not valid")?;
    if exp_year < 100 {
        exp_year += 2000;
    }
    let cvc = cvc.trim().to_string();
    if !(3..=4).contains(&cvc.len()) || !cvc.chars().all(|c| c.is_ascii_digit()) {
        bail!("the security code (CVC) is not valid");
    }
    let brand = brand(&number);
    let name = match name.trim() {
        "" => format!("{brand} •••• {}", &number[number.len() - 4..]),
        n => n.to_string(),
    };
    Ok(NewCard { name, holder: holder.trim().to_string(), number, exp_month, exp_year, cvc })
}

fn luhn(number: &str) -> bool {
    let sum: u32 = number
        .chars()
        .rev()
        .enumerate()
        .map(|(i, c)| {
            let d = c.to_digit(10).unwrap_or(0);
            if i % 2 == 1 {
                if d * 2 > 9 { d * 2 - 9 } else { d * 2 }
            } else {
                d
            }
        })
        .sum();
    sum % 10 == 0
}

pub fn brand(number: &str) -> &'static str {
    let n2: u32 = number.get(..2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let n4: u32 = number.get(..4).and_then(|s| s.parse().ok()).unwrap_or(0);
    if number.starts_with('4') {
        "Visa"
    } else if (51..=55).contains(&n2) || (2221..=2720).contains(&n4) {
        "Mastercard"
    } else if n2 == 34 || n2 == 37 {
        "Amex"
    } else if (3528..=3589).contains(&n4) {
        "JCB"
    } else {
        "Card"
    }
}

const AAD: &str = "kite-card";
const COLUMNS: &str = "id, name, brand, last4, exp_month, exp_year, last_used";

fn card(r: &rusqlite::Row) -> rusqlite::Result<Card> {
    Ok(Card { id: r.get(0)?, name: r.get(1)?, brand: r.get(2)?, last4: r.get(3)?, exp_month: r.get(4)?, exp_year: r.get(5)?, last_used: r.get(6)? })
}

impl Store {
    pub fn card_add(&self, key: &VaultKey, c: &NewCard) -> anyhow::Result<i64> {
        let secret = serde_json::json!({"number": c.number, "cvc": c.cvc, "holder": c.holder}).to_string();
        self.conn.execute(
            "INSERT INTO vault_cards (name, brand, last4, exp_month, exp_year, secret_enc, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![c.name, brand(&c.number), &c.number[c.number.len() - 4..], c.exp_month, c.exp_year, seal(key, AAD, &secret), now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Every card, the most recently used first.
    pub fn cards(&self) -> anyhow::Result<Vec<Card>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {COLUMNS} FROM vault_cards ORDER BY last_used DESC, id DESC"))?;
        let rows = stmt.query_map([], card)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn card(&self, id: i64) -> anyhow::Result<Option<Card>> {
        Ok(self.conn.query_row(&format!("SELECT {COLUMNS} FROM vault_cards WHERE id = ?1"), [id], card).optional()?)
    }

    pub fn card_secret(&self, key: &VaultKey, id: i64) -> anyhow::Result<CardSecret> {
        let blob: Vec<u8> = self.conn.query_row("SELECT secret_enc FROM vault_cards WHERE id = ?1", [id], |r| r.get(0))?;
        let v: serde_json::Value = serde_json::from_str(&open(key, AAD, &blob)?)?;
        let f = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Ok(CardSecret { number: f("number"), cvc: f("cvc"), holder: f("holder") })
    }

    pub fn card_used(&self, id: i64) -> anyhow::Result<()> {
        self.conn.execute("UPDATE vault_cards SET last_used = ?2 WHERE id = ?1", params![id, now()])?;
        Ok(())
    }

    pub fn card_delete(&self, id: i64) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM vault_cards WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_checked_sealed_and_listed_without_secrets() {
        assert!(parse_card("", "", "4242 4242 4242 4241", "12/26", "123").is_err(), "Luhn");
        assert!(parse_card("", "", "4242 4242 4242 4242", "13/26", "123").is_err());
        assert!(parse_card("", "", "4242 4242 4242 4242", "12/26", "12").is_err());
        let c = parse_card("", "Ann Lee", "4242-4242-4242-4242", "12/26", "123").unwrap();
        assert_eq!((c.name.as_str(), c.number.as_str(), c.exp_year), ("Visa •••• 4242", "4242424242424242", 2026));

        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("kite.db")).unwrap();
        let key = VaultKey([7; 32]);
        let id = s.card_add(&key, &parse_card("Work card", "Ann Lee", "5555 5555 5555 4444", "1/2030", "999").unwrap()).unwrap();
        let card = s.card(id).unwrap().unwrap();
        assert_eq!((card.label(), card.expires(), card.name.as_str()), ("Mastercard •••• 4444".to_string(), "01/30".to_string(), "Work card"));
        assert_eq!(s.card_secret(&key, id).unwrap(), CardSecret { number: "5555555555554444".into(), cvc: "999".into(), holder: "Ann Lee".into() });
        assert!(s.card_secret(&VaultKey([8; 32]), id).is_err());
        let raw: Vec<u8> = s.conn.query_row("SELECT secret_enc FROM vault_cards", [], |r| r.get(0)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("5555"));
        assert_eq!(s.cards().unwrap().len(), 1);
        s.card_delete(id).unwrap();
        assert!(s.cards().unwrap().is_empty());
    }
}
