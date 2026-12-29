//! The release feed (`latest.json`, in the format of Tauri's updater): which file this copy installs, and its
//! signature.
//!
//! ```json
//! { "version": "0.2.0", "notes": "..", "pub_date": "2027-01-05T10:00:00Z",
//!   "platforms": { "windows-x86_64-nsis": { "url": "https://..", "signature": "<base64 .sig>" }, .. } }
//! ```
//!
//! An entry is looked up by `<os>-<arch>-<kind>` only. The bare `<os>-<arch>` entries are for Tauri apps that know no
//! bundle type; this app always knows its kind, and taking another installer's file would leave a second copy.

use url::Url;

use super::kind::Kind;

/// The file a release offers this copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub url: Url,
    /// The `.sig` text: base64 of a minisign signature.
    pub signature: String,
}

/// Tauri's name for this build's OS and CPU: `windows-x86_64`, `darwin-aarch64`, `linux-x86_64`, ...
pub fn this_target() -> Option<String> {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "darwin",
        "linux" => "linux",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i686",
        "arm" => "armv7",
        _ => return None,
    };
    Some(format!("{os}-{arch}"))
}

/// The key of a platform entry.
pub fn key(target: &str, kind: Kind) -> String {
    format!("{target}-{}", kind.name())
}

/// The entry `feed` (a `latest.json`) has under `key`. Its URL must be https: only the signature protects the file,
/// and nothing should travel in the clear.
pub fn entry(feed: &str, key: &str) -> Result<Entry, String> {
    let v: serde_json::Value = serde_json::from_str(feed).map_err(|e| format!("The release feed is not readable: {e}"))?;
    let platform = v
        .get("platforms")
        .and_then(|p| p.get(key))
        .ok_or_else(|| format!("This release has no download for this system ({key})."))?;
    let url = platform.get("url").and_then(|u| u.as_str()).ok_or("The release feed names no download")?;
    let url = Url::parse(url).map_err(|e| format!("The release feed's download link is not valid: {e}"))?;
    if url.scheme() != "https" {
        return Err("The release feed's download link is not https".into());
    }
    let signature = platform.get("signature").and_then(|s| s.as_str()).filter(|s| !s.trim().is_empty());
    let signature = signature.ok_or("The release feed has no signature for the download")?.trim().to_owned();
    Ok(Entry { url, signature })
}

/// A safe local name for the file at `url`: its last path segment, kept to `[A-Za-z0-9._-]`.
pub fn file_name(url: &Url, fallback: &str) -> String {
    let last = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
    let clean: String = last.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).collect();
    if clean.is_empty() || clean.starts_with('.') {
        fallback.to_owned()
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"{"version":"0.2.0","notes":"n","pub_date":"2027-01-05T10:00:00Z","platforms":{
        "windows-x86_64":{"url":"https://github.com/Kaakati/dissent/releases/download/v0.2.0/Dissent_0.2.0_x64-setup.exe","signature":"c2ln"},
        "windows-x86_64-nsis":{"url":"https://github.com/Kaakati/dissent/releases/download/v0.2.0/Dissent_0.2.0_x64-setup.exe","signature":"c2ln"},
        "windows-x86_64-msi":{"url":"https://github.com/Kaakati/dissent/releases/download/v0.2.0/Dissent_0.2.0_x64_en-US.msi","signature":"bXNp\n"},
        "linux-x86_64-deb":{"url":"http://example.com/Dissent_0.2.0_amd64.deb","signature":"ZGVi"},
        "linux-x86_64-rpm":{"url":"https://example.com/Dissent-0.2.0-1.x86_64.rpm","signature":""}}}"#;

    #[test]
    fn an_entry_is_found_by_its_kind_only() {
        let msi = entry(FEED, &key("windows-x86_64", Kind::Msi)).unwrap();
        assert!(msi.url.as_str().ends_with("_x64_en-US.msi"));
        assert_eq!(msi.signature, "bXNp");
        assert!(entry(FEED, &key("windows-x86_64", Kind::Nsis)).unwrap().url.as_str().ends_with("-setup.exe"));
        assert!(entry(FEED, &key("darwin-aarch64", Kind::App)).is_err(), "no entry");
    }

    #[test]
    fn a_plain_http_link_or_a_missing_signature_is_refused() {
        assert!(entry(FEED, "linux-x86_64-deb").unwrap_err().contains("https"));
        assert!(entry(FEED, "linux-x86_64-rpm").unwrap_err().contains("signature"));
        assert!(entry("not json", "linux-x86_64-rpm").is_err());
    }

    #[test]
    fn this_build_has_a_target() {
        let target = this_target().unwrap();
        assert!(["windows-x86_64", "darwin-aarch64", "darwin-x86_64", "linux-x86_64"].contains(&target.as_str()) || cfg!(not(target_arch = "x86_64")));
    }

    #[test]
    fn file_names_are_kept_plain() {
        let url = |s: &str| Url::parse(s).unwrap();
        assert_eq!(file_name(&url("https://h/a/Dissent_0.2.0_x64-setup.exe"), "u"), "Dissent_0.2.0_x64-setup.exe");
        assert_eq!(file_name(&url("https://h/a/..%2F..%2Fevil.exe"), "u"), "u");
        assert_eq!(file_name(&url("https://h/a/x%2F..%2Fevil.exe"), "u"), "x2F..2Fevil.exe");
        assert_eq!(file_name(&url("https://h/"), "update.bin"), "update.bin");
        assert_eq!(file_name(&url("https://h/.hidden"), "update.bin"), "update.bin");
    }
}
