//! Mutes: a conversation's, kept on this device (a port of the web UI's `lib/mutes.ts`), and a server's, kept by the
//! engine (the pure half of `lib/server-prefs.ts`).

use std::collections::BTreeMap;

use chrono::TimeZone;
use serde::{Deserialize, Serialize};

use crate::time::{clock_label, Locale};

/// Muted conversations by key (`dm:<peer>`, `group:<id>`, `ch:<community>:<channel>`): the time the mute ends, or
/// `None` for one that lasts until it is turned off. The stored shape is the web UI's `dissent.muted.v1`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Mutes(pub BTreeMap<String, Option<u64>>);

impl Mutes {
    /// Whether `key` is muted at `now_ms`. A timed mute that has run out is removed here and `expired` is set, so the
    /// caller knows to save the set.
    pub fn is_muted_at(&mut self, key: &str, now_ms: u64, expired: &mut bool) -> bool {
        match self.0.get(key) {
            None => false,
            Some(None) => true,
            Some(Some(until)) if *until > now_ms => true,
            Some(Some(_)) => {
                self.0.remove(key);
                *expired = true;
                false
            }
        }
    }

    /// Whether `key` is muted at `now_ms`, dropping an expired mute.
    pub fn is_muted(&mut self, key: &str, now_ms: u64) -> bool {
        let mut expired = false;
        self.is_muted_at(key, now_ms, &mut expired)
    }

    /// Whether `key` is muted at `now_ms`, without changing anything.
    pub fn muted(&self, key: &str, now_ms: u64) -> bool {
        matches!(self.0.get(key), Some(None)) || matches!(self.0.get(key), Some(Some(until)) if *until > now_ms)
    }

    /// Mutes until `until_ms`, or until turned off when `None`.
    pub fn mute(&mut self, key: &str, until_ms: Option<u64>) {
        self.0.insert(key.to_string(), until_ms);
    }

    pub fn unmute(&mut self, key: &str) {
        self.0.remove(key);
    }
}

/// The mute that lasts until it is turned back on: the engine's `MUTED_FOREVER`, 2^63.
pub const MUTED_FOREVER: u64 = 1 << 63;

/// Which messages of a server alert.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notify {
    All,
    #[default]
    Mentions,
    Nothing,
}

impl Notify {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Messages",
            Self::Mentions => "Only @mentions",
            Self::Nothing => "Nothing",
        }
    }
}

/// This device's preferences for a server (`ServerPrefs` on the wire).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerPrefs {
    /// When the mute ends; [`MUTED_FOREVER`] for one that lasts until turned back on.
    pub muted_until: Option<u64>,
    pub notify: Notify,
    pub suppress_everyone: bool,
    pub hide_muted_channels: bool,
}

impl ServerPrefs {
    pub fn is_muted(&self, now_ms: u64) -> bool {
        self.muted_until.is_some_and(|until| until > now_ms)
    }

    /// The mute's subtitle: "Muted until 2:30 PM", "Muted until I turn it back on", or empty when not muted.
    pub fn mute_subtitle<Tz: TimeZone>(&self, now_ms: u64, tz: &Tz, locale: Locale) -> String {
        match self.muted_until {
            Some(_) if !self.is_muted(now_ms) => String::new(),
            None => String::new(),
            Some(MUTED_FOREVER) => "Muted until I turn it back on".into(),
            Some(until) => format!("Muted until {}", clock_label(until as i64, tz, locale)),
        }
    }

    pub fn notify_label(&self) -> &'static str {
        self.notify.label()
    }

    /// How long until a timed mute ends and the preferences should be read again (50 ms after it ends, at most
    /// 2^31 - 1 ms, after which a new read re-arms it). `None` for no mute or one that lasts until turned off.
    pub fn expiry_delay_ms(&self, now_ms: u64) -> Option<u64> {
        const MAX_TIMER_MS: u64 = (1 << 31) - 1;
        let until = self.muted_until.filter(|&u| u < MUTED_FOREVER)?;
        Some((until.saturating_sub(now_ms) + 50).min(MAX_TIMER_MS))
    }
}

/// The `muted_until` of a server mute for `for_ms` from now, or until turned back on when `None`.
pub fn server_mute_until(for_ms: Option<u64>, now_ms: u64) -> u64 {
    for_ms.map_or(MUTED_FOREVER, |ms| now_ms + ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn a_timed_mute_ends_and_is_dropped_when_checked() {
        let mut mutes = Mutes::default();
        mutes.mute("dm:a", Some(100));
        mutes.mute("dm:b", None);
        assert!(mutes.is_muted("dm:a", 99));
        assert!(mutes.is_muted("dm:b", u64::MAX));
        assert!(!mutes.is_muted("dm:c", 0));
        let mut expired = false;
        assert!(!mutes.is_muted_at("dm:a", 100, &mut expired));
        assert!(expired);
        assert!(!mutes.0.contains_key("dm:a"));
        mutes.unmute("dm:b");
        assert!(!mutes.muted("dm:b", 0));
    }

    #[test]
    fn mutes_keep_the_web_ui_shape() {
        let mut mutes = Mutes::default();
        mutes.mute("dm:a", Some(5));
        mutes.mute("group:g", None);
        let json = serde_json::to_string(&mutes).unwrap();
        assert_eq!(json, r#"{"dm:a":5,"group:g":null}"#);
        assert_eq!(serde_json::from_str::<Mutes>(&json).unwrap(), mutes);
    }

    #[test]
    fn server_mute_subtitles_and_labels() {
        let now = 1_792_688_520_000; // 17:02 UTC
        let mut prefs = ServerPrefs::default();
        assert_eq!(prefs.notify_label(), "Only @mentions");
        assert_eq!(prefs.mute_subtitle(now, &Utc, Locale::EnUs), "");
        prefs.muted_until = Some(server_mute_until(None, now));
        assert_eq!(prefs.mute_subtitle(now, &Utc, Locale::EnUs), "Muted until I turn it back on");
        assert_eq!(prefs.expiry_delay_ms(now), None);
        prefs.muted_until = Some(server_mute_until(Some(3_600_000), now));
        assert_eq!(prefs.mute_subtitle(now, &Utc, Locale::EnUs), "Muted until 6:02 PM");
        assert_eq!(prefs.expiry_delay_ms(now), Some(3_600_050));
        assert_eq!(prefs.mute_subtitle(now + 3_600_000, &Utc, Locale::EnUs), "");
        prefs.muted_until = Some(now + (40 << 30));
        assert_eq!(prefs.expiry_delay_ms(now), Some((1 << 31) - 1));
    }

    #[test]
    fn server_prefs_decode_from_the_engine() {
        let prefs: ServerPrefs =
            serde_json::from_str(r#"{"muted_until":9223372036854775808,"notify":"all","suppress_everyone":true,"hide_muted_channels":false}"#)
                .unwrap();
        assert_eq!(prefs.muted_until, Some(MUTED_FOREVER));
        assert_eq!(prefs.notify, Notify::All);
        assert_eq!(Notify::Nothing.label(), "Nothing");
    }
}
