//! The sidebar's and the alerts' own state, kept per profile by the native app in one sealed file
//! (`apps/desktop-iced/src/areas/alerts/prefs_file.rs`): conversation and channel mutes (the web UI's `dissent.muted.v1`)
//! and which sidebar categories are collapsed (`dissent-category-collapsed:<community>`). The engine keeps read
//! markers, pins, server preferences and the rail order itself; the sound settings are [`crate::ui_prefs`].
//!
//! [`ViewPrefs::encode`] and [`ViewPrefs::decode`] are the file's bytes before sealing. Decoding is lenient: a
//! missing field takes its default, so an older file still loads.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::mutes::Mutes;

/// Everything in the file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewPrefs {
    /// Muted conversations and channels by key (`dm:<peer>`, `group:<id>`, `ch:<community>:<channel>`).
    pub mutes: Mutes,
    /// Collapsed category ids, by community id.
    pub collapsed: BTreeMap<String, BTreeSet<String>>,
}

/// The file's format version, the first byte.
const VERSION: u8 = 1;

impl ViewPrefs {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![VERSION];
        // A map of strings and numbers always serialises.
        out.extend(serde_json::to_vec(self).unwrap_or_default());
        out
    }

    /// The prefs in `bytes`, or `None` for bytes of another version or that do not parse.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (&version, body) = bytes.split_first()?;
        if version != VERSION {
            return None;
        }
        serde_json::from_slice(body).ok()
    }

    pub fn is_collapsed(&self, community: &str, category: &str) -> bool {
        self.collapsed.get(community).is_some_and(|s| s.contains(category))
    }

    /// Collapses or opens a category. Returns whether anything changed.
    pub fn set_collapsed(&mut self, community: &str, category: &str, collapsed: bool) -> bool {
        if collapsed {
            self.collapsed.entry(community.to_string()).or_default().insert(category.to_string())
        } else {
            let Some(set) = self.collapsed.get_mut(community) else { return false };
            let changed = set.remove(category);
            if set.is_empty() {
                self.collapsed.remove(community);
            }
            changed
        }
    }

    /// Drops what belongs to a server the user left.
    pub fn forget_community(&mut self, community: &str) {
        self.collapsed.remove(community);
        let prefix = format!("ch:{community}:");
        self.mutes.0.retain(|k, _| !k.starts_with(&prefix));
    }

    /// Drops mutes whose time has passed. Returns whether any were dropped.
    pub fn prune(&mut self, now_ms: u64) -> bool {
        let before = self.mutes.0.len();
        self.mutes.0.retain(|_, until| until.is_none_or(|t| t > now_ms));
        before != self.mutes.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_other_versions() {
        let mut p = ViewPrefs::default();
        p.mutes.mute("dm:a", None);
        p.mutes.mute("ch:c:h", Some(50));
        p.set_collapsed("c", "cat", true);
        let bytes = p.encode();
        assert_eq!(ViewPrefs::decode(&bytes), Some(p));
        assert_eq!(ViewPrefs::decode(&[]), None);
        assert_eq!(ViewPrefs::decode(&[2, b'{', b'}']), None);
        assert_eq!(ViewPrefs::decode(&[1, b'x']), None);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let p = ViewPrefs::decode(b"\x01{}").unwrap();
        assert_eq!(p, ViewPrefs::default());
        let p = ViewPrefs::decode(b"\x01{\"collapsed\":{\"c\":[\"a\"]},\"later\":1}").unwrap();
        assert!(p.is_collapsed("c", "a"), "unknown fields from a newer build are skipped");
    }

    #[test]
    fn collapse_forget_and_prune() {
        let mut p = ViewPrefs::default();
        assert!(p.set_collapsed("c", "a", true));
        assert!(!p.set_collapsed("c", "a", true));
        assert!(p.is_collapsed("c", "a"));
        assert!(p.set_collapsed("c", "a", false));
        assert!(p.collapsed.is_empty());
        p.set_collapsed("c", "a", true);
        p.mutes.mute("ch:c:x", None);
        p.mutes.mute("ch:d:x", Some(10));
        p.forget_community("c");
        assert!(p.collapsed.is_empty() && p.mutes.0.len() == 1);
        assert!(p.prune(20));
        assert!(p.mutes.0.is_empty());
    }
}
