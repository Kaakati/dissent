//! Authoring. Each local change becomes a signed event. Replay checks it before it is stored or sent.

use crate::attachments::Mentions;
use crate::community::Community;
use crate::engine::{clean_message, clean_name, clean_text, not_found, Engine};
use crate::error::Result;
use crate::store::append_records_deferred;
use crate::views::{ChannelInfo, EngineEvent, MessageItem, ModAction};
use crate::wire::{encode_gossip, GossipMsg};
use crate::world::World;
use dissent_events::state::ChannelSettings;
use dissent_events::{ChannelId, Event, EventBody, EventId, Hlc, Payload, Role, SealedKind, SignedEvent};
use dissent_identity::{CommunityId, RootId};
use tracing::{debug, warn};

impl Engine {
    /// Sets our display name and re-announces it in every community we belong to.
    pub async fn set_display_name(&self, name: String) -> Result<()> {
        let name = clean_name(&name)?;
        let me = self.inner.me;
        let communities: Vec<CommunityId> = {
            let mut guard = self.write();
            guard.profile_name = name.clone();
            guard.save_profile()?;
            guard
                .communities
                .values()
                .filter(|c| c.is_member(&me))
                .map(|c| c.id())
                .collect()
        };
        for id in communities {
            let join = Payload::Join {
                display_name: name.clone(),
            };
            if let Err(e) = self.author_publish(id, ChannelId::CONTROL, join).await {
                debug!(community = %id, error = %e, "could not re-announce display name");
            }
        }
        Ok(())
    }

    pub async fn create_channel(&self, community: CommunityId, name: String) -> Result<ChannelInfo> {
        let name = clean_text(&name, "channel name")?;
        let payload = Payload::ChannelCreate { name: name.clone() };
        let se = self
            .author_publish(community, ChannelId::CONTROL, payload)
            .await?;
        Ok(ChannelInfo::new(
            ChannelId(se.event.id.0),
            name,
            false,
            &ChannelSettings::default(),
        ))
    }

    pub async fn send_message(
        &self,
        community: CommunityId,
        channel: ChannelId,
        text: String,
    ) -> Result<MessageItem> {
        self.send_message_with(community, channel, text, Mentions::default()).await
    }

    /// Sends a message that mentions the people in `mentions`. The text stays plain; the list travels
    /// in the sealed payload, and each reader checks it (see `World::resolve_mentions`).
    pub async fn send_message_with(
        &self,
        community: CommunityId,
        channel: ChannelId,
        text: String,
        mentions: Mentions,
    ) -> Result<MessageItem> {
        let text = clean_message(&text)?;
        let (embeds, extras) = self.build_embeds(&text).await;
        let plain = if embeds.is_empty() && mentions.is_empty() {
            text
        } else {
            crate::attachments::pack_all_with(&text, &[], &embeds, &[], Some(&mentions), &extras)?
        };
        self.send_channel_plain(community, channel, plain).await
    }

