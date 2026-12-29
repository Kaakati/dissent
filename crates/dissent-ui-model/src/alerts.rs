//! New-message alerts (a port of the rules in the web UI's `lib/alerts.ts`, `lib/osnotify.ts` and `lib/sounds.ts`): one
//! decision for the notification sound and the desktop notification, the once-per-message guard, what a notification
//! says, and where a clicked one leads.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::markdown::markdown_plain;
use crate::text::js_trim;

/// What kind of conversation a message is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    Channel,
    Dm,
    Group,
}

/// A new message that may alert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertMessage {
    pub kind: AlertKind,
    /// The conversation's key: `ch:<community>:<channel>`, `dm:<peer>` or `group:<id>`.
    pub key: String,
    /// The message's id: one message alerts once.
    pub id: String,
    /// The author's root id.
    pub from: String,
    pub sender: String,
    /// "#channel" or the group's name, empty for a DM.
    pub place: String,
    pub text: String,
    /// The message mentions the user.
    pub mentions: bool,
}

/// What [`should_alert`] needs to know about the app.
#[derive(Debug, Clone, Copy)]
pub struct AlertContext<'a> {
    /// The user's root id; `None` before the identity is loaded (nothing alerts).
    pub me: Option<&'a str>,
    pub ignored: &'a [String],
    pub do_not_disturb: bool,
    /// The conversation is muted (see [`crate::mutes::Mutes`]).
    pub muted: bool,
    /// For a DM or group: the conversation is still listed (a closed one never alerts).
    pub listed: bool,
}

/// One decision for the sound and the desktop notification. Muted, own, ignored and closed conversations never alert,
/// and neither does Do Not Disturb. A mention alerts through a mute. A channel message reaches this only when the
/// server's notification setting says it alerts (the engine decides that).
pub fn should_alert(msg: &AlertMessage, cx: &AlertContext<'_>) -> bool {
    if cx.muted && !msg.mentions {
        return false;
    }
    let Some(me) = cx.me else { return false };
    if msg.from == me || cx.ignored.contains(&msg.from) || cx.do_not_disturb {
        return false;
    }
    msg.kind == AlertKind::Channel || cx.listed
}

/// Whether a channel message alerts, without the engine's per-server answer: only a mention does, as before server
/// preferences existed. A voice channel's messages never alert: they could not be read.
pub fn channel_alerts_without_prefs(mentioned: bool, voice_channel: bool) -> bool {
    mentioned && !voice_channel
}

/// The messages already alerted on. An event can name a message that already alerted (an edit, a reaction, the same
/// message announced again), which must not sound or notify twice. Bounded: past [`AlertDedupe::MAX`] the oldest is
/// forgotten.
#[derive(Debug, Default)]
pub struct AlertDedupe {
    order: VecDeque<String>,
    seen: HashSet<String>,
}

impl AlertDedupe {
    pub const MAX: usize = 500;

    /// True the first time a message alerts. Records it.
    pub fn first(&mut self, key: &str, id: &str) -> bool {
        let mark = format!("{key}|{id}");
        if !self.seen.insert(mark.clone()) {
            return false;
        }
        self.order.push_back(mark);
        if self.order.len() > Self::MAX {
            if let Some(old) = self.order.pop_front() {
                self.seen.remove(&old);
            }
        }
        true
    }
}

/// How much a message notification shows ("Show in notifications").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeContent {
    /// The sender and the text.
    #[default]
    Both,
    /// The sender only.
    Sender,
    /// Neither: lock-screen safe.
    None,
}

/// A notification's title and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// The longest notification body, in characters.
pub const BODY_MAX: usize = 140;

/// The text trimmed and cut to `max` characters, the last of them an ellipsis.
pub fn truncate(text: &str, max: usize) -> String {
    let chars: Vec<char> = js_trim(text).chars().collect();
    if chars.len() > max {
        let mut out: String = chars[..max - 1].iter().collect();
        out.push('…');
        out
    } else {
        chars.into_iter().collect()
    }
}

/// Who a notification names: "Ada · #general", or the sender alone in a DM.
pub fn notice_sender(sender: &str, place: &str) -> String {
    if place.is_empty() {
        sender.to_string()
    } else {
        format!("{sender} · {place}")
    }
}

