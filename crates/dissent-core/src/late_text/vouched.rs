//! Committed text from any member. A message whose author put a commitment to its text in the signed header
//! (`text_commit`) can be resent by any member that opened it and kept the salt: the reader recomputes the commitment
//! from the text and salt it is given and keeps the text only when it matches the one the author signed, so a member
//! can withhold a text but never change it. The member answers under the rule the author applies (`ServeRule`), so a
//! reader gets nothing this way that the author would refuse it.
//!
//! The asker keeps one loop per community while such events are locked. Each round asks the members that are online
//! (gossip neighbours, and members whose beacon is fresh) and are not waiting out a backoff, one after another, until
//! every event is given. A member that gave nothing waits `Timings::late_text_retry`, doubling up to
//! `late_text_retry_cap`; one that did not answer at all is asked again as soon as it comes online. See
//! `docs/design/18-reseal-on-request.md`, "Answers from any member".

use std::collections::BTreeSet;
use std::time::Instant;

use dissent_events::{EventId, Payload, SealedKind, SignedEvent};
use dissent_identity::{CommunityId, DeviceId, RootId};
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use super::{Outcome, ServeRule, ASK_WAIT, MAX_PER_REQUEST};
use crate::engine::Engine;
use crate::membership::CommitRules;
use crate::presence::Presence;
use crate::rpc::{Request, Response};
use crate::text_commit::{TextCommitment, TextSalt};

/// One text given in answer to `Request::VouchedText`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VouchedItem {
    pub event: EventId,
    pub text: String,
    pub salt: TextSalt,
}

/// The commitment in a public-channel message's signed header, when its author added one. The history form has its
/// own way back (`fetch_history_keys`) and carries none.
pub(crate) fn commitment_of(se: &SignedEvent) -> Option<TextCommitment> {
    let Payload::Sealed { kind, ciphertext, .. } = &se.event.body.payload else {
        return None;
    };
    if matches!(kind, SealedKind::HistoryMessage) {
        return None;
    }
    crate::attachments::split_header(ciphertext).0.commitment
}

impl Engine {
    /// Asks the members that are online for the text of `events`, locked here for good and committed to by their
    /// authors, in the background, until they are given.
    pub(crate) fn ask_vouched_text(&self, community: CommunityId, events: Vec<EventId>) {
        if events.is_empty() {
            return;
        }
        let (fresh, started) = {
            let mut book = self.late_book();
            (book.want_vouched(community, events), book.start_vouch_run(community))
        };
        if !started {
            if fresh {
                self.inner.late_text_wake.notify_waiters();
            }
            return;
        }
        let engine = self.clone();
        self.spawn_task(async move { engine.vouch_loop(community).await });
    }

    async fn vouch_loop(&self, community: CommunityId) {
        loop {
            // Registered before the round, so a member that comes online during it wakes the next one.
            let woken = self.inner.late_text_wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            self.vouch_round(community).await;
            self.settle_opened(community);
            if !self.read().communities.contains_key(&community) {
                self.late_book().vouch_pending.remove(&community);
            }
            if self.late_book().end_vouch_run(community) {
                return;
            }
            let timings = &self.inner.timings;
            let next = self.late_book().next_ready(community);
            let wait = next.map_or(timings.late_text_retry_cap, |at| at.saturating_duration_since(Instant::now()));
            tokio::select! {
                _ = tokio::time::sleep(wait.max(std::time::Duration::from_millis(50))) => {}
                _ = &mut woken => {}
            }
        }
    }

    /// Drops the wanted events that are open here by now, from the author's resend or a fresh unseal pass.
    fn settle_opened(&self, community: CommunityId) {
        let asked = self.late_book().vouch_batch(community);
        let open: BTreeSet<EventId> = {
            let w = self.read();
            let Some(c) = w.communities.get(&community) else {
                return;
            };
            asked
                .into_iter()
                .filter(|id| {
                    c.stored(id).and_then(crate::sealed::content_key).is_none_or(|(key, hlc)| {
                        c.content.get(&key).is_some_and(|(have, _)| *have >= hlc)
                    })
                })
                .collect()
        };
        self.late_book().vouch_settled(community, &open);
    }

