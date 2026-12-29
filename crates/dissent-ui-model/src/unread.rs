//! Unread markers and the badge's sources (a port of the web UI's `lib/unread.ts`, the unread rules in `lib/store.ts`
//! and `badgeSources` in `lib/badge.ts`). The badge's number itself is `badge_count` in dissent-app.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The key of a server channel's markers: `ch:<community>:<channel>`.
pub fn channel_key(community: &str, channel: &str) -> String {
    format!("ch:{community}:{channel}")
}

/// A direct or group conversation, as the unread and typing keys tell them apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conversation {
    Dm { peer: String },
    Group { id: String },
}

impl Conversation {
    /// The id the conversation's marker stores: the peer's root id, or the group's id.
    pub fn id(&self) -> &str {
        match self {
            Self::Dm { peer } => peer,
            Self::Group { id } => id,
        }
    }
}

/// The key of a conversation's markers: `dm:<peer>` or `group:<id>`.
pub fn conv_key(conv: &Conversation) -> String {
    match conv {
        Conversation::Dm { peer } => format!("dm:{peer}"),
        Conversation::Group { id } => format!("group:{id}"),
    }
}

/// Where someone types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypingTarget {
    Channel { community: String, channel: String },
    Dm { peer: String },
    Group { group: String },
}

/// The key the names typing somewhere are kept under.
pub fn typing_key(target: &TypingTarget) -> String {
    match target {
        TypingTarget::Channel { community, channel } => format!("channel|{community}|{channel}"),
        TypingTarget::Dm { peer } => format!("dm|{peer}"),
        TypingTarget::Group { group } => format!("group|{group}"),
    }
}

/// The newest message seen in a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub id: String,
    pub ms: u64,
}

/// Last-seen markers by key. The stored shape is the web UI's `dissent.seen.v1` (`{ key: { id, ms } }`), so a saved
/// set reads in either UI. Timestamps are compared, not ids: message ids are not ordered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SeenMarkers(pub BTreeMap<String, Marker>);

impl SeenMarkers {
    /// The time of the newest message seen under `key`, or `None` before anything was.
    pub fn seen_ms(&self, key: &str) -> Option<u64> {
        self.0.get(key).map(|m| m.ms)
    }

    /// Records a message as seen. Markers only move forward: an older message changes nothing. Returns whether the
    /// markers changed (so they need saving).
    pub fn mark_seen(&mut self, key: &str, id: &str, ms: u64) -> bool {
        if self.0.get(key).is_some_and(|m| m.ms >= ms) {
            return false;
        }
        self.0.insert(key.to_string(), Marker { id: id.to_string(), ms });
        true
    }

    /// The unread rule for a conversation whose newest message is `latest`: never seen before, it is marked seen (a
    /// first run shows nothing unread); newer than the marker, it is unread. Returns whether it is unread.
    pub fn check(&mut self, key: &str, latest: &Marker) -> bool {
        match self.seen_ms(key) {
            None => {
                self.mark_seen(key, &latest.id, latest.ms);
                false
            }
            Some(seen) => latest.ms > seen,
        }
    }

    /// The message the "New messages" line goes above when a channel opens: the first one after the marker. Only server
    /// channels show the line, and only once something was seen there.
    pub fn new_from_id<'a>(seen_before: Option<u64>, is_channel: bool, items: impl IntoIterator<Item = (&'a str, u64)>) -> Option<&'a str> {
        let seen = seen_before.filter(|_| is_channel)?;
        items.into_iter().find(|&(_, ms)| ms > seen).map(|(id, _)| id)
    }
}

/// The keys with unread messages. A message for the conversation that is open is not added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnreadSet(pub BTreeSet<String>);

impl UnreadSet {
    /// Marks `key` unread unless it is the open conversation's.
    pub fn arrived(&mut self, key: &str, open: Option<&str>) {
        if open != Some(key) {
            self.0.insert(key.to_string());
        }
    }

    pub fn read(&mut self, key: &str) -> bool {
        self.0.remove(key)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.0.contains(key)
    }

    /// Whether a server has an unread channel (its rail dot).
    pub fn server_has_unread(&self, community: &str) -> bool {
        let prefix = format!("ch:{community}:");
        self.0.iter().any(|k| k.starts_with(&prefix))
    }
}

/// What a conversation in the list has unread, for the badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationCounts {
    pub conv: Conversation,
    pub unread: u32,
    pub mentions: u32,
}

/// One entry the badge counts from (the payload of dissent-app's `badge_count`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BadgeSource {
    pub key: String,
    pub unread: u32,
    pub mentions: u32,
    /// Muted: only mentions count.
    pub muted: bool,
}

/// What is unread, for the badge: each direct or group conversation, and each server's mentions (a muted server's
/// mentions still count, as on the rail). Entries with nothing unread are left out. `is_muted` is the conversation
/// mute rule ([`crate::mutes::Mutes::is_muted`]).
pub fn badge_sources(
    conversations: &[ConversationCounts],
    server_mentions: &[(String, u32)],
    mut is_muted: impl FnMut(&str) -> bool,
) -> Vec<BadgeSource> {
    let mut sources = Vec::new();
    for c in conversations {
        let key = conv_key(&c.conv);
        if c.unread > 0 || c.mentions > 0 {
            let muted = is_muted(&key);
            sources.push(BadgeSource { key, unread: c.unread, mentions: c.mentions, muted });
        }
    }
    for (id, mentions) in server_mentions {
        if *mentions > 0 {
            sources.push(BadgeSource { key: format!("server:{id}"), unread: 0, mentions: *mentions, muted: false });
        }
    }
    sources
}