/// What a message notification says.
pub fn message_notice(content: NoticeContent, who: &str, text: &str) -> Notice {
    match content {
        NoticeContent::None => Notice { title: "Dissent".into(), body: "New message".into() },
        NoticeContent::Sender => Notice { title: who.into(), body: "New message".into() },
        NoticeContent::Both => Notice { title: who.into(), body: truncate(&markdown_plain(text), BODY_MAX) },
    }
}

/// What a reminder notification says.
pub fn reminder_notice(content: NoticeContent, author: &str, text: &str) -> Notice {
    match content {
        NoticeContent::None => Notice { title: "Dissent".into(), body: "Reminder".into() },
        NoticeContent::Sender => Notice { title: "Reminder".into(), body: format!("From {author}") },
        NoticeContent::Both => Notice { title: "Reminder".into(), body: format!("{author} — {}", truncate(&markdown_plain(text), 120)) },
    }
}

/// One notification per conversation every [`NotifyGate::GAP_MS`]: a burst shows its first message only.
#[derive(Debug, Default)]
pub struct NotifyGate {
    last: HashMap<String, u64>,
}

impl NotifyGate {
    pub const GAP_MS: u64 = 5_000;

    /// Whether a notification for `key` may show at `now_ms`. Records it when it may.
    pub fn allow(&mut self, key: &str, now_ms: u64) -> bool {
        if self.last.get(key).is_some_and(|&t| now_ms.saturating_sub(t) < Self::GAP_MS) {
            return false;
        }
        self.last.insert(key.to_string(), now_ms);
        true
    }
}

/// The message sound's rules: sounds on, message sounds on, not Do Not Disturb, and at most one every
/// [`SoundGate::GAP_MS`].
#[derive(Debug, Default)]
pub struct SoundGate {
    last: Option<u64>,
}

impl SoundGate {
    pub const GAP_MS: u64 = 2_000;

    /// Whether the message sound plays at `now_ms`. Records it when it does.
    pub fn allow(&mut self, enabled: bool, messages: bool, do_not_disturb: bool, now_ms: u64) -> bool {
        if !enabled || !messages || do_not_disturb {
            return false;
        }
        if self.last.is_some_and(|t| now_ms.saturating_sub(t) < Self::GAP_MS) {
            return false;
        }
        self.last = Some(now_ms);
        true
    }
}

/// Where a clicked notification leads, from the key it carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifiedTarget {
    Channel { community: String, channel: String },
    Dm { peer: String },
    Group { id: String },
    /// `reminder:<id>`: the reminder's message.
    Reminder { id: String },
}

