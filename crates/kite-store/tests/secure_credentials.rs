//! Portable, synthetic fixtures: no Keychain, CommonCrypto or browser needed.
use kite_store::{vault::credentials::*, Store};

const SITE: &str = "https://login.example";
const VALUE: &str = "synthetic-native-value";
const KIND: CredentialKind = CredentialKind::Password;

fn store() -> Store {
    Store::open(std::path::Path::new(":memory:")).unwrap()
}

#[test]
fn https_origin_is_exact_and_never_guessed() {
    assert_eq!(credential_origin("HTTPS://Login.Example:443/signin?test#part").as_deref(), Some(SITE));
    assert_eq!(credential_origin("https://[::1]:8042/login").as_deref(), Some("https://[::1]:8042"));
    for raw in [
        "https://*.example",
        "http://login.example",
        "https://login.example:0",
        "https://login.example@other.example",
        "https://@other.example",
        "https://other.example\\@login.example",
        "https://login.example\n",
        "https:/login.example",
        "https:login.example/a://login.example",
        "login.example",
        "data:text/plain,fixture",
        "https://%6cogin.example",
        "https://127.1",
        "https://login.example:bad",
    ] {
        assert!(credential_origin(raw).is_none(), "unexpected credential origin");
    }
}

#[test]
fn persisted_items_are_separate_from_exportable_logins_and_profile_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kite.db");
    let key = CredentialKey::new().unwrap();
    let epoch = new_identity().unwrap();
    let s = Store::open(&path).unwrap();
    s.vault_add(&kite_store::vault::new_key(), SITE, "test", "old fixture", "").unwrap();
    let p = s.credential_add(&key, "work", &epoch, SITE, KIND, VALUE).unwrap();
    let a = s.credential_add(&key, "work", &epoch, SITE, CredentialKind::ApiKey, VALUE).unwrap();
    assert_ne!(p.id, a.id);
    assert_eq!(s.vault_entries().unwrap().len(), 1);
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.credentials(Some(("work", &epoch, SITE, KIND))).unwrap(), std::slice::from_ref(&p));
    assert_eq!(s.credentials(Some(("work", &epoch, SITE, CredentialKind::ApiKey))).unwrap(), [a]);
    for (name, generation, site) in [
        ("other", epoch.clone(), SITE),
        ("work", new_identity().unwrap(), SITE),
        ("work", epoch.clone(), "https://login.example:444"),
        ("work", epoch.clone(), "https://sub.login.example"),
    ] {
        assert!(s.credentials(Some((name, &generation, site, KIND))).unwrap().is_empty());
    }
    assert!(!format!("{:?}", s.credentials(None).unwrap()).contains(VALUE));
    let data = s.credential_sealed(&p).unwrap();
    data.use_once(&key, |v| {
        assert!(v == VALUE);
        Ok(())
    })
    .unwrap();
    let err = s.credential_sealed(&p).unwrap().use_once(&key, |v| anyhow::bail!("{v}")).unwrap_err();
    assert!(!format!("{err:#}").contains(VALUE), "consumer errors must not escape");
    drop(s);
    assert!(!std::fs::read(path).unwrap().windows(VALUE.len()).any(|b| b == VALUE.as_bytes()));
}

#[test]
fn ciphertext_authenticates_every_identity_and_rejects_stale_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fixture.db");
    let s = Store::open(&path).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let k = CredentialKey::new().unwrap();
    let epoch = new_identity().unwrap();
    let p = s.credential_add(&k, "work", &epoch, SITE, KIND, VALUE).unwrap();
    let sealed = || db.query_row("SELECT secret_enc FROM secure_credentials", [], |r| r.get::<_, Vec<u8>>(0)).unwrap();
    let first = sealed();
    let reject = |key: &CredentialKey| {
        let current = s.credentials(None).unwrap().pop().unwrap();
        let blob = s.credential_sealed(&current).unwrap();
        assert!(blob.use_once(key, |_| panic!("unexpected release")).is_err());
    };
    reject(&CredentialKey::new().unwrap());
    let mut broken = first.clone();
    broken[12] ^= 1;
    db.execute("UPDATE secure_credentials SET secret_enc=?1", [&broken]).unwrap();
    reject(&k);
    db.execute("UPDATE secure_credentials SET secret_enc=?1", [&first]).unwrap();
    for change in [
        "profile='home'",
        "generation='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'",
        "id='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'",
        "origin='https://other.example'",
        "kind='api_key'",
        "version=2",
    ] {
        db.execute_batch(&format!("BEGIN; UPDATE secure_credentials SET {change}; COMMIT;")).unwrap();
        assert!(s.credential_sealed(&p).is_err());
        reject(&k);
        db.execute(
            "UPDATE secure_credentials SET id=?1, version=1, profile='work', generation=?2, origin=?3, kind='password'",
            rusqlite::params![p.id, epoch, SITE],
        )
        .unwrap();
    }
    let next = s.credential_replace(&k, &p, "next fixture").unwrap();
    assert_ne!(&first[..12], &sealed()[..12], "fresh nonce on rotation");
    assert_eq!(next.id, p.id);
    assert_eq!(next.version, 2);
    assert!(s.credential_replace(&k, &p, "stale fixture").is_err());
    assert!(s.credential_delete(&p).is_err());
    assert!(s.credential_sealed(&p).is_err());
    s.credential_sealed(&next)
        .unwrap()
        .use_once(&k, |v| {
            assert!(v == "next fixture");
            Ok(())
        })
        .unwrap();
    s.credential_delete(&next).unwrap();
    let recreated = s.credential_add(&k, "work", &epoch, SITE, KIND, VALUE).unwrap();
    assert_ne!(p.id, recreated.id);
    assert!(s.credential_sealed(&p).is_err());
    assert!(s.credential_sealed(&next).is_err());
}

#[test]
fn invalid_inputs_are_not_persisted() {
    let s = store();
    let key = CredentialKey::new().unwrap();
    let epoch = new_identity().unwrap();
    for bad in ["", " ", "000000", "line\nbreak", &"x".repeat(4097)] {
        assert!(s.credential_add(&key, "work", &epoch, SITE, KIND, bad).is_err());
    }
    for bad in ["http://login.example", "https://*.example", "https://login.example/path", "https://login.example?x"] {
        assert!(s.credential_add(&key, "work", &epoch, bad, KIND, VALUE).is_err());
    }
    assert!(s.credential_add(&key, " ", &epoch, SITE, KIND, VALUE).is_err());
    assert!(s.credential_add(&key, "work", "bad", SITE, KIND, VALUE).is_err());
    assert!(CredentialKey::from_keychain(vec![]).is_err());
    assert!(s.credentials(None).unwrap().is_empty());
}