    /// Seals a payload for a channel and publishes it. `plain` is text, or packed attachments.
    pub(crate) async fn send_channel_plain(
        &self,
        community: CommunityId,
        channel: ChannelId,
        plain: String,
    ) -> Result<MessageItem> {
        let private = self.is_private_channel(community, channel);
        let mut salt = None;
        let payload = if private {
            self.private_payload(community, channel, SealedKind::Message, &plain).await?
        } else {
            self.wait_until_sealable(community).await;
            let manifest = crate::attachments::manifest_of(&plain);
            let (kind, epoch, ciphertext) = match self.history_seal(community, &plain) {
                Some((epoch, ciphertext)) => {
                    (SealedKind::HistoryMessage, epoch, crate::attachments::wrap_manifest(&manifest, ciphertext)?)
                }
                None => {
                    let sealed = self.seal_text(community, &plain, manifest)?;
                    salt = Some(sealed.salt);
                    (SealedKind::Message, sealed.epoch, sealed.ciphertext)
                }
            };
            Payload::Sealed {
                epoch,
                kind,
                ciphertext,
            }
        };
        let se = self.author_publish(community, channel, payload).await?;
        self.store_salted_text(community, se.event.id, se.event.body.hlc, plain.clone(), salt);
        // The sender tells the seeders about the thumbnails and previews, so they keep them for members who join later.
        // A private channel's media hashes are for its readers only, so seeders are not told them.
        if !private {
            self.hint_seeders(community, crate::attachments::media_blobs(&plain));
        }
        let me = self.inner.me;
        let (attachments, mentions_me, mentions, mentions_everyone) = {
            let w = self.read();
            let (me, names, everyone) = w.communities.get(&community).map_or((false, Vec::new(), false), |c| {
                let mention_all = c
                    .state()
                    .messages
                    .get(&channel)
                    .and_then(|ms| ms.iter().find(|m| m.id == se.event.id))
                    .is_some_and(|m| m.mention_all);
                w.resolve_mentions(c, mention_all, &plain)
            });
            let server = w.communities.get(&community).map(|c| c.state().max_file_size());
            (w.attachment_views(&plain, server), me, names, everyone)
        };
        // One read guard for both fields. Two reads inside one expression hold two guards at once, and
        // a queued writer makes the second read wait for the first, which never ends.
        let (author_name, embeds) = {
            let w = self.read();
            (w.display_name(&me), crate::attachments::embed_views(&w.paths, &plain))
        };
        Ok(MessageItem {
            mentions_me,
            mentions,
            mentions_everyone,
            id: se.event.id.to_string(),
            author: me.to_string(),
            author_name,
            text: crate::attachments::text_of(&plain),
            attachments,
            embeds,
            ms: se.event.body.hlc.wall_ms,
            edited: false,
            deleted: false,
            locked: false,
            before_join: false,
            reply_to: None,
            reactions: Vec::new(),
            poll: crate::attachments::poll_of(&plain).map(|spec| crate::polls::poll_view(&me, &spec, &[], |_| String::new())),
        })
    }

    pub async fn edit_message(
        &self,
        community: CommunityId,
        channel: ChannelId,
        message: EventId,
        text: String,
    ) -> Result<()> {
        let text = clean_message(&text)?;
        self.edit_message_plain(community, channel, message, text).await
    }

    /// Replaces the sealed payload of our message `message` with `plain`, which may be packed (see `end_poll`).
    pub(crate) async fn edit_message_plain(
        &self,
        community: CommunityId,
        channel: ChannelId,
        message: EventId,
        plain: String,
    ) -> Result<()> {
        let kind = SealedKind::Edit { target: message };
        let mut salt = None;
        let payload = if self.is_private_channel(community, channel) {
            self.private_payload(community, channel, kind, &plain).await?
        } else {
            self.wait_until_sealable(community).await;
            let sealed = self.seal_text(community, &plain, Vec::new())?;
            salt = Some(sealed.salt);
            Payload::Sealed { epoch: sealed.epoch, kind, ciphertext: sealed.ciphertext }
        };
        let se = self.author_publish(community, channel, payload).await?;
        self.store_salted_text(community, message, se.event.body.hlc, plain, salt);
        Ok(())
    }

    pub async fn delete_message(
        &self,
        community: CommunityId,
        channel: ChannelId,
        message: EventId,
    ) -> Result<()> {
        let payload = Payload::Delete { target: message };
        let blobs = self.read().blobs_of_community_message(community, message);
        self.author_publish(community, channel, payload).await?;
        self.prune_thumbnails();
        self.release_blobs(blobs);
        Ok(())
    }

    pub async fn moderate(
        &self,
        community: CommunityId,
        action: ModAction,
        user: RootId,
    ) -> Result<()> {
        let payload = match action {
            ModAction::Ban => Payload::Ban { user },
            ModAction::Unban => Payload::Unban { user },
            ModAction::GrantAdmin => Payload::RoleGrant {
                user,
                role: Role::Admin,
            },
            ModAction::RevokeAdmin => Payload::RoleRevoke {
                user,
                role: Role::Admin,
            },
            ModAction::GrantModerator => Payload::RoleGrant {
                user,
                role: Role::Moderator,
            },
            ModAction::RevokeModerator => Payload::RoleRevoke {
                user,
                role: Role::Moderator,
            },
        };
        self.author_publish(community, ChannelId::CONTROL, payload)
            .await?;
        // A ban takes effect in the group at once, if this device is the committer.
        self.mls_reconcile(community).await;
        self.rotate_if_due(community).await;
        Ok(())
    }

