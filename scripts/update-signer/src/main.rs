//! Signs the release files the in-app updater downloads, and checks those signatures.
//!
//! The format is the one `cargo tauri signer sign` wrote for the Tauri releases, so the updater in an installed Tauri
//! app accepts what the native app's releases ship: a minisign signature (prehashed Ed25519) whose trusted comment is
//! `timestamp:<unix>\tfile:<name>\tversion:<version>`, as text, then base64 as a whole into `<file>.sig`. That base64
//! line is also the `signature` field of `latest.json`. The key is the one Tauri's updater was set up with:
//! `TAURI_SIGNING_PRIVATE_KEY` (the base64 key Tauri's `signer generate` wrote, or a path to it) and
//! `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (empty when it has none). Never print either.
//!
//! ```text
//! dissent-update-signer sign <file> <version>     writes <file>.sig, checked against the app's public key
//! dissent-update-signer verify <file> <version>   checks <file>.sig against the app's public key and version
//! ```

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use base64::Engine as _;

/// The public key every installed app checks updates with (`tauri.conf.json`'s `plugins.updater.pubkey` before).
const PUBLIC_KEY: &str = include_str!("../../../apps/desktop-iced/packaging/updater-key.pub");
/// The untrusted comment Tauri's signer wrote. Nothing checks it.
const UNTRUSTED_COMMENT: &str = "signature from tauri secret key";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["sign", file, version] => {
            let key = secret_key_text()?;
            let password = std::env::var("TAURI_SIGNING_PRIVATE_KEY_PASSWORD").unwrap_or_default();
            let sig = sign_file(Path::new(file), version, &key, password, now_s()?)?;
            let out = sig_path(Path::new(file));
            std::fs::write(&out, &sig).with_context(|| format!("writing {}", out.display()))?;
            check_file(Path::new(file), &sig, version, PUBLIC_KEY)?;
            println!("signed {} ({version})", Path::new(file).display());
            Ok(())
        }
        ["verify", file, version] => {
            let sig = std::fs::read_to_string(sig_path(Path::new(file))).context("reading the .sig")?;
            let comment = check_file(Path::new(file), &sig, version, PUBLIC_KEY)?;
            println!("good signature: {}", comment.replace('\t', " "));
            Ok(())
        }
        _ => bail!("usage: dissent-update-signer sign|verify <file> <version>"),
    }
}

fn now_s() -> Result<u64> {
    Ok(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs())
}

fn sig_path(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".sig");
    PathBuf::from(name)
}

/// The secret key box from `TAURI_SIGNING_PRIVATE_KEY`: the base64 Tauri wrote, or a file holding it.
fn secret_key_text() -> Result<String> {
    let value = std::env::var("TAURI_SIGNING_PRIVATE_KEY").context("TAURI_SIGNING_PRIVATE_KEY is not set")?;
    let value = value.trim();
    let base64 = if Path::new(value).is_file() {
        std::fs::read_to_string(value).context("reading the key file")?.trim().to_owned()
    } else {
        value.to_owned()
    };
    decode_text(&base64).context("TAURI_SIGNING_PRIVATE_KEY is not base64 of a minisign secret key")
}

fn decode_text(base64: &str) -> Result<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64.trim())?;
    Ok(String::from_utf8(bytes)?)
}