/// Reads a notification's key: `ch:<community>:<channel>`, `dm:<peer>`, `group:<id>` or `reminder:<id>`.
pub fn notified_target(key: &str) -> Option<NotifiedTarget> {
    let mut parts = key.split(':');
    let kind = parts.next()?;
    let a = parts.next().unwrap_or("").to_string();
    Some(match kind {
        "ch" => NotifiedTarget::Channel { community: a, channel: parts.next().unwrap_or("").to_string() },
        "group" => NotifiedTarget::Group { id: a },
        "reminder" => NotifiedTarget::Reminder { id: a },
        "dm" => NotifiedTarget::Dm { peer: a },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(kind: AlertKind, from: &str, mentions: bool) -> AlertMessage {
        AlertMessage {
            kind,
            key: "k".into(),
            id: "m".into(),
            from: from.into(),
            sender: "Ada".into(),
            place: String::new(),
            text: "hi".into(),
            mentions,
        }
    }

    fn cx<'a>(ignored: &'a [String]) -> AlertContext<'a> {
        AlertContext { me: Some("me"), ignored, do_not_disturb: false, muted: false, listed: true }
    }

    #[test]
    fn alert_rules() {
        let none: Vec<String> = vec![];
        let ignored = vec!["troll".to_string()];
        assert!(should_alert(&msg(AlertKind::Dm, "ada", false), &cx(&none)));
        assert!(!should_alert(&msg(AlertKind::Dm, "me", false), &cx(&none)), "own");
        assert!(!should_alert(&msg(AlertKind::Dm, "troll", true), &cx(&ignored)), "ignored");
        assert!(!should_alert(&msg(AlertKind::Dm, "ada", true), &AlertContext { do_not_disturb: true, ..cx(&none) }));
        assert!(!should_alert(&msg(AlertKind::Dm, "ada", false), &AlertContext { muted: true, ..cx(&none) }));
        assert!(should_alert(&msg(AlertKind::Group, "ada", true), &AlertContext { muted: true, ..cx(&none) }), "a mention alerts through a mute");
        assert!(!should_alert(&msg(AlertKind::Dm, "ada", false), &AlertContext { listed: false, ..cx(&none) }), "closed");
        assert!(should_alert(&msg(AlertKind::Channel, "ada", false), &AlertContext { listed: false, ..cx(&none) }));
        assert!(!should_alert(&msg(AlertKind::Channel, "ada", false), &AlertContext { me: None, ..cx(&none) }));
        assert!(channel_alerts_without_prefs(true, false));
        assert!(!channel_alerts_without_prefs(true, true));
        assert!(!channel_alerts_without_prefs(false, false));
    }

    #[test]
    fn a_message_alerts_once_and_the_oldest_is_forgotten() {
        let mut d = AlertDedupe::default();
        assert!(d.first("dm:a", "1"));
        assert!(!d.first("dm:a", "1"));
        assert!(d.first("dm:b", "1"));
        for k in 0..AlertDedupe::MAX {
            d.first("x", &k.to_string());
        }
        assert!(d.first("dm:a", "1"), "forgotten after 500 newer ones");
        assert!(!d.first("x", &(AlertDedupe::MAX - 1).to_string()));
    }

    #[test]
    fn notices_follow_the_content_setting() {
        assert_eq!(message_notice(NoticeContent::None, "Ada", "x"), Notice { title: "Dissent".into(), body: "New message".into() });
        assert_eq!(message_notice(NoticeContent::Sender, "Ada", "x"), Notice { title: "Ada".into(), body: "New message".into() });
        assert_eq!(message_notice(NoticeContent::Both, "Ada", "**hi** there").body, "hi there");
        let long = "a".repeat(200);
        let body = message_notice(NoticeContent::Both, "Ada", &long).body;
        assert_eq!(body.chars().count(), 140);
        assert!(body.ends_with('…'));
        assert_eq!(reminder_notice(NoticeContent::Sender, "Ada", "x").body, "From Ada");
        assert_eq!(reminder_notice(NoticeContent::Both, "Ada", "_x_").body, "Ada — x");
        assert_eq!(reminder_notice(NoticeContent::None, "Ada", "x").body, "Reminder");
        assert_eq!(notice_sender("Ada", "#general"), "Ada · #general");
        assert_eq!(notice_sender("Ada", ""), "Ada");
        assert_eq!(truncate("  ok  ", 140), "ok");
    }

    #[test]
    fn notifications_and_sounds_are_spaced() {
        let mut gate = NotifyGate::default();
        assert!(gate.allow("dm:a", 1_000));
        assert!(!gate.allow("dm:a", 5_999));
        assert!(gate.allow("dm:b", 5_999));
        assert!(gate.allow("dm:a", 6_000));
        let mut sound = SoundGate::default();
        assert!(!sound.allow(true, true, true, 0), "Do Not Disturb");
        assert!(!sound.allow(false, true, false, 0));
        assert!(sound.allow(true, true, false, 0));
        assert!(!sound.allow(true, true, false, 1_999));
        assert!(sound.allow(true, true, false, 2_000));
    }

    #[test]
    fn notified_keys_name_their_conversation() {
        assert_eq!(notified_target("ch:c:h"), Some(NotifiedTarget::Channel { community: "c".into(), channel: "h".into() }));
        assert_eq!(notified_target("dm:p"), Some(NotifiedTarget::Dm { peer: "p".into() }));
        assert_eq!(notified_target("group:g"), Some(NotifiedTarget::Group { id: "g".into() }));
        assert_eq!(notified_target("reminder:r"), Some(NotifiedTarget::Reminder { id: "r".into() }));
        assert_eq!(notified_target("other"), None);
    }
}