    pub async fn claim_handle(&self, community: CommunityId, handle: String) -> Result<()> {
        let handle = clean_text(&handle, "handle")?;
        let payload = Payload::HandleClaim { handle };
        self.author_publish(community, ChannelId::CONTROL, payload)
            .await?;
        Ok(())
    }

    /// The newest `limit` messages in a channel, oldest first.
    /// The latest messages of a channel. Pictures that could not be fetched are tried again, since they are about to show.
    pub fn channel_messages(
        &self,
        community: CommunityId,
        channel: ChannelId,
        limit: usize,
    ) -> Vec<MessageItem> {
        self.retry_missed_pictures();
        self.read().message_items(&community, &channel, limit)
    }

    /// Signs a local event and checks it by replay. Stores it only if replay accepts it.
    pub(crate) fn author(
        &self,
        community: CommunityId,
        channel: ChannelId,
        payload: Payload,
    ) -> Result<SignedEvent> {
        // Read before the lock: the MLS group is never touched while the world is locked.
        let member = if dissent_events::is_member_sealable(&payload) {
            self.member_seal(community)?
        } else {
            None
        };
        // The epoch key is held by a banned device still in the group. A ban or unban hides nothing from them.
        let moderation = matches!(payload, Payload::Ban { .. } | Payload::Unban { .. });
        if member.is_some() && !moderation && self.banned_device_in_group(community) {
            return Err(crate::error::CoreError::Invalid("a banned member could not be removed from this server yet, so this was not sent: try again in a moment".into()));
        }
        let mut guard = self.write();
        let World {
            paths,
            communities,
            access,
            ..
        } = &mut *guard;
        let c = communities
            .get_mut(&community)
            .ok_or_else(|| not_found(&community))?;
        // Stamp above every stored event, so the new event sorts last and replay can check it.
        let mut hlc = self.stamp();
        if let Some(max) = c.max_hlc() {
            if hlc <= max {
                hlc = Hlc {
                    wall_ms: max.wall_ms,
                    counter: max.counter.saturating_add(1),
                };
            }
        }
        let mut body = EventBody {
            community,
            channel,
            author: self.inner.me,
            device: self.inner.identity.device_id(),
            parents: c.heads(),
            hlc,
            payload,
        };
        // Control payloads are sealed under the epoch key while member-only control is on, and under
        // the current secret otherwise. Without a key, nothing is sent.
        if dissent_events::is_sealable(&body.payload) {
            // A private channel's name and readers, the channel order and the seeder setting are carried, under
            // the same seal as the other control, so a client from before them shows them as locked.
            let carried = matches!(
                body.payload,
                Payload::ChannelCreatePrivate { .. }
                    | Payload::ChannelAccess { .. }
                    | Payload::ChannelOrder { .. }
                    | Payload::SeederForwardsCalls { .. }
                    | Payload::StorageGrant { .. }
                    | Payload::HistorySupport { .. }
                    | Payload::ChannelLayout { .. }
                    | Payload::ProfileThemeSet { .. }
                    | Payload::AvatarDecorationSet { .. }
                    | Payload::ServerFileSizeLimit { .. }
            ) || dissent_events::is_roles_payload(&body.payload)
                || dissent_events::is_files_payload(&body.payload);
            body.payload = match &member {
                Some((epoch, keys)) => dissent_events::seal_member(keys, *epoch, &body)?,
                None => {
                    let keys = access.get(&community).ok_or_else(|| not_found(&community))?;
                    let sealed = dissent_events::seal(&keys.secret, keys.generation, &body)?;
                    if carried {
                        dissent_events::carry_sealed(&sealed)?
                    } else {
                        sealed
                    }
                }
            };
        }
        let event = Event::sign(body, &self.inner.identity.device);
        let se = SignedEvent {
            event,
            cert: self.inner.identity.cert.clone(),
        };
        let stored = c.author(se.clone())?;
        append_records_deferred(&paths.events_log(&community), &stored, &self.inner.dirty_logs)?;
        Ok(se)
    }