/// The base64 `.sig` text for `file`, signed for `version` at `timestamp`. The password is always passed (empty for
/// none), so minisign never asks for one on a terminal.
fn sign_file(file: &Path, version: &str, key_text: &str, password: String, timestamp: u64) -> Result<String> {
    let secret = minisign::SecretKeyBox::from_string(key_text)
        .and_then(|b| b.into_secret_key(Some(password)))
        .map_err(|e| anyhow::anyhow!("the signing key does not open: {e}"))?;
    let name = file.file_name().context("no file name")?.to_string_lossy();
    let trusted = format!("timestamp:{timestamp}\tfile:{name}\tversion:{version}");
    let data = std::fs::File::open(file).with_context(|| format!("opening {}", file.display()))?;
    let public = minisign::PublicKey::from_secret_key(&secret).map_err(|e| anyhow::anyhow!("{e}"))?;
    let signature = minisign::sign(Some(&public), &secret, std::io::BufReader::new(data), Some(&trusted), Some(UNTRUSTED_COMMENT))
        .map_err(|e| anyhow::anyhow!("signing failed: {e}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(signature.to_string()))
}

/// Checks `sig` (the `.sig` text) for `file` the way the updaters do: the signature and its trusted comment against
/// `public_key` (base64 of the public key box), then the signed version against `version`. Returns the trusted comment.
fn check_file(file: &Path, sig: &str, version: &str, public_key: &str) -> Result<String> {
    let key = minisign_verify::PublicKey::decode(&decode_text(public_key)?).context("the public key does not decode")?;
    let signature = minisign_verify::Signature::decode(&decode_text(sig)?).context("the signature does not decode")?;
    let mut verifier = key.verify_stream(&signature).context("the signature is not from this key")?;
    let mut data = std::fs::File::open(file).with_context(|| format!("opening {}", file.display()))?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = data.read(&mut buf)?;
        if n == 0 {
            break;
        }
        verifier.update(&buf[..n]);
    }
    verifier.finalize().context("the signature does not match the file")?;
    let comment = signature.trusted_comment().to_owned();
    let signed = comment.split('\t').find_map(|f| f.strip_prefix("version:"));
    ensure!(signed == Some(version), "signed for version {signed:?}, expected {version}");
    Ok(comment)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key made the way Tauri's `signer generate` makes one: scrypt-encrypted even with an empty password (the
    /// release key is one). minisign 0.7 skipped decryption for an empty password and refused such a key.
    fn test_key(password: &str) -> (String, String) {
        let pair = minisign::KeyPair::generate_encrypted_keypair(minisign::KeyAlgorithm::Ed25519, Some(password.to_owned())).unwrap();
        assert!(pair.sk.is_encrypted(), "encrypted even with an empty password");
        let secret = pair.sk.to_box(None).unwrap().to_string();
        let public = base64::engine::general_purpose::STANDARD.encode(pair.pk.to_box().unwrap().to_string());
        (secret, public)
    }

    fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dissent-signer-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn the_app_key_decodes() {
        let key = minisign_verify::PublicKey::decode(&decode_text(PUBLIC_KEY).unwrap()).unwrap();
        assert_eq!(key.untrusted_comment(), Some("untrusted comment: minisign public key: 1143864CD86AC8D1"));
    }

    #[test]
    fn a_signature_checks_out_with_its_version_only() {
        let (secret, public) = test_key("pw");
        let file = temp_file("Dissent_0.2.0_x64-setup.exe", b"MZ an installer");
        let sig = sign_file(&file, "0.2.0", &secret, "pw".into(), 1_800_000_000).unwrap();
        let comment = check_file(&file, &sig, "0.2.0", &public).unwrap();
        assert_eq!(comment, "timestamp:1800000000\tfile:Dissent_0.2.0_x64-setup.exe\tversion:0.2.0");
        assert!(check_file(&file, &sig, "0.2.1", &public).is_err(), "another version");
        assert!(check_file(&file, &sig, "0.2.0", PUBLIC_KEY).is_err(), "another key");
        std::fs::write(&file, b"MZ another installer").unwrap();
        assert!(check_file(&file, &sig, "0.2.0", &public).is_err(), "changed bytes");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_wrong_password_and_an_empty_one() {
        let (secret, _) = test_key("pw");
        let file = temp_file("a.AppImage", b"\x7fELF");
        assert!(sign_file(&file, "0.2.0", &secret, "nope".into(), 1).is_err());
        let (secret, public) = test_key("");
        let sig = sign_file(&file, "0.2.0", &secret, String::new(), 1).unwrap();
        check_file(&file, &sig, "0.2.0", &public).unwrap();
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    /// A real `.sig` from the v0.1.41 release, which the Tauri CLI signed: the same text this tool writes.
    #[test]
    fn a_tauri_signature_reads_the_same_way() {
        let sig = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUUnlHcllUSVpERWU5R1gvMjI2OFFCNVk1MFUrZHhOVmRBNW9sOHhSdE9DeVNZU3lvUW9SQzJhQVZlVVlWR2FGNDNoTXg2Kys1azU3L3ZZLzhvM3I4SytOT2JUVW82eHdZPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk0NzQ4MDI5CWZpbGU6RGlzc2VudF8wLjEuNDFfeDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuMS40MQpLNHVCNURTOVQxd3hrTmxxbTM1dUxDbkY0elcxdHA0UUIrcmFob1hLd2NvVFVmZ25kbXVxc3l4bmdXQjVJMVQ3clNwMUNxWjhpRXY2SlAyMHF6SStDZz09Cg==";
        let signature = minisign_verify::Signature::decode(&decode_text(sig).unwrap()).unwrap();
        assert_eq!(signature.trusted_comment(), "timestamp:1794748029\tfile:Dissent_0.1.41_x64-setup.exe\tversion:0.1.41");
        assert_eq!(signature.untrusted_comment(), format!("untrusted comment: {UNTRUSTED_COMMENT}"));
        let key = minisign_verify::PublicKey::decode(&decode_text(PUBLIC_KEY).unwrap()).unwrap();
        assert!(key.verify_stream(&signature).is_ok(), "signed by the app's key");
    }
}
