//! Update checks, apart from the updater itself (the UI's packager plugin downloads and installs): when to check, how a
//! check may go out, whether a found release is newer, and when to remind a device that hides its IP.
//!
//! A check runs [`FIRST_CHECK`] after startup and then every [`EVERY`] (see [`automatic_checks`]). Background failures
//! are logged and never shown. While "Hide my IP address" is on without Tor, nothing is checked on its own: a check
//! shows the IP to GitHub, which the relays hide from everyone else. Through Tor, checks run as usual, through the Tor
//! bridge and never directly. The user checks by hand, warned, and is reminded once no check has run for
//! [`REMIND_AFTER`], so a hidden device does not stay on an old version unknowingly.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use tracing::warn;
use url::Url;

use crate::error::{AppError, Result};
use crate::network::IpMode;
use crate::Services;

/// The release page. A portable build can't update in place, so the user downloads the new portable zip here.
pub const RELEASES_PAGE: &str = "https://github.com/Kaakati/dissent/releases/latest";
/// The signed release feed the updater reads (the Tauri app's `tauri.conf.json` endpoint).
pub const FEED: &str = "https://github.com/Kaakati/dissent/releases/latest/download/latest.json";
/// How long a check may take before it gives up.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// The first background check, after startup.
pub const FIRST_CHECK: Duration = Duration::from_secs(10);
/// Between background checks.
pub const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How long a device that hides its IP may go without an update check before it is reminded.
pub const REMIND_AFTER: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// When the last update check finished, in milliseconds, next to `network.json`.
const LAST_CHECK_FILE: &str = "update-check.json";

/// Whether updates are checked on their own, and whether the user should be reminded to check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdatePolicy {
    /// Updates are checked on their own. False while the IP is hidden.
    pub automatic: bool,
    /// The IP is hidden, so a check shows it to GitHub. The UI says so before a check.
    pub hidden_ip: bool,
    /// When the last check finished, in milliseconds since the Unix epoch.
    pub last_checked_ms: Option<u64>,
    /// No check has run for `REMIND_AFTER` while checks are not automatic.
    pub remind: bool,
}

/// A release the feed offers, as the UI shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    /// Release date as YYYY-MM-DD, when the release has one.
    pub date: Option<String>,
    /// Release notes as published. The UI shows them as plain text.
    pub notes: Option<String>,
    /// True in a portable build. It is told to download the new portable zip instead of installing.
    pub portable: bool,
}

/// How an update check or download may go out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateRoute {
    /// Directly.
    Direct,
    /// Through the Tor bridge at this proxy URL, never directly.
    Tor(Url),
}

/// The policy for a device that does or doesn't hide its IP, last checked at `last_ms`, now `now_ms`.
pub fn policy(hidden_ip: bool, last_ms: Option<u64>, now_ms: u64) -> UpdatePolicy {
    let stale = last_ms.is_none_or(|at| now_ms.saturating_sub(at) >= REMIND_AFTER.as_millis() as u64);
    UpdatePolicy { automatic: !hidden_ip, hidden_ip, last_checked_ms: last_ms, remind: hidden_ip && stale }
}

