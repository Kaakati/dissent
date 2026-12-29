//! The engine reads behind an alert, run off the UI thread: an engine event names a conversation, not a message, so
//! the newest message is read and turned into a `dissent_ui_model::alerts::AlertMessage` (the web UI's
//! `alertForChannelMessage`, `alertForDm`, `alertForGroup`).

use dissent_core::{ChannelId, CommunityId, ConvId, Engine, Reminder, RootId, Status};
use dissent_ui_model::alerts::{AlertKind, AlertMessage};
use dissent_ui_model::unread::channel_key;

/// A conversation that may have a new message to alert on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Channel { community: String, channel: String },
    Dm { peer: String },
    Group { id: String },
    Reminder(Box<Reminder>),
}

/// A due reminder's notification parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReminderInfo {
    pub id: String,
    pub author: String,
    pub text: String,
}

/// One message to decide on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub message: AlertMessage,
    /// For a DM or group: still listed in the sidebar (a closed one never alerts).
    pub listed: bool,
    pub reminder: Option<ReminderInfo>,
}

/// A batch of checks, with what the rules need to know about the user at the time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub me: String,
    pub dnd: bool,
    pub candidates: Vec<Candidate>,
}

/// Reads every check. Blocking: run it on the blocking pool (`store::fetch`).
pub fn run(engine: &Engine, checks: &[Check]) -> Batch {
    let me = engine.me().root_id;
    let dnd = engine.status().0 == Status::Dnd;
    let needs_list = checks.iter().any(|c| matches!(c, Check::Dm { .. } | Check::Group { .. }));
    let listed = if needs_list { engine.sidebar_conversations() } else { Vec::new() };
    let candidates = checks.iter().filter_map(|c| one(engine, &me, &listed, c)).collect();
    Batch { me, dnd, candidates }
}

fn one(engine: &Engine, me: &str, listed: &[dissent_core::ConversationSummary], check: &Check) -> Option<Candidate> {
    match check {
        Check::Channel { community, channel } => {
            let (cid, chid) = (community.parse::<CommunityId>().ok()?, channel.parse::<ChannelId>().ok()?);
            let latest = engine.channel_messages(cid, chid, 1).pop()?;
            let mentioned = latest.mentions_me;
            let by_name = mentioned && latest.mentions.iter().any(|m| m.id == me);
            if !engine.server_alerts(cid, mentioned, by_name) {
                return None;
            }
            let view = engine.community_view(cid).ok()?;
            let info = view.channels.iter().find(|c| &c.id == channel);
            // A voice channel shows no text, so a message there could not be read: it alerts no one.
            if info.is_some_and(|c| c.voice) {
                return None;
            }
            Some(Candidate {
                message: AlertMessage {
                    kind: AlertKind::Channel,
                    key: channel_key(community, channel),
                    id: latest.id,
                    from: latest.author,
                    sender: latest.author_name,
                    place: info.map_or_else(String::new, |c| format!("#{}", c.name)),
                    text: latest.text,
                    mentions: mentioned,
                },
                listed: true,
                reminder: None,
            })
        }
        Check::Dm { peer } => {
            let root = peer.parse::<RootId>().ok()?;
            let latest = engine.dm_messages(root, 1).pop()?;
            let conv = listed.iter().find(|c| c.kind == "dm" && &c.peer == peer);
            if latest.notice.is_some() {
                return None;
            }
            Some(Candidate {
                message: AlertMessage {
                    kind: AlertKind::Dm,
                    key: format!("dm:{peer}"),
                    id: latest.id,
                    from: latest.from,
                    sender: conv.map_or_else(String::new, |c| c.display_name.clone()),
                    place: String::new(),
                    text: latest.text,
                    mentions: latest.mentions_me,
                },
                listed: conv.is_some(),
                reminder: None,
            })
        }
        Check::Group { id } => {
            let conv_id = id.parse::<ConvId>().ok()?;
            let latest = engine.conversation_messages(conv_id, 1).pop()?;
            // Membership and call lines are not messages.
            if latest.notice.is_some() {
                return None;
            }
            let conv = listed.iter().find(|c| c.kind == "group" && &c.id == id);
            let sender = conv
                .and_then(|c| c.members.iter().find(|m| m.root_id == latest.from))
                .map_or_else(|| "Someone".to_string(), |m| m.display_name.clone());
            Some(Candidate {
                message: AlertMessage {
                    kind: AlertKind::Group,
                    key: format!("group:{id}"),
                    id: latest.id,
                    from: latest.from,
                    sender,
                    place: conv.map_or_else(String::new, |c| c.name.clone()),
                    text: latest.text,
                    mentions: latest.mentions_me,
                },
                listed: conv.is_some(),
                reminder: None,
            })
        }
        Check::Reminder(r) => Some(reminder(r)),
    }
}

/// A reminder's candidate: keyed by its message's conversation, so a click opens it and its mute holds it back.
pub fn reminder(r: &Reminder) -> Candidate {
    let m = &r.message;
    let key = match (&m.community, &m.channel, &m.peer) {
        (Some(c), Some(ch), _) => channel_key(c, ch),
        (_, _, Some(p)) => format!("dm:{p}"),
        _ => format!("reminder:{}", r.id),
    };
    Candidate {
        message: AlertMessage {
            kind: if m.peer.is_some() { AlertKind::Dm } else { AlertKind::Channel },
            key,
            id: m.message_id.clone(),
            from: String::new(),
            sender: m.author_name.clone(),
            place: String::new(),
            text: m.text.clone(),
            mentions: false,
        },
        listed: true,
        reminder: Some(ReminderInfo { id: r.id.clone(), author: m.author_name.clone(), text: m.text.clone() }),
    }
}
