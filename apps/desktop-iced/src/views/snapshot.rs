//! The engine state the shell shows besides the store's lists, read in one go off the UI thread: each server's
//! preferences, the pinned conversations, the call, the own status, and which text channels have unread messages.

use std::collections::{BTreeMap, BTreeSet};

use dissent_core::{CallView, ChannelId, CommunityId, Engine, ServerPrefs, Status};
use dissent_ui_model::unread::channel_key;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub prefs: BTreeMap<String, ServerPrefs>,
    pub pinned: Vec<String>,
    pub call: Option<CallView>,
    pub status: Option<(Status, Option<u64>)>,
    /// `ch:<community>:<channel>` keys of text channels whose newest message, from someone else, is after the read
    /// marker.
    pub unread: BTreeSet<String>,
    pub me: String,
}

impl Snapshot {
    pub fn prefs(&self, community: &str) -> ServerPrefs {
        self.prefs.get(community).copied().unwrap_or_default()
    }

    pub fn server_muted(&self, community: &str, now: u64) -> bool {
        self.prefs(community).is_muted(now)
    }

    pub fn server_unread(&self, community: &str) -> bool {
        let prefix = format!("ch:{community}:");
        self.unread.range(prefix.clone()..).next().is_some_and(|k| k.starts_with(&prefix))
    }

    pub fn pinned(&self, key: &str) -> bool {
        self.pinned.iter().any(|p| p == key)
    }
}

/// Reads everything. Blocking: run it through `store::fetch`.
pub fn read(engine: &Engine) -> Snapshot {
    let me = engine.me().root_id;
    let markers = engine.read_markers();
    let mut s = Snapshot { pinned: engine.pinned_conversations(), call: engine.call_state(), status: Some(engine.status()), me, ..Snapshot::default() };
    for c in engine.communities() {
        let Ok(cid) = c.id.parse::<CommunityId>() else { continue };
        s.prefs.insert(c.id.clone(), engine.server_prefs(cid));
        let Ok(view) = engine.community_view(cid) else { continue };
        for ch in view.channels.iter().filter(|ch| !ch.voice) {
            let Ok(chid) = ch.id.parse::<ChannelId>() else { continue };
            let key = channel_key(&c.id, &ch.id);
            let Some(newest) = engine.channel_messages(cid, chid, 1).pop() else { continue };
            if newest.author != s.me && newest.ms > markers.get(&key).copied().unwrap_or(0) {
                s.unread.insert(key);
            }
        }
    }
    s
}
