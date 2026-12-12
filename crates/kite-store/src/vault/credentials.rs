//! Secure input has no wildcard logins, notes, import/export, arbitrary labels or OTP kind.
//! Metadata is deliberately non-secret. The app authorizes a specific immutable
//! item and revision; a trusted consumer gets a short-lived borrow, not a getter.
use super::{aead, VaultKey};
use crate::Store;
use anyhow::{ensure, Context};
use ring::aead::{Aad, Nonce, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{params, OptionalExtension};
use zeroize::{Zeroize, Zeroizing};

/// Derive an origin from the *live browser URL*. Never infer a scheme, support
/// wildcards, accept userinfo, or normalize ambiguous authority spellings.
pub fn credential_origin(raw: &str) -> Option<String> {
    if raw.contains('\\') || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    let (scheme, rest) = raw.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if url.scheme() != "https" || authority.contains(['*', '@', '%']) || url.port() == Some(0) {
        return None;
    }
    let origin = url.origin().ascii_serialization();
    let host = origin.strip_prefix("https://")?;
    if !authority.eq_ignore_ascii_case(host) && !(url.port().is_none() && authority.strip_suffix(":443")?.eq_ignore_ascii_case(host)) {
        return None;
    }
    Some(origin)
}

/// No Display, Debug, Serialize, or Clone; this key is distinct from the legacy vault key.
pub struct CredentialKey {
    key: VaultKey,
}

impl CredentialKey {
    pub fn new() -> anyhow::Result<Self> {
        let mut key = Self { key: VaultKey([0; 32]) };
        random(&mut key.key.0)?;
        Ok(key)
    }

    pub fn from_keychain(bytes: Vec<u8>) -> anyhow::Result<Self> {
        let bytes = Zeroizing::new(bytes);
        let key = bytes.as_slice().try_into().ok().context("invalid secure vault key")?;
        Ok(Self { key: VaultKey(key) })
    }

    /// Only for creating the macOS Keychain item.
    pub fn keychain_bytes(&self) -> &[u8] {
        &self.key.0
    }
}

impl Drop for CredentialKey {
    fn drop(&mut self) {
        self.key.0.zeroize();
    }
}

fn random(bytes: &mut [u8]) -> anyhow::Result<()> {
    SystemRandom::new().fill(bytes).map_err(|_| anyhow::anyhow!("secure random unavailable"))
}

pub fn new_identity() -> anyhow::Result<String> {
    let mut bytes = [0; 16];
    random(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialKind {
    Password,
    ApiKey,
}

impl CredentialKind {
    fn tag(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::ApiKey => "api_key",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    pub id: String,
    pub version: i64,
    pub profile: String,
    generation: String,
    pub origin: String,
    pub kind: CredentialKind,
    pub label: String,
}

fn check_scope(profile: &str, generation: &str, origin: &str) -> anyhow::Result<()> {
    ensure!(
        !profile.is_empty() && profile.len() <= 128 && profile.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "invalid credential profile"
    );
    ensure!(valid_id(generation), "invalid credential generation");
    ensure!(credential_origin(origin).as_deref() == Some(origin), "expected a canonical HTTPS origin");
    Ok(())
}

impl Credential {
    fn checked(
        id: String,
        version: i64,
        profile: String,
        generation: String,
        origin: String,
        kind: CredentialKind,
    ) -> anyhow::Result<Self> {
        check_scope(&profile, &generation, &origin)?;
        ensure!(valid_id(&id) && version > 0, "invalid credential metadata");
        let name = match kind {
            CredentialKind::Password => "Password",
            CredentialKind::ApiKey => "API key",
        };
        // This suffix is random identity, never derived from a secret.
        let label = format!("{name} {}", id[..10].to_ascii_uppercase());
        Ok(Self { id, version, profile, generation, origin, kind, label })
    }

    pub fn belongs_to(&self, generation: &str) -> bool {
        self.generation == generation
    }

    fn aad(&self) -> anyhow::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&(
            "kite-credential-v1",
            &self.id,
            self.version,
            &self.profile,
            &self.generation,
            &self.origin,
            self.kind.tag(),
        ))?)
    }

    fn seal(&self, key: &CredentialKey, value: &str) -> anyhow::Result<Vec<u8>> {
        ensure!(!value.trim().is_empty() && value.len() <= 4096 && !value.chars().any(char::is_control), "invalid secure value");
        // A common numeric one-time code must not become a durable password.
        ensure!(!(4..=10).contains(&value.trim().len()) || !value.trim().bytes().all(|b| b.is_ascii_digit()), "codes cannot be saved");
        let mut nonce = [0; NONCE_LEN];
        random(&mut nonce)?;
        let mut data = Zeroizing::new(Vec::with_capacity(value.len() + AES_256_GCM.tag_len()));
        data.extend_from_slice(value.as_bytes());
        aead(&key.key)
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(self.aad()?), &mut *data)
            .map_err(|_| anyhow::anyhow!("secure vault encryption failed"))?;
        let mut sealed = nonce.to_vec();
        sealed.extend_from_slice(&data);
        Ok(sealed)
    }
}