    /// Authors an event, then emits it locally and broadcasts it to the community.
    pub(crate) async fn author_publish(
        &self,
        community: CommunityId,
        channel: ChannelId,
        payload: Payload,
    ) -> Result<SignedEvent> {
        let access_changed = matches!(payload, Payload::ChannelAccess { .. });
        let se = self.author(community, channel, payload)?;
        if access_changed {
            self.inner.access_changed.notify_waiters();
        }
        self.publish(community, &se).await;
        Ok(se)
    }

    /// Emits a stored event locally and broadcasts it on the community topic.
    pub(crate) async fn publish(&self, community: CommunityId, se: &SignedEvent) {
        let notice = match self.read().communities.get(&community) {
            Some(c) => private_notice(&community, c, &se.event),
            None => None,
        };
        self.emit(notice.unwrap_or_else(|| event_for(&community, &se.event)));
        let sender = self
            .read()
            .communities
            .get(&community)
            .and_then(|c| c.sender.clone());
        if let Some(sender) = sender {
            match encode_gossip(&GossipMsg::Event(Box::new(se.clone()))) {
                Ok(bytes) => {
                    if let Err(e) = sender.broadcast(bytes).await {
                        warn!(community = %community, error = %e, "event not sent on gossip; peers fetch it on their next sync");
                    }
                }
                Err(e) => warn!(community = %community, error = %e, "could not encode event"),
            }
        }
    }
}

/// The notice for a private-channel message, which is stored as a carrier, so its kind is read from the opened
/// event. It is a new message only when this device can read it now. A member without the channel key for its
/// generation gets no alert and no view change. A carried public-channel message (a poll vote) changes the
/// messages, and never alerts. None for any other event.
pub(crate) fn private_notice(community: &CommunityId, c: &Community, ev: &Event) -> Option<EngineEvent> {
    if !matches!(ev.body.payload, Payload::SealedControl { generation: dissent_events::CARRIER_GENERATION, .. }) {
        return None;
    }
    let opened = c.open(ev).ok()?;
    if let Payload::Sealed { .. } = &opened.body.payload {
        return Some(EngineEvent::MessagesChanged {
            community_id: community.to_string(),
            channel_id: opened.body.channel.to_string(),
        });
    }
    let Payload::PrivateSealed {
        kind,
        generation,
        ciphertext,
    } = &opened.body.payload
    else {
        return None;
    };
    let channel = opened.body.channel;
    let aad = dissent_events::private_aad(community, &channel, *generation, &opened.body.author);
    let readable = c
        .private_keys
        .get(&(channel, *generation))
        .copied()
        .is_some_and(|key| dissent_events::open_private_text(&key, &aad, ciphertext).is_some());
    let community_id = community.to_string();
    let channel_id = channel.to_string();
    Some(if !readable {
        EngineEvent::CommunityUpdated { community_id }
    } else if matches!(kind, SealedKind::Message | SealedKind::Reply { .. }) {
        EngineEvent::Message { community_id, channel_id }
    } else {
        EngineEvent::MessagesChanged { community_id, channel_id }
    })
}

/// The notification for a stored event. Channel content is a `Message`, anything else is a `CommunityUpdated`.
pub(crate) fn event_for(community: &CommunityId, ev: &Event) -> EngineEvent {
    let community_id = community.to_string();
    let channel_id = ev.body.channel.to_string();
    match ev.body.payload {
        // A new message, or a reply to one. Only these alert.
        Payload::Message { .. }
        | Payload::Reply { .. }
        | Payload::Sealed {
            kind: SealedKind::Message | SealedKind::HistoryMessage | SealedKind::Reply { .. },
            ..
        } => EngineEvent::Message { community_id, channel_id },
        // A change to a message that exists. Views re-read it, but a repeat must not alert again.
        Payload::Edit { .. }
        | Payload::Delete { .. }
        | Payload::Sealed {
            kind: SealedKind::Edit { .. } | SealedKind::React { .. } | SealedKind::Unreact { .. } | SealedKind::Vote { .. },
            ..
        } => EngineEvent::MessagesChanged { community_id, channel_id },
        _ => EngineEvent::CommunityUpdated { community_id },
    }
}