    /// Asks each member that is online and not waiting, until every wanted event is given.
    async fn vouch_round(&self, community: CommunityId) {
        let (base, cap) = (self.inner.timings.late_text_retry, self.inner.timings.late_text_retry_cap);
        for peer in self.vouch_candidates(community) {
            self.settle_opened(community);
            let asked = {
                let book = self.late_book();
                if !book.peer_ready(community, peer, Instant::now()) {
                    continue;
                }
                book.vouch_batch(community)
            };
            if asked.is_empty() {
                return;
            }
            let req = Request::VouchedText { community, events: asked.clone() };
            let outcome = match tokio::time::timeout(ASK_WAIT, self.call(peer, &req)).await {
                Ok(Ok(Response::VouchedText(items))) => {
                    let given = self.take_vouched_text(community, &asked, items);
                    self.late_book().vouch_settled(community, &given);
                    if given.is_empty() { Outcome::Empty } else { Outcome::Gave }
                }
                // An answer that is not text, as from a device that predates this request, still came back.
                Ok(Ok(_)) => Outcome::Empty,
                _ => Outcome::NoAnswer,
            };
            debug!(community = %community, peer = %peer, ?outcome, "asked a member for committed text");
            self.late_book().peer_answered(community, peer, outcome, base, cap);
        }
    }

    /// The member devices that are online now: gossip neighbours first, then members whose beacon is fresh. Never
    /// this device.
    fn vouch_candidates(&self, community: CommunityId) -> Vec<DeviceId> {
        let neighbours: Vec<DeviceId> = self
            .inner
            .neighbours
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&community)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default();
        let w = self.read();
        let Some(c) = w.communities.get(&community) else {
            return Vec::new();
        };
        let now = crate::engine::now_ms();
        let online = w.member_devices(c).into_iter().filter(|d| {
            w.directory.root_of(d).is_some_and(|root| w.presence_of(&root, now) != Presence::Offline)
        });
        order_candidates(w.device, neighbours, online)
    }

    /// Keeps the texts a member gave for the events this device asked for, each only when its text and salt open the
    /// commitment its author signed. Returns the events kept.
    pub(crate) fn take_vouched_text(&self, community: CommunityId, asked: &[EventId], items: Vec<VouchedItem>) -> BTreeSet<EventId> {
        let mut given = BTreeSet::new();
        let mut channels = BTreeSet::new();
        for item in items {
            if !asked.contains(&item.event) {
                continue;
            }
            let Some(se) = self.read().communities.get(&community).and_then(|c| c.stored(&item.event).cloned()) else {
                continue;
            };
            if !commitment_of(&se).is_some_and(|c| c.opens(&item.salt, &item.text)) {
                warn!(community = %community, event = %item.event, "refused a resent text that does not match its author's commitment");
                continue;
            }
            if self.accept_opened_text(community, &se, item.text, Some(item.salt)) {
                given.insert(item.event);
                channels.insert(se.event.body.channel);
            }
        }
        self.late_text_arrived(community, channels);
        given
    }

    /// Answers `VouchedText`: the text and salt of each requested message this device holds and whose author
    /// committed to it, for an active person the author's rule would serve. This device does not need to be the
    /// author: the asker checks the text against the author's commitment.
    pub(crate) fn serve_vouched_text(&self, from: DeviceId, community: CommunityId, events: &[EventId]) -> Response {
        let w = self.read();
        let Some(c) = w.communities.get(&community) else {
            return Response::Error("unknown community".into());
        };
        let Some(root) = w.directory.root_of(&from) else {
            return Response::Error("unknown device".into());
        };
        if !CommitRules::of(c).is_person(&root) {
            return Response::Error("not an active member".into());
        }
        if !self.late_book().may_serve(from) {
            return Response::Error("asked too often".into());
        }
        let Some(rule) = ServeRule::for_asker(c, root, from, self.inner.me) else {
            return Response::VouchedText(Vec::new());
        };
        Response::VouchedText(
            events.iter().take(MAX_PER_REQUEST).filter_map(|id| vouch_for(c, &rule, root, id)).collect(),
        )
    }
}

