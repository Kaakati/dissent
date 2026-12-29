//! Checks a downloaded update against the release signing key: the minisign key Tauri's updater was set up with
//! (`packaging/updater-key.pub`, `tauri.conf.json`'s `plugins.updater.pubkey` before), so one key signs for old Tauri
//! installs and for this app. `scripts/update-signer` makes the signatures.
//!
//! Stricter than Tauri's updater: the signature must be prehashed (what minisign and the signer write) and its trusted
//! comment must name the version the feed announced, so an older signed file cannot be passed off as a new release.

use std::io::Read;
use std::path::Path;

use base64::Engine as _;

/// The release signing key, base64 of the minisign public key box.
pub const PUBLIC_KEY: &str = include_str!("../../../packaging/updater-key.pub");

/// Checks `file` against `signature` (the feed's base64 `.sig` text) and `public_key` (base64 of a key box), and that
/// it was signed for `version`.
pub fn check_file(file: &Path, signature: &str, version: &str, public_key: &str) -> Result<(), String> {
    let key = minisign_verify::PublicKey::decode(&decode(public_key)?).map_err(|e| format!("The signing key is not valid: {e}"))?;
    let signature = minisign_verify::Signature::decode(&decode(signature)?).map_err(|e| format!("The update's signature is not valid: {e}"))?;
    let mut verifier = key.verify_stream(&signature).map_err(|_| "The update is not signed with Dissent's release key.".to_owned())?;
    let mut data = std::fs::File::open(file).map_err(|e| format!("Could not read the download: {e}"))?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = data.read(&mut buf).map_err(|e| format!("Could not read the download: {e}"))?;
        if n == 0 {
            break;
        }
        verifier.update(&buf[..n]);
    }
    verifier.finalize().map_err(|_| "The download does not match its signature.".to_owned())?;
    // Only now is the trusted comment known to come from the key: the check above covers it.
    let signed = signature.trusted_comment().split('\t').find_map(|f| f.strip_prefix("version:"));
    let same = |a: &str, b: &str| a.trim_start_matches('v') == b.trim_start_matches('v');
    match signed {
        Some(signed) if same(signed, version) => Ok(()),
        Some(signed) => Err(format!("The download was signed for version {signed}, not {version}.")),
        None => Err("The update's signature names no version.".into()),
    }
}

fn decode(base64: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64.trim()).map_err(|_| "A signature or key is not base64".to_owned())?;
    String::from_utf8(bytes).map_err(|_| "A signature or key is not text".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test key (not the release key) and two signatures `scripts/update-signer` made with it, for a 10-byte file
    /// holding `test bytes`, the first for version 0.2.0 and the second for 0.1.9.
    const TEST_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDRBRERDREJGNkU4RTEzMkMKUldRc0U0NXV2ODNkU3BtbVRwK29rK1JZcWtpWk5XVkNTeVcxK1JERjZ3WTd0RVUzM0gvU012bksK";
    const SIG_020: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRc0U0NXV2ODNkU2dNL2dYTjJQMlFIWGhxTjRmRjhZeFFSS08vNzM2czE5M3NVeXdVTDNOc01scFFyK3ZLTGhCQW5hWVU4TVR6ZTc4bG1LWnVnN1JDTm11MUt5aWVrRXcwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxODAwMDAwMDAwCWZpbGU6dGVzdC5iaW4JdmVyc2lvbjowLjIuMApBK29WcTAya3dYbFlkNjRGYTZyMmZrNW0wc3NSc1ZCVzJxbFhpbHZOU3VsWngzV2t3MnBXZXdoTklUeXdlUjRzb2V3UjJsa2tZcTlQRzc5UnRieTBBdz09Cg==";
    const SIG_019: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRc0U0NXV2ODNkU2xJYktGTkFFZXJJaEp1NE4vcGd4c3VnazV5ZWJpZndvV2lRbVpMRFR5eFg0R2JDZ3dYQkF4OFQrQlpKc1RkOFJSTlE3SUNxajdNbXJram1aNTJOVkFBPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxODAwMDAwMDAwCWZpbGU6dGVzdC5iaW4JdmVyc2lvbjowLjEuOQpiZ0lTWVhyYUEyVDM5cWlQczBCYTVaRFIvR0xVTlhESlFpRHhTeXJvcjNFSzlYbTI2NHliZ2FqOXowSzBleHRoYkxaYXpnM1BqcVZFTEJJZ3FzQ0VCdz09Cg==";

    fn file(test: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("dissent-verify-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.bin");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_signed_file_passes_for_its_version_only() {
        let path = file("signed", b"test bytes");
        check_file(&path, SIG_020, "0.2.0", TEST_KEY).unwrap();
        check_file(&path, SIG_020, "v0.2.0", TEST_KEY).unwrap();
        assert!(check_file(&path, SIG_019, "0.2.0", TEST_KEY).unwrap_err().contains("0.1.9"), "an older release's file");
        assert!(check_file(&path, SIG_020, "0.2.0", PUBLIC_KEY).is_err(), "another key");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn changed_bytes_fail() {
        let path = file("changed", b"test bytez");
        assert!(check_file(&path, SIG_020, "0.2.0", TEST_KEY).unwrap_err().contains("does not match"));
        assert!(check_file(&path, "not base64!", "0.2.0", TEST_KEY).is_err());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_release_key_is_tauri_s() {
        let key = minisign_verify::PublicKey::decode(&decode(PUBLIC_KEY).unwrap()).unwrap();
        assert_eq!(key.untrusted_comment(), Some("untrusted comment: minisign public key: 1143864CD86AC8D1"));
    }
}