/// Pinned conversations first, in their listed order, then the rest. Returns each with whether it is pinned.
pub fn pinned_first<T>(listed: Vec<T>, key: impl Fn(&T) -> String, pins: &[String]) -> Vec<(T, bool)> {
    let (pinned, rest): (Vec<_>, Vec<_>) =
        listed.into_iter().map(|c| { let p = pins.contains(&key(&c)); (c, p) }).partition(|(_, p)| *p);
    pinned.into_iter().chain(rest).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_the_web_ui() {
        assert_eq!(channel_key("c", "h"), "ch:c:h");
        assert_eq!(conv_key(&Conversation::Dm { peer: "p".into() }), "dm:p");
        assert_eq!(conv_key(&Conversation::Group { id: "g".into() }), "group:g");
        assert_eq!(typing_key(&TypingTarget::Channel { community: "c".into(), channel: "h".into() }), "channel|c|h");
        assert_eq!(typing_key(&TypingTarget::Dm { peer: "p".into() }), "dm|p");
        assert_eq!(typing_key(&TypingTarget::Group { group: "g".into() }), "group|g");
    }

    #[test]
    fn markers_only_move_forward_and_keep_the_stored_shape() {
        let mut seen = SeenMarkers::default();
        assert!(seen.mark_seen("dm:p", "a", 10));
        assert!(!seen.mark_seen("dm:p", "old", 5));
        assert!(!seen.mark_seen("dm:p", "same", 10));
        assert_eq!(seen.seen_ms("dm:p"), Some(10));
        let json = serde_json::to_string(&seen).unwrap();
        assert_eq!(json, r#"{"dm:p":{"id":"a","ms":10}}"#);
        assert_eq!(serde_json::from_str::<SeenMarkers>(&json).unwrap(), seen);
    }

    #[test]
    fn a_first_sight_is_read_and_a_newer_message_is_unread() {
        let mut seen = SeenMarkers::default();
        assert!(!seen.check("ch:c:h", &Marker { id: "a".into(), ms: 10 }));
        assert_eq!(seen.seen_ms("ch:c:h"), Some(10));
        assert!(!seen.check("ch:c:h", &Marker { id: "a".into(), ms: 10 }));
        assert!(seen.check("ch:c:h", &Marker { id: "b".into(), ms: 11 }));
    }

    #[test]
    fn the_new_messages_line_is_for_channels_after_the_marker() {
        let items = [("a", 1), ("b", 5), ("c", 9)];
        assert_eq!(SeenMarkers::new_from_id(Some(4), true, items), Some("b"));
        assert_eq!(SeenMarkers::new_from_id(Some(4), false, items), None);
        assert_eq!(SeenMarkers::new_from_id(None, true, items), None);
        assert_eq!(SeenMarkers::new_from_id(Some(9), true, items), None);
    }

    #[test]
    fn the_open_conversation_never_turns_unread() {
        let mut unread = UnreadSet::default();
        unread.arrived("ch:c:h", Some("ch:c:h"));
        assert!(!unread.contains("ch:c:h"));
        unread.arrived("ch:c:h", None);
        assert!(unread.server_has_unread("c"));
        assert!(!unread.server_has_unread("x"));
        assert!(unread.read("ch:c:h"));
        assert!(!unread.server_has_unread("c"));
    }

    #[test]
    fn badge_sources_leave_out_read_entries_and_mark_muted_ones() {
        let convs = [
            ConversationCounts { conv: Conversation::Dm { peer: "a".into() }, unread: 2, mentions: 0 },
            ConversationCounts { conv: Conversation::Group { id: "g".into() }, unread: 0, mentions: 0 },
            ConversationCounts { conv: Conversation::Group { id: "m".into() }, unread: 3, mentions: 1 },
        ];
        let servers = [("s".to_string(), 4), ("quiet".to_string(), 0)];
        let sources = badge_sources(&convs, &servers, |k| k == "group:m");
        assert_eq!(
            sources,
            vec![
                BadgeSource { key: "dm:a".into(), unread: 2, mentions: 0, muted: false },
                BadgeSource { key: "group:m".into(), unread: 3, mentions: 1, muted: true },
                BadgeSource { key: "server:s".into(), unread: 0, mentions: 4, muted: false },
            ]
        );
    }

    #[test]
    fn pinned_conversations_go_first_in_listed_order() {
        let listed = vec!["dm:a", "dm:b", "group:c", "dm:d"];
        let out = pinned_first(listed, |k| k.to_string(), &["dm:d".into(), "dm:b".into()]);
        assert_eq!(out, vec![("dm:b", true), ("dm:d", true), ("dm:a", false), ("group:c", false)]);
    }
}