// Keep the store lock out of platform auth and out of the native insertion
// callback. Only ciphertext crosses the lock boundary.
pub struct SealedCredential {
    item: Credential,
    data: Vec<u8>,
}

impl SealedCredential {
    pub fn use_once(self, key: &CredentialKey, consume: impl FnOnce(&str) -> anyhow::Result<()>) -> anyhow::Result<()> {
        let mut data = Zeroizing::new(self.data);
        ensure!(data.len() > NONCE_LEN + AES_256_GCM.tag_len(), "incomplete secure value");
        let (nonce, blob) = data.split_at_mut(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| anyhow::anyhow!("invalid secure value"))?;
        let plain = aead(&key.key)
            .open_in_place(nonce, Aad::from(self.item.aad()?), blob)
            .map_err(|_| anyhow::anyhow!("secure value unavailable"))?;
        let text = std::str::from_utf8(plain).ok().context("invalid secure value")?;
        consume(text).map_err(|_| anyhow::anyhow!("secure action did not complete"))
    }
}

impl Store {
    pub fn credential_add(
        &self,
        key: &CredentialKey,
        profile: &str,
        generation: &str,
        origin: &str,
        kind: CredentialKind,
        value: &str,
    ) -> anyhow::Result<Credential> {
        let item = Credential::checked(new_identity()?, 1, profile.into(), generation.into(), origin.into(), kind)?;
        let blob = item.seal(key, value)?;
        self.conn.execute(
            "INSERT INTO secure_credentials (id, version, profile, generation, origin, kind, secret_enc)
            VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6)",
            params![item.id, profile, generation, origin, kind.tag(), blob],
        )?;
        Ok(item)
    }

    /// Exact context for use. Only native Settings may request an inventory (None).
    pub fn credentials(&self, scope: Option<(&str, &str, &str, CredentialKind)>) -> anyhow::Result<Vec<Credential>> {
        let mut sql = String::from("SELECT id, version, profile, generation, origin, kind FROM secure_credentials");
        if scope.is_some() {
            sql.push_str(" WHERE profile=?1 AND generation=?2 AND origin=?3 AND kind=?4");
        }
        sql.push_str(" ORDER BY profile, origin, kind, id");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = if let Some((profile, generation, origin, kind)) = scope {
            check_scope(profile, generation, origin)?;
            stmt.query(params![profile, generation, origin, kind.tag()])?
        } else {
            stmt.query([])?
        };
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let kind = match r.get::<_, String>(5)?.as_str() {
                "password" => CredentialKind::Password,
                "api_key" => CredentialKind::ApiKey,
                _ => anyhow::bail!("invalid secure kind"),
            };
            out.push(Credential::checked(r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, kind)?);
        }
        Ok(out)
    }

    pub fn credential_sealed(&self, item: &Credential) -> anyhow::Result<SealedCredential> {
        let data = self
            .conn
            .query_row(
                "SELECT secret_enc FROM secure_credentials WHERE id=?1 AND version=?2
            AND profile=?3 AND generation=?4 AND origin=?5 AND kind=?6",
                params![item.id, item.version, item.profile, item.generation, item.origin, item.kind.tag()],
                |r| r.get(0),
            )
            .optional()?
            .context("secure item changed; choose again")?;
        Ok(SealedCredential { item: item.clone(), data })
    }

    pub fn credential_replace(&self, key: &CredentialKey, item: &Credential, value: &str) -> anyhow::Result<Credential> {
        let mut next = item.clone();
        next.version = item.version.checked_add(1).context("cannot rotate this item")?;
        let blob = next.seal(key, value)?;
        let count = self.conn.execute(
            "UPDATE secure_credentials SET secret_enc=?7, version=version+1
            WHERE id=?1 AND version=?2 AND profile=?3 AND generation=?4 AND origin=?5 AND kind=?6",
            params![item.id, item.version, item.profile, item.generation, item.origin, item.kind.tag(), blob],
        )?;
        ensure!(count == 1, "secure item changed; choose again");
        Ok(next)
    }

    pub fn credential_delete(&self, item: &Credential) -> anyhow::Result<()> {
        let count = self.conn.execute(
            "DELETE FROM secure_credentials
            WHERE id=?1 AND version=?2 AND profile=?3 AND generation=?4 AND origin=?5 AND kind=?6",
            params![item.id, item.version, item.profile, item.generation, item.origin, item.kind.tag()],
        )?;
        ensure!(count == 1, "secure item changed; choose again");
        Ok(())
    }
}
