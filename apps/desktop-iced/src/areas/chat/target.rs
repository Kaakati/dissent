//! Which conversation the chat shows, and every engine call for it. A server channel, a direct conversation and a
//! group take different engine calls with the same meaning (`lib/chat-actions.ts` switches the same way); this is the
//! one place that switches, so the rest of the area never asks which kind it has.

use std::path::PathBuf;

use dissent_core::{ChannelId, CommunityId, ConvId, Engine, EventId, Mentions, OutgoingFile, PollDraft, RootId, TypingTarget};
use dissent_ui_model::links::MessagePlace;
use dissent_ui_model::unread;

use super::item::Item;

/// An open conversation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Channel { community: String, channel: String },
    /// A direct conversation, by the other person's root id.
    Dm { peer: String },
    Group { id: String },
}

fn parse<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad id {s}"))
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The engine form of a channel target.
fn ids(community: &str, channel: &str) -> Result<(CommunityId, ChannelId), String> {
    Ok((parse(community)?, parse(channel)?))
}

impl Target {
    /// The unread and read-marker key (`ch:<community>:<channel>`, `dm:<peer>`, `group:<id>`).
    pub fn key(&self) -> String {
        match self {
            Self::Channel { community, channel } => unread::channel_key(community, channel),
            Self::Dm { peer } => format!("dm:{peer}"),
            Self::Group { id } => format!("group:{id}"),
        }
    }

    pub fn community(&self) -> Option<&str> {
        match self {
            Self::Channel { community, .. } => Some(community),
            _ => None,
        }
    }

    pub fn is_channel(&self) -> bool {
        matches!(self, Self::Channel { .. })
    }

    /// Where a message link to a message here points.
    pub fn place(&self) -> MessagePlace {
        match self {
            Self::Channel { community, channel } => MessagePlace::Channel { community: community.clone(), channel: channel.clone() },
            Self::Dm { peer } => MessagePlace::Dm { peer: peer.clone() },
            Self::Group { id } => MessagePlace::Group { group: id.clone() },
        }
    }

    /// The target a message link names.
    pub fn of_place(place: &MessagePlace) -> Self {
        match place {
            MessagePlace::Channel { community, channel } => Self::Channel { community: community.clone(), channel: channel.clone() },
            MessagePlace::Dm { peer } => Self::Dm { peer: peer.clone() },
            MessagePlace::Group { group } => Self::Group { id: group.clone() },
        }
    }

    pub fn typing(&self) -> Result<TypingTarget, String> {
        Ok(match self {
            Self::Channel { community, channel } => {
                let (community, channel) = ids(community, channel)?;
                TypingTarget::Channel { community, channel }
            }
            Self::Dm { peer } => TypingTarget::Dm(parse(peer)?),
            Self::Group { id } => TypingTarget::Group(parse(id)?),
        })
    }

    /// Whether an engine event's typing target is this conversation.
    pub fn is_typing_target(&self, target: &TypingTarget) -> bool {
        self.typing().is_ok_and(|t| t == *target)
    }

