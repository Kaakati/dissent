//! Saved messages and reminders (`components/saved/saved-page.tsx`). Local only: nothing here is sent. Each bookmark
//! keeps the text, author and time it was saved with; the page shows those, with where the message is, Jump and
//! Remove. Reminders not yet due are listed with Cancel (the web UI had no list; the engine has one).

use std::collections::HashMap;

use dissent_core::{Engine, MessageRef};
use dissent_ui_model::links::MessagePlace;

/// One saved message or reminder, ready to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The bookmark's key, or the reminder's id.
    pub id: String,
    pub place: Option<MessagePlace>,
    pub message_id: String,
    /// "#general · Book Club", or the person's or group's name.
    pub where_label: String,
    pub author: String,
    pub text: String,
    pub ms: u64,
    /// When it was saved, or when the reminder is due.
    pub when_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// Newest first.
    pub bookmarks: Vec<Row>,
    /// Soonest first.
    pub reminders: Vec<Row>,
}

/// Names of the places messages live in, read once per page load.
struct Names {
    servers: HashMap<String, String>,
    channels: HashMap<(String, String), String>,
    convs: HashMap<String, (String, bool)>,
}

impl Names {
    fn read(engine: &Engine) -> Self {
        let servers = engine.communities().into_iter().map(|c| (c.id, c.name)).collect();
        let convs = engine
            .conversations()
            .into_iter()
            .map(|c| {
                let group = c.kind == "group";
                let name = if !c.display_name.is_empty() { c.display_name } else { c.name };
                (if group { c.id } else { c.peer }, (name, group))
            })
            .collect();
        Self { servers, channels: HashMap::new(), convs }
    }

    fn channel(&mut self, engine: &Engine, community: &str, channel: &str) -> String {
        let key = (community.to_string(), channel.to_string());
        if !self.channels.contains_key(&key) {
            if let Ok(view) = community.parse().map_err(|_| ()).and_then(|id| engine.community_view(id).map_err(|_| ())) {
                for c in view.channels {
                    self.channels.insert((community.to_string(), c.id), c.name);
                }
            }
        }
        self.channels.get(&key).cloned().unwrap_or_default()
    }

    fn place(&mut self, engine: &Engine, m: &MessageRef) -> (Option<MessagePlace>, String) {
        if let (Some(community), Some(channel)) = (&m.community, &m.channel) {
            let name = self.channel(engine, community, channel);
            let server = self.servers.get(community).cloned().unwrap_or_default();
            let label = match (name.is_empty(), server.is_empty()) {
                (false, false) => format!("#{name} · {server}"),
                (false, true) => format!("#{name}"),
                (true, false) => server,
                (true, true) => "A server channel".into(),
            };
            return (Some(MessagePlace::Channel { community: community.clone(), channel: channel.clone() }), label);
        }
        let Some(peer) = &m.peer else { return (None, String::new()) };
        // A peer is a group when one of the conversations is that group.
        match self.convs.get(peer) {
            Some((name, true)) => (Some(MessagePlace::Group { group: peer.clone() }), name.clone()),
            Some((name, false)) => (Some(MessagePlace::Dm { peer: peer.clone() }), name.clone()),
            None => (Some(MessagePlace::Dm { peer: peer.clone() }), peer.chars().take(8).collect()),
        }
    }
}

impl Saved {
    /// Reads the bookmarks and reminders. Blocking: run it on the blocking pool.
    pub fn read(engine: &Engine) -> Self {
        let mut names = Names::read(engine);
        let mut row = |id: String, m: &MessageRef, when_ms: u64| {
            let (place, where_label) = names.place(engine, m);
            Row { id, place, message_id: m.message_id.clone(), where_label, author: m.author_name.clone(), text: m.text.clone(), ms: m.ms, when_ms }
        };
        let mut bookmarks: Vec<Row> = engine.list_bookmarks().into_iter().map(|b| row(b.key, &b.message, b.saved_ms)).collect();
        bookmarks.sort_by_key(|r| std::cmp::Reverse(r.when_ms));
        let reminders = engine.list_reminders().into_iter().map(|r| row(r.id, &r.message, r.at_ms)).collect();
        Self { bookmarks, reminders }
    }
}

/// "Oct 29, 2026 14:05" in local time.
pub fn when(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %Y %H:%M").to_string())
        .unwrap_or_default()
}