/// The version this build is.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Whether `candidate` is a newer release than `current`. Both are semver, with or without a leading `v`. A version
/// that does not parse is never newer, so a broken feed cannot offer a "downgrade" or garbage.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    let parse = |v: &str| semver::Version::parse(v.trim().trim_start_matches('v')).ok();
    match (parse(current), parse(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

/// Whether background checks run in this build: off in debug builds and in loopback mode, where they would only add
/// noise.
pub fn automatic_checks(loopback: bool) -> bool {
    !(cfg!(debug_assertions) || loopback)
}

/// When the last check finished, from the data folder.
pub fn last_check(data_dir: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(data_dir.join(LAST_CHECK_FILE)).ok()?;
    serde_json::from_str::<u64>(&text).ok()
}

/// Notes that a check finished now. A failure to write it is logged.
pub fn note_check(data_dir: &Path) {
    let now = crate::error::now_ms().unwrap_or(0);
    let tmp = data_dir.join("update-check.json.tmp");
    let written = std::fs::write(&tmp, now.to_string()).and_then(|()| std::fs::rename(&tmp, data_dir.join(LAST_CHECK_FILE)));
    if let Err(e) = written {
        warn!(error = %e, "could not note the update check");
    }
}

/// A background check that failed counts as "no update". The failure is logged, never returned.
pub fn background_outcome<T, E: std::fmt::Display>(result: std::result::Result<Option<T>, E>) -> Option<T> {
    match result {
        Ok(found) => found,
        Err(e) => {
            warn!(error = %e, "update check failed");
            None
        }
    }
}

/// Whether a check would show the IP the relays hide: "Hide my IP address" without Tor.
pub fn check_shows_hidden_ip(services: &Services) -> bool {
    services.network_settings().ip_mode() == IpMode::Relays
}

/// This device's update policy now.
pub fn update_policy(services: &Services) -> UpdatePolicy {
    let now = crate::error::now_ms().unwrap_or(0);
    policy(check_shows_hidden_ip(services), last_check(services.data_dir()), now)
}

/// How a check may go out now: through the Tor bridge in Tor mode, refused when Tor mode is on but the bridge isn't
/// running, so a check never goes out directly.
pub async fn route(services: &Services) -> Result<UpdateRoute> {
    if services.network_settings().ip_mode() != IpMode::Tor {
        return Ok(UpdateRoute::Direct);
    }
    services
        .tor()
        .running_proxy()
        .await
        .map(UpdateRoute::Tor)
        .ok_or_else(|| AppError::from("Tor isn't connected, so updates aren't checked"))
}

/// Tauri's name for this build's OS and CPU, the plain platform key of `latest.json`: `windows-x86_64`,
/// `darwin-aarch64`, `linux-x86_64`, ...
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

/// The release `feed` (a `latest.json`) offers, when it is newer than `current`. `portable` marks a portable build.
/// With a `target` (see [`this_target`]), a release whose platforms have no entry for it is not offered yet: the macOS
/// builds are added to a release after it is published (`.github/workflows/release-macos.yml`).
pub fn parse_feed(feed: &str, current: &str, portable: bool, target: Option<&str>) -> Result<Option<UpdateInfo>> {
    let v: serde_json::Value = serde_json::from_str(feed).map_err(|e| AppError::from(format!("The release feed is not readable: {e}")))?;
    let version = v.get("version").and_then(|x| x.as_str()).ok_or_else(|| AppError::from("The release feed names no version"))?;
    if !is_newer(current, version) {
        return Ok(None);
    }
    let built_here = |t: &str| v.get("platforms").and_then(|p| p.as_object()).is_none_or(|p| p.contains_key(t));
    if target.is_some_and(|t| !built_here(t)) {
        return Ok(None);
    }
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_owned).filter(|s| !s.is_empty());
    Ok(Some(UpdateInfo {
        version: version.trim_start_matches('v').to_owned(),
        current_version: current.to_owned(),
        date: text("pub_date").map(|d| d.chars().take(10).collect()),
        notes: text("notes"),
        portable,
    }))
}

/// Checks the release feed now, the way [`route`] allows (through the Tor bridge in Tor mode), and notes the check.
/// Installing is the updater's (not here).
pub async fn check(services: &Services) -> Result<Option<UpdateInfo>> {
    let proxy = match route(services).await? {
        UpdateRoute::Tor(proxy) => Some(proxy),
        UpdateRoute::Direct => None,
    };
    let client = dissent_core::update_client(proxy.as_ref(), CHECK_TIMEOUT).ok_or_else(|| AppError::from("Could not set up the update check"))?;
    let fetched = async {
        let response = client.get(FEED).send().await?.error_for_status()?;
        response.text().await
    }
    .await
    .map_err(|e| AppError::from(format!("Could not reach the release feed: {e}")))?;
    note_check(services.data_dir());
    parse_feed(&fetched, current_version(), crate::profile::is_portable_exe(), this_target().as_deref())
}

/// Before an update installs: refused for a portable build; otherwise stops the built-in Tor (the installer replaces
/// its program, which Windows does not allow while it runs) and shuts the engine down. The UI then installs and
/// restarts. Call it after the download, which goes through Tor in Tor mode.
pub async fn prepare_install(services: &Services) -> Result<()> {
    if crate::profile::is_portable_exe() {
        return Err("A portable build can't update in place. Download the new portable build instead.".into());
    }
    services.shutdown().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_device_is_reminded_after_two_weeks_without_a_check() {
        let day = 24 * 60 * 60 * 1000;
        let now = 100 * day;
        let open = policy(false, None, now);
        assert!(open.automatic && !open.remind, "a device that shows its IP checks on its own");
        assert!(policy(true, None, now).remind, "never checked");
        assert!(!policy(true, Some(now - 13 * day), now).remind, "checked within two weeks");
        let stale = policy(true, Some(now - 14 * day), now);
        assert!(stale.remind && !stale.automatic && stale.hidden_ip);
    }

    #[test]
    fn unreachable_feed_is_quiet() {
        let unreachable: std::result::Result<Option<UpdateInfo>, String> = Err("connection refused".into());
        assert_eq!(background_outcome(unreachable), None);
    }

    #[test]
    fn a_found_update_is_passed_through() {
        let found: std::result::Result<Option<u8>, String> = Ok(Some(2));
        assert_eq!(background_outcome(found), Some(2));
        let none: std::result::Result<Option<u8>, String> = Ok(None);
        assert_eq!(background_outcome(none), None);
    }

    #[test]
    fn the_feed_offers_only_a_newer_release() {
        let feed = r#"{"version":"v0.3.0","notes":"Faster","pub_date":"2026-12-01T10:00:00Z","platforms":{}}"#;
        let found = parse_feed(feed, "0.2.9", false, None).unwrap().expect("newer");
        assert_eq!((found.version.as_str(), found.date.as_deref(), found.notes.as_deref()), ("0.3.0", Some("2026-12-01"), Some("Faster")));
        assert_eq!(parse_feed(feed, "0.3.0", false, None).unwrap(), None, "same version");
        assert!(parse_feed("{}", "0.1.0", false, None).is_err(), "no version");
        assert!(parse_feed("not json", "0.1.0", false, None).is_err());
    }

    #[test]
    fn a_release_without_a_build_for_this_system_is_not_offered_yet() {
        let feed = r#"{"version":"0.3.0","platforms":{"windows-x86_64":{"url":"https://x/a.msi","signature":"s"}}}"#;
        assert!(parse_feed(feed, "0.2.0", false, Some("windows-x86_64")).unwrap().is_some());
        assert_eq!(parse_feed(feed, "0.2.0", false, Some("darwin-aarch64")).unwrap(), None, "macOS builds not added yet");
        assert!(parse_feed(r#"{"version":"0.3.0"}"#, "0.2.0", false, Some("darwin-aarch64")).unwrap().is_some(), "no platform list");
    }

    #[test]
    fn only_a_higher_version_is_newer() {
        assert!(is_newer("0.1.4", "0.1.5"));
        assert!(is_newer("0.1.9", "v0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(is_newer("0.2.0-beta.1", "0.2.0"), "the release is newer than its pre-release");
        assert!(!is_newer("0.2.0", "garbage"));
        assert!(!is_newer("garbage", "0.2.0"));
    }

    #[test]
    fn the_last_check_is_noted_and_read_back() {
        let dir = std::env::temp_dir().join(format!("dissent-update-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(last_check(&dir), None);
        note_check(&dir);
        assert!(last_check(&dir).is_some_and(|at| at > 0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
