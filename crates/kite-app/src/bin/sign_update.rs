//! The release key for updates (update.rs), used by scripts/release.sh:
//!   sign-update keygen <key file>                    make a key, print its public half (base64)
//!   sign-update public <key file>                    print the public half
//!   sign-update sign <key file> <version> <sha256>   print the signature (base64) of "<version>\n<sha256>"
use base64::Engine as _;
use ring::signature::{Ed25519KeyPair, KeyPair};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let b64 = base64::engine::general_purpose::STANDARD;
    let key = |path: &str| -> anyhow::Result<Ed25519KeyPair> {
        Ed25519KeyPair::from_pkcs8(&std::fs::read(path)?).map_err(|e| anyhow::anyhow!("{path} is not a release key: {e}"))
    };
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keygen", path] => {
            anyhow::ensure!(!std::path::Path::new(path).exists(), "{path} exists already");
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).map_err(|e| anyhow::anyhow!("{e}"))?;
            std::fs::write(path, pkcs8.as_ref())?;
            println!("{}", b64.encode(key(path)?.public_key().as_ref()));
        }
        ["public", path] => println!("{}", b64.encode(key(path)?.public_key().as_ref())),
        ["sign", path, version, sha256] => println!("{}", b64.encode(key(path)?.sign(format!("{version}\n{sha256}").as_bytes()).as_ref())),
        _ => anyhow::bail!("usage: sign-update keygen|public <key file> | sign <key file> <version> <sha256>"),
    }
    Ok(())
}
