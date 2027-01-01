//! One message as the chat lays it out, whichever conversation it came from (`chat/use-chat-view.ts`): a channel's
//! `MessageItem` and a conversation's `DmItem` become the same `Item`. A conversation's items carry no author name; the
//! view names them from the conversation's members.

use std::hash::{Hash, Hasher};

use dissent_core::{AttachmentView, DmItem, MentionView, MessageItem, PollView, ReactionView, ReplyPreview};
use dissent_ui_model::history::HasId;

/// A message this device is sending: shown at once, under the conversation, until the engine lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Local {
    /// The send is on its way. `local` is the row's own id until the engine names the message.
    Sending { local: u64 },
    /// The engine took it; it shows until the next read lists `id`.
    Sent { local: u64, id: String },
}

/// A link preview under a message (dissent-core's `EmbedView`, which it does not export by name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub url: String,
    pub site: String,
    pub title: String,
    pub description: Option<String>,
    /// The picture, as a local path, once it is on this device.
    pub image: Option<String>,
    /// The site's colour, `#rrggbb`.
    pub theme: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: String,
    pub author: String,
    /// Empty for a conversation's messages: the view names the author from the members.
    pub author_name: String,
    pub text: String,
    pub ms: u64,
    pub edited: bool,
    pub deleted: bool,
    pub locked: bool,
    pub before_join: bool,
    pub reply_to: Option<ReplyPreview>,
    pub reactions: Vec<ReactionView>,
    pub attachments: Vec<AttachmentView>,
    pub embeds: Vec<Preview>,
    pub mentions_me: bool,
    pub mentions: Vec<MentionView>,
    pub mentions_everyone: bool,
    /// A direct message still in the outbox.
    pub pending: bool,
    /// `sending`, `sent_direct`, `queued_inbox`, `delivered` or `failed`; empty for a channel message.
    pub delivery: String,
    pub failed_reason: Option<String>,
    pub retryable: bool,
    /// A line this device wrote itself (a missed call), shown as a quiet notice.
    pub notice: Option<String>,
    pub local: Option<Local>,
    /// The poll this message asks, with its votes so far. Its question is also `text`.
    pub poll: Option<PollView>,
}

impl Item {
    /// A message known only from a bookmark (it has since been deleted or isn't loaded): its author, text and time.
    pub fn saved(id: impl Into<String>, author: impl Into<String>, author_name: impl Into<String>, text: impl Into<String>, ms: u64) -> Self {
        Self { id: id.into(), author: author.into(), author_name: author_name.into(), text: text.into(), ms, ..Self::default() }
    }
}

impl HasId for Item {
    fn id(&self) -> &str {
        &self.id
    }
}

impl From<MessageItem> for Item {
    fn from(m: MessageItem) -> Self {
        Self {
            id: m.id,
            author: m.author,
            author_name: m.author_name,
            text: m.text,
            ms: m.ms,
            edited: m.edited,
            deleted: m.deleted,
            locked: m.locked,
            before_join: m.before_join,
            reply_to: m.reply_to,
            reactions: m.reactions,
            attachments: m.attachments,
            embeds: m.embeds.into_iter().map(|e| Preview { url: e.embed.url, site: e.embed.site, title: e.embed.title, description: e.embed.description, image: e.image, theme: e.theme }).collect(),
            mentions_me: m.mentions_me,
            mentions: m.mentions,
            mentions_everyone: m.mentions_everyone,
            pending: false,
            delivery: String::new(),
            failed_reason: None,
            retryable: false,
            notice: None,
            local: None,
            poll: m.poll,
        }
    }
}

impl From<DmItem> for Item {
    fn from(m: DmItem) -> Self {
        Self {
            id: m.id,
            author: m.from,
            author_name: String::new(),
            text: m.text,
            ms: m.ms,
            edited: m.edited,
            deleted: m.deleted,
            locked: false,
            before_join: false,
            reply_to: m.reply_to,
            reactions: m.reactions,
            attachments: m.attachments,
            embeds: m.embeds.into_iter().map(|e| Preview { url: e.embed.url, site: e.embed.site, title: e.embed.title, description: e.embed.description, image: e.image, theme: e.theme }).collect(),
            mentions_me: m.mentions_me,
            mentions: m.mentions,
            mentions_everyone: false,
            pending: m.pending,
            failed_reason: m.reason,
            retryable: m.retryable,
            notice: m.notice,
            delivery: m.delivery,
            local: None,
            poll: m.poll,
        }
    }
}

impl Item {
    /// Whether `listed`, a message the engine lists, is this send on its way: the same author (when known), the same
    /// text (or the files of a files-only send) and a time close to the send's.
    pub fn is_listed_as(&self, listed: &Item) -> bool {
        const CLOSE_MS: u64 = 60_000;
        let author = self.author.is_empty() || self.author == listed.author;
        let text = listed.text == self.text || (!listed.attachments.is_empty() && self.text == files_label(listed.attachments.len()));
        author && text && self.ms.abs_diff(listed.ms) <= CLOSE_MS
    }

    /// A message of ours on its way, shown until the engine lists it.
    pub fn sending(local: u64, author: &str, text: String, now_ms: u64, reply_to: Option<ReplyPreview>) -> Self {
        Self {
            id: format!("local-{local}"),
            author: author.to_string(),
            author_name: String::new(),
            text,
            ms: now_ms,
            edited: false,
            deleted: false,
            locked: false,
            before_join: false,
            reply_to,
            reactions: Vec::new(),
            attachments: Vec::new(),
            embeds: Vec::new(),
            mentions_me: false,
            mentions: Vec::new(),
            mentions_everyone: false,
            pending: true,
            delivery: "sending".into(),
            failed_reason: None,
            retryable: false,
            notice: None,
            local: Some(Local::Sending { local }),
            poll: None,
        }
    }

    /// The engine refused a message we sent, and it can be sent again.
    pub fn failed(&self) -> bool {
        self.delivery == "failed"
    }

    /// Everything the row shows, folded into one number, so a row is laid out again only when it changes.
    pub fn version(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&self.id, &self.text, self.edited, self.deleted, self.locked, self.pending, &self.delivery, self.retryable).hash(&mut h);
        (&self.author_name, self.mentions_me, self.mentions_everyone, &self.notice, &self.local).hash(&mut h);
        if let Some(r) = &self.reply_to {
            (&r.id, &r.author_name, &r.text, r.locked).hash(&mut h);
        }
        for r in &self.reactions {
            (&r.emoji, r.count, r.me, &r.names).hash(&mut h);
        }
        for a in &self.attachments {
            (&a.id, &a.state, (a.progress * 1000.0) as u32, &a.local_path, &a.error, &a.over_limit, &a.transfer_id).hash(&mut h);
            a.thumb.as_ref().map(|t| (&t.state, &t.path)).hash(&mut h);
            a.danger.map(|d| format!("{d:?}")).hash(&mut h);
            a.upload.as_ref().map(|u| (u.sending_to, (u.progress * 1000.0) as u32, u.rate_bps / 1024, u.delivered)).hash(&mut h);
        }
        for e in &self.embeds {
            (&e.url, &e.title, &e.image).hash(&mut h);
        }
        for m in &self.mentions {
            (&m.id, &m.display_name).hash(&mut h);
        }
        self.poll.hash(&mut h);
        h.finish()
    }
}

impl Hash for Local {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::Sending { local } => (0u8, local).hash(state),
            Self::Sent { local, id } => (1u8, local, id).hash(state),
        }
    }
}

/// What a files-only send shows until the engine lists it.
pub fn files_label(n: usize) -> String {
    format!("Sending {n} files…")
}