    /// The page of `limit` messages before `before` (the newest with `None`), oldest first. Blocking: run it on the
    /// blocking pool (`store::fetch`).
    pub fn page(&self, engine: &Engine, before: Option<&str>, limit: usize) -> Result<Vec<Item>, String> {
        Ok(match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.channel_messages_before(c, ch, before, limit).into_iter().map(Item::from).collect()
            }
            Self::Dm { peer } => engine.dm_messages_before(parse(peer)?, before, limit).into_iter().map(Item::from).collect(),
            Self::Group { id } => engine.group_messages_before(parse(id)?, before, limit).into_iter().map(Item::from).collect(),
        })
    }

    /// Sends text, as a reply to `reply_to` when set. Returns the sent message's id.
    pub async fn send(&self, engine: Engine, text: String, reply_to: Option<String>, mentions: Mentions) -> Result<String, String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                let sent = match reply_to {
                    Some(r) => engine.send_reply_with(c, ch, parse::<EventId>(&r)?, text, mentions).await,
                    None => engine.send_message_with(c, ch, text, mentions).await,
                };
                sent.map(|m| m.id).map_err(err)
            }
            Self::Dm { peer } => {
                let peer: RootId = parse(peer)?;
                let sent = match reply_to {
                    Some(r) => engine.dm_reply_with(peer, &r, text, mentions).await,
                    None => engine.send_dm_with(peer, text, mentions).await,
                };
                sent.map(|m| m.id).map_err(err)
            }
            Self::Group { id } => {
                let conv: ConvId = parse(id)?;
                let sent = match reply_to {
                    Some(r) => engine.conv_reply_with(conv, &r, text, mentions).await,
                    None => engine.send_to_conversation_with(conv, text, mentions).await,
                };
                sent.map(|m| m.id).map_err(err)
            }
        }
    }

    /// Sends files with a caption. A channel's files are seeded by this device, as the web UI sends them.
    pub async fn send_files(&self, engine: Engine, files: Vec<OutgoingFile>, text: String, mentions: Mentions) -> Result<String, String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.send_files_with_options(c, ch, files, text, true, mentions).await.map(|m| m.id).map_err(err)
            }
            Self::Dm { peer } => engine.send_dm_files_with(parse(peer)?, files, text).await.map(|m| m.id).map_err(err),
            Self::Group { id } => engine.send_conversation_files_with(parse(id)?, files, text).await.map(|m| m.id).map_err(err),
        }
    }

    pub async fn edit(&self, engine: Engine, id: String, text: String) -> Result<(), String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.edit_message(c, ch, parse(&id)?, text).await.map_err(err)
            }
            Self::Dm { peer } => engine.dm_edit(parse(peer)?, &id, text).await.map(|_| ()).map_err(err),
            Self::Group { id: g } => engine.conv_edit(parse(g)?, &id, text).await.map(|_| ()).map_err(err),
        }
    }

    pub async fn delete(&self, engine: Engine, id: String) -> Result<(), String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.delete_message(c, ch, parse(&id)?).await.map_err(err)
            }
            Self::Dm { peer } => engine.dm_delete(parse(peer)?, &id).await.map_err(err),
            Self::Group { id: g } => engine.conv_delete(parse(g)?, &id).await.map_err(err),
        }
    }

    /// Adds the reaction (`on`) or takes it back.
    pub async fn react(&self, engine: Engine, id: String, emoji: String, on: bool) -> Result<(), String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                let target: EventId = parse(&id)?;
                if on { engine.react(c, ch, target, emoji).await } else { engine.unreact(c, ch, target, emoji).await }.map_err(err)
            }
            Self::Dm { peer } => engine.dm_react(parse(peer)?, &id, emoji, on).await.map_err(err),
            Self::Group { id: g } => engine.conv_react(parse(g)?, &id, emoji, on).await.map_err(err),
        }
    }

    /// Asks a poll here. Returns the poll message's id.
    pub async fn send_poll(&self, engine: Engine, draft: PollDraft) -> Result<String, String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.send_poll(c, ch, draft).await.map(|m| m.id).map_err(err)
            }
            Self::Dm { peer } => engine.dm_send_poll(parse(peer)?, draft).await.map(|m| m.id).map_err(err),
            Self::Group { id } => engine.conv_send_poll(parse(id)?, draft).await.map(|m| m.id).map_err(err),
        }
    }

    /// Votes on the poll `id` with the answers at `choices`. None withdraws the vote.
    pub async fn vote_poll(&self, engine: Engine, id: String, choices: Vec<u8>) -> Result<(), String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.vote_poll(c, ch, parse(&id)?, choices).await.map_err(err)
            }
            Self::Dm { peer } => engine.dm_vote_poll(parse(peer)?, &id, choices).await.map_err(err),
            Self::Group { id: g } => engine.conv_vote_poll(parse(g)?, &id, choices).await.map_err(err),
        }
    }

    /// Ends our own poll `id` now.
    pub async fn end_poll(&self, engine: Engine, id: String) -> Result<(), String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.end_poll(c, ch, parse(&id)?).await.map_err(err)
            }
            Self::Dm { peer } => engine.dm_end_poll(parse(peer)?, &id).await.map_err(err),
            Self::Group { id: g } => engine.conv_end_poll(parse(g)?, &id).await.map_err(err),
        }
    }

    /// Starts the download of one attachment. `anyway` goes past this device's download limit.
    pub async fn download(&self, engine: Engine, message: String, attachment: String, anyway: bool) -> Result<(), String> {
        let community = self.community().map(parse::<CommunityId>).transpose()?;
        engine.download_attachment_with(community, message, attachment, anyway).await.map(|_| ()).map_err(err)
    }

    /// Marks the conversation read in the engine (its counts clear), and a channel's mentions with it.
    pub fn mark_read(&self, engine: &Engine) -> Result<(), String> {
        engine.mark_read(self.key()).map_err(err)?;
        if let Self::Channel { community, channel } = self {
            let (c, ch) = ids(community, channel)?;
            engine.mark_mentions_read(c, ch).map_err(err)?;
        }
        Ok(())
    }

    /// Pins or unpins a message. Channels only: pins stay on this device.
    pub fn pin(&self, engine: &Engine, id: &str, pinned: bool) -> Result<(), String> {
        match self {
            Self::Channel { community, channel } => {
                let (c, ch) = ids(community, channel)?;
                engine.pin_message(c, ch, parse(id)?, pinned).map_err(err)
            }
            _ => Err("only channel messages can be pinned".into()),
        }
    }

    /// The ids of the pinned messages, oldest first. Empty outside channels.
    pub fn pinned(&self, engine: &Engine) -> Vec<String> {
        match self {
            Self::Channel { community, channel } => match ids(community, channel) {
                Ok((c, ch)) => engine.pinned_messages(c, ch).into_iter().map(|m| m.id).collect(),
                Err(_) => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The reference a bookmark keeps for a message here.
    pub fn bookmark_ref(&self, item: &Item, author_name: &str) -> dissent_core::MessageRef {
        let (community, channel, peer) = match self {
            Self::Channel { community, channel } => (Some(community.clone()), Some(channel.clone()), None),
            Self::Dm { peer } => (None, None, Some(peer.clone())),
            Self::Group { .. } => (None, None, None),
        };
        dissent_core::MessageRef {
            community,
            channel,
            peer,
            message_id: item.id.clone(),
            text: item.text.clone(),
            author_name: author_name.to_string(),
            ms: item.ms,
        }
    }
}

/// A file staged in the composer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    pub path: PathBuf,
    pub name: String,
    pub size: Option<u64>,
    pub mime: String,
}

impl Staged {
    pub fn of(picked: dissent_app::attachments::PickedFile) -> Self {
        Self { path: PathBuf::from(picked.path), name: picked.name, size: Some(picked.size), mime: picked.mime }
    }

    /// Describes a dropped or picked path; a folder or a missing file is refused with its reason.
    pub fn describe(path: &std::path::Path) -> Result<Self, String> {
        dissent_app::attachments::describe(path).map(Self::of).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_the_web_ui() {
        let ch = Target::Channel { community: "c".into(), channel: "x".into() };
        assert_eq!(ch.key(), unread::channel_key("c", "x"));
        assert_eq!(Target::Dm { peer: "p".into() }.key(), "dm:p");
        assert_eq!(Target::Group { id: "g".into() }.key(), "group:g");
        assert_eq!(Target::of_place(&ch.place()), ch);
    }
}