/// The text of `id` and its salt, when `root` may have it under `rule` and this device holds the text the author
/// committed to at the event's own HLC (an edited message is given through its edit).
fn vouch_for(c: &crate::community::Community, rule: &ServeRule, root: RootId, id: &EventId) -> Option<VouchedItem> {
    let se = c.stored(id)?;
    let body = &se.event.body;
    let Payload::Sealed { epoch, .. } = &body.payload else {
        return None;
    };
    let commitment = commitment_of(se)?;
    if !rule.covers(body.hlc, *epoch) || !c.state().can_read(body.channel, root) {
        return None;
    }
    let salt = c.salts.get(&commitment)?;
    let (key, hlc) = crate::sealed::content_key(se)?;
    let (_, text) = c.content.get(&key).filter(|(have, _)| *have == hlc)?;
    commitment.opens(salt, text).then(|| VouchedItem { event: *id, text: text.clone(), salt: *salt })
}

/// The members to ask, in order: `neighbours`, then `online`, each once and never `own`.
fn order_candidates(own: DeviceId, neighbours: Vec<DeviceId>, online: impl IntoIterator<Item = DeviceId>) -> Vec<DeviceId> {
    let mut seen = BTreeSet::new();
    neighbours.into_iter().chain(online).filter(|d| *d != own && seen.insert(*d)).collect()
}

#[cfg(test)]
mod tests {
    use super::super::LateTextBook;
    use super::*;
    use std::time::Duration;

    const BASE: Duration = Duration::from_secs(30);
    const CAP: Duration = Duration::from_secs(120);

    #[test]
    fn a_member_that_gave_nothing_waits_longer_each_time_up_to_the_cap() {
        let mut book = LateTextBook::default();
        let (c, p) = (CommunityId([1; 32]), DeviceId([2; 32]));
        let now = Instant::now();
        assert!(book.peer_ready(c, p, now));
        let mut waits = Vec::new();
        for _ in 0..4 {
            book.peer_answered(c, p, Outcome::Empty, BASE, CAP);
            waits.push(book.peer_wait[&(c, p)].delay);
        }
        assert_eq!(waits, [BASE, BASE * 2, BASE * 4, CAP]);
        assert!(!book.peer_ready(c, p, Instant::now()));
        assert!(book.peer_ready(c, p, Instant::now() + CAP), "the wait ends");
        assert!(book.next_ready(c).is_some() && book.next_ready(CommunityId([9; 32])).is_none());
        book.peer_answered(c, p, Outcome::Gave, BASE, CAP);
        assert!(book.peer_ready(c, p, Instant::now()), "a member that gave text is asked again when needed");
    }

    #[test]
    fn coming_online_ends_only_a_wait_for_no_answer() {
        let mut book = LateTextBook::default();
        let c = CommunityId([1; 32]);
        let (gone, silent) = (DeviceId([2; 32]), DeviceId([3; 32]));
        book.peer_answered(c, gone, Outcome::NoAnswer, BASE, CAP);
        book.peer_answered(c, silent, Outcome::Empty, BASE, CAP);
        book.peer_up(gone);
        book.peer_up(silent);
        let now = Instant::now();
        assert!(book.peer_ready(c, gone, now), "back online, it is asked at once");
        assert!(!book.peer_ready(c, silent, now), "its beacon does not bring the same question back");
    }

    #[test]
    fn the_loop_ends_only_when_nothing_is_wanted() {
        let mut book = LateTextBook::default();
        let c = CommunityId([1; 32]);
        let (a, b) = (EventId([1; 32]), EventId([2; 32]));
        assert!(book.want_vouched(c, [a, b]));
        assert!(!book.want_vouched(c, [a]), "already wanted");
        assert!(book.start_vouch_run(c) && !book.start_vouch_run(c), "one loop per community");
        book.vouch_settled(c, &BTreeSet::from([a]));
        assert!(!book.end_vouch_run(c), "b is still wanted");
        assert_eq!(book.vouch_batch(c), vec![b]);
        book.vouch_settled(c, &BTreeSet::from([b]));
        assert!(book.end_vouch_run(c));
        assert!(book.start_vouch_run(c), "a later lock starts a new loop");
    }

    #[test]
    fn candidates_are_neighbours_first_without_this_device_or_repeats() {
        let own = DeviceId([1; 32]);
        let (n, m) = (DeviceId([2; 32]), DeviceId([3; 32]));
        assert_eq!(order_candidates(own, vec![n, own], vec![m, n, own]), vec![n, m]);
    }
}
