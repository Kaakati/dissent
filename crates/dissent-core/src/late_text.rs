//! Late text: the backstop for a channel message a member holds but can no longer open. A message in the MLS
//! form opens only while the reader's group still keeps the keys of its epoch and sender generation. A member that
//! was offline can lose them for good: it applies every commit it missed, and the events can arrive after the group
//! moved past the window of past epochs (`dissent_mls::PAST_EPOCHS`), or behind newer messages from the same sender
//! by more than the out-of-order tolerance. Replies, edits and reactions are always in the MLS form.
//!
//! Such a member asks the message's author device for the text (`Request::ResealText`). The answer comes point to
//! point over the authenticated connection to the device that signed the event, so it is the author's own word and
//! needs no commitment. The author answers only an active person who was in the community for the whole stretch from
//! the start of its current membership to the message (`ServeRule`): a message from before the asker joined, or from
//! while it was out after leaving or being banned, stays locked. When the author cannot tell, it refuses.
//!
//! A message whose author committed to its text (`text_commit`) can also be given by any member that opened it, under
//! the same rule, while the author is offline (`vouched`). See `docs/design/18-reseal-on-request.md`.

mod vouched;

pub(crate) use vouched::{commitment_of, VouchedItem};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use dissent_events::{EventId, Hlc, Payload, SealedKind};
use dissent_identity::{CommunityId, DeviceId, RootId};
use tracing::debug;

use crate::engine::Engine;
use crate::membership::CommitRules;
use crate::rpc::{Request, Response};
use crate::views::EngineEvent;

/// Events asked for in one request, and answered at most.
pub(crate) const MAX_PER_REQUEST: usize = 256;
/// How long an author that did not answer is left alone before it is asked again. Its presence beacon cuts this
/// short.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(30);
/// How long one request may take.
const ASK_WAIT: Duration = Duration::from_secs(10);
/// The shortest gap between two answers to one asking device. A request sooner is refused, and asked again later.
const SERVE_GAP: Duration = Duration::from_millis(500);

/// What this device asked for, and whom it answered. In memory only: a restart asks again.
#[derive(Default)]
pub(crate) struct LateTextBook {
    /// Locked events waiting for their author device, by community and that device.
    pending: BTreeMap<(CommunityId, DeviceId), BTreeSet<EventId>>,
    /// When each author device last failed to answer.
    failed_at: BTreeMap<(CommunityId, DeviceId), Instant>,
    /// Requests in flight, one per author device.
    asking: BTreeSet<(CommunityId, DeviceId)>,
    /// Events an author answered without: it may not give them, so they are not asked for again.
    refused: BTreeSet<EventId>,
    /// When this device last answered each asking device.
    served: BTreeMap<DeviceId, Instant>,
    /// When this device last asked members for the history keys of each community, for a message in the history
    /// form whose epoch key it lacks.
    history_asked: BTreeMap<CommunityId, Instant>,
    /// Locked events whose author committed to their text, by community, to ask any member for. See `vouched`.
    vouch_pending: BTreeMap<CommunityId, BTreeSet<EventId>>,
    /// Communities whose asking loop runs. One per community.
    vouch_running: BTreeSet<CommunityId>,
    /// Members asked lately that gave nothing, by community: each is left alone until its backoff ends.
    peer_wait: BTreeMap<(CommunityId, DeviceId), Backoff>,
}

/// How a member answered a request for committed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// It gave some of the text.
    Gave,
    /// It answered without any: it may not hold the text, or may not give it to this device.
    Empty,
    /// It did not answer: it is offline or out of reach.
    NoAnswer,
}

/// When a member that gave nothing may be asked again. The wait doubles with each fruitless ask, up to a cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Backoff {
    ready_at: Instant,
    delay: Duration,
    /// The last ask got no answer at all, so the member's coming online ends the wait.
    unreachable: bool,
}

impl LateTextBook {
    /// Adds a locked event to ask `author` for. False when it was refused before.
    fn want(&mut self, community: CommunityId, author: DeviceId, event: EventId) -> bool {
        if self.refused.contains(&event) {
            return false;
        }
        self.pending.entry((community, author)).or_default().insert(event);
        true
    }

    /// Starts a request to `author` unless one is in flight, or, without `now`, the last one failed lately.
    /// Returns the events to ask for.
    fn start(&mut self, community: CommunityId, author: DeviceId, now: bool) -> Option<Vec<EventId>> {
        let key = (community, author);
        if self.asking.contains(&key) {
            return None;
        }
        if !now && self.failed_at.get(&key).is_some_and(|at| at.elapsed() < ASK_AGAIN_AFTER) {
            return None;
        }
        let events: Vec<EventId> = self.pending.get(&key)?.iter().take(MAX_PER_REQUEST).copied().collect();
        if events.is_empty() {
            return None;
        }
        self.asking.insert(key);
        Some(events)
    }

    /// Records an answer: the asked events are settled, given or refused.
    fn answered(&mut self, community: CommunityId, author: DeviceId, asked: &[EventId], given: &BTreeSet<EventId>) {
        let key = (community, author);
        self.asking.remove(&key);
        self.failed_at.remove(&key);
        if let Some(set) = self.pending.get_mut(&key) {
            for id in asked {
                set.remove(id);
            }
            if set.is_empty() {
                self.pending.remove(&key);
            }
        }
        self.refused.extend(asked.iter().filter(|id| !given.contains(id)));
    }

    /// Records that `author` did not answer. Its events stay pending.
    fn failed(&mut self, community: CommunityId, author: DeviceId) {
        let key = (community, author);
        self.asking.remove(&key);
        self.failed_at.insert(key, Instant::now());
    }

    /// Author devices with events pending, among `devices`.
    fn waiting_on(&self, devices: &[DeviceId]) -> Vec<(CommunityId, DeviceId)> {
        self.pending.keys().filter(|(_, d)| devices.contains(d)).copied().collect()
    }

    /// Whether members may be asked for `community`'s history keys now, and if so notes the ask.
    fn may_ask_history(&mut self, community: CommunityId) -> bool {
        if self.history_asked.get(&community).is_some_and(|at| at.elapsed() < ASK_AGAIN_AFTER) {
            return false;
        }
        self.history_asked.insert(community, Instant::now());
        true
    }

    /// Whether `from` may be answered now, and if so notes the answer.
    fn may_serve(&mut self, from: DeviceId) -> bool {
        if self.served.get(&from).is_some_and(|at| at.elapsed() < SERVE_GAP) {
            return false;
        }
        self.served.insert(from, Instant::now());
        true
    }

    /// Adds committed events to ask any member for. Returns whether any is new.
    fn want_vouched(&mut self, community: CommunityId, events: impl IntoIterator<Item = EventId>) -> bool {
        let set = self.vouch_pending.entry(community).or_default();
        let before = set.len();
        set.extend(events);
        set.len() > before
    }

    /// Up to `MAX_PER_REQUEST` of the committed events still wanted in `community`.
    fn vouch_batch(&self, community: CommunityId) -> Vec<EventId> {
        self.vouch_pending.get(&community).map(|set| set.iter().take(MAX_PER_REQUEST).copied().collect()).unwrap_or_default()
    }

    /// Settles events: given, or open here by now.
    fn vouch_settled(&mut self, community: CommunityId, events: &BTreeSet<EventId>) {
        if let Some(set) = self.vouch_pending.get_mut(&community) {
            set.retain(|id| !events.contains(id));
            if set.is_empty() {
                self.vouch_pending.remove(&community);
            }
        }
    }

    /// Starts the asking loop of `community` unless it runs. Returns whether it started.
    fn start_vouch_run(&mut self, community: CommunityId) -> bool {
        self.vouch_running.insert(community)
    }

    /// Ends the asking loop of `community` when nothing is wanted there any more. Returns whether it ended; otherwise
    /// the loop goes on, so an event added as it was about to end is not left waiting.
    fn end_vouch_run(&mut self, community: CommunityId) -> bool {
        if self.vouch_pending.contains_key(&community) {
            return false;
        }
        self.vouch_running.remove(&community);
        true
    }

    /// Whether `peer` may be asked for `community`'s committed text at `now`.
    fn peer_ready(&self, community: CommunityId, peer: DeviceId, now: Instant) -> bool {
        self.peer_wait.get(&(community, peer)).is_none_or(|b| now >= b.ready_at)
    }

    /// Records how `peer` answered. A member that gave text is asked again whenever needed; one that gave nothing
    /// waits, twice as long as last time, from `base` up to `cap`.
    fn peer_answered(&mut self, community: CommunityId, peer: DeviceId, outcome: Outcome, base: Duration, cap: Duration) {
        let key = (community, peer);
        if outcome == Outcome::Gave {
            self.peer_wait.remove(&key);
            return;
        }
        let delay = self.peer_wait.get(&key).map_or(base, |b| (b.delay * 2).min(cap)).max(base);
        let unreachable = outcome == Outcome::NoAnswer;
        self.peer_wait.insert(key, Backoff { ready_at: Instant::now() + delay, delay, unreachable });
    }

    /// `peer` came online: a wait that began because it did not answer ends. A member that answered without text
    /// keeps its wait, so its beacons do not bring the same question again and again.
    fn peer_up(&mut self, peer: DeviceId) {
        self.peer_wait.retain(|(_, d), b| *d != peer || !b.unreachable);
    }

    /// When the next waiting member of `community` may be asked again, if any waits.
    fn next_ready(&self, community: CommunityId) -> Option<Instant> {
        self.peer_wait.range((community, DeviceId([0; 32]))..=(community, DeviceId([0xff; 32]))).map(|(_, b)| b.ready_at).min()
    }
}

/// Which of this device's messages an asker was in the group for. Anything it cannot show is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ServeRule {
    /// Start of the asker's current, unbroken membership. A message from before it, sent while the asker was out
    /// of the community or before it first joined, is refused.
    present_since: Hlc,
    /// The epoch the asker's device entered the group at, when this device saw that commit.
    joined_epoch: Option<u64>,
}

impl ServeRule {
    /// The rule for `root`'s device `device`, as `c` replays it on the author `me`'s side. `None`, refusing
    /// everything, when the asker is not present now, or when its entry to the group is unknown here and it did not
    /// become a member before this author did either (then every message of this author is after its entry).
    pub(crate) fn for_asker(c: &crate::community::Community, root: RootId, device: DeviceId, me: RootId) -> Option<Self> {
        let state = c.state();
        let present_since = state.present_since(&root)?;
        let joined_epoch = c.epochs.join_epoch(&device);
        if joined_epoch.is_none() && state.present_since(&me).is_none_or(|mine| present_since > mine) {
            return None;
        }
        Some(Self { present_since, joined_epoch })
    }

    /// Whether a message stamped `hlc` and sealed at `epoch` was sent while the asker was in the group.
    pub(crate) fn covers(&self, hlc: Hlc, epoch: u64) -> bool {
        hlc >= self.present_since && self.joined_epoch.is_none_or(|at| epoch >= at)
    }
}

impl Engine {
    fn late_book(&self) -> std::sync::MutexGuard<'_, LateTextBook> {
        self.inner.late_text.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks the authors of `events`, locked here for good, for their text, in the background. Each entry is the
    /// event and the device that signed it.
    pub(crate) fn ask_late_text(&self, community: CommunityId, events: Vec<(EventId, DeviceId)>) {
        let mut authors = BTreeSet::new();
        {
            let mut book = self.late_book();
            for (event, author) in events {
                if book.want(community, author, event) {
                    authors.insert(author);
                }
            }
        }
        for author in authors {
            self.start_late_text(community, author, false);
        }
    }

    /// A message in the history form is locked here though this device was in the group: it missed the epoch, as
    /// after rejoining from a welcome, or its key was not recorded. Members hold the keys and serve them to an active
    /// person, so ask them, at most once per `ASK_AGAIN_AFTER`.
    pub(crate) fn fetch_history_keys_soon(&self, community: CommunityId) {
        if !self.late_book().may_ask_history(community) {
            return;
        }
        let engine = self.clone();
        self.spawn_task(async move {
            engine.fetch_history_keys(community).await;
        });
    }

    /// A member's presence beacon arrived: ask its devices at once for what waits on them, and let it be asked for
    /// committed text again if it was out of reach.
    pub(crate) fn late_text_member_seen(&self, root: RootId) {
        let devices = self.read().directory.devices_of(&root);
        self.late_text_devices_up(&devices);
    }

    /// `device` became a gossip neighbour in `community`: as for a beacon, it is asked at once for what waits on it.
    pub(crate) fn late_text_peer_up(&self, device: DeviceId) {
        self.late_text_devices_up(&[device]);
    }

    fn late_text_devices_up(&self, devices: &[DeviceId]) {
        let waiting = {
            let mut book = self.late_book();
            for device in devices {
                book.peer_up(*device);
            }
            book.waiting_on(devices)
        };
        for (community, author) in waiting {
            self.start_late_text(community, author, true);
        }
        self.inner.late_text_wake.notify_waiters();
    }

    fn start_late_text(&self, community: CommunityId, author: DeviceId, now: bool) {
        let Some(first) = self.late_book().start(community, author, now) else {
            return;
        };
        let engine = self.clone();
        self.spawn_task(async move {
            let mut asked = first;
            loop {
                let req = Request::ResealText { community, events: asked.clone() };
                let reply = tokio::time::timeout(ASK_WAIT, engine.call(author, &req)).await;
                let Ok(Ok(Response::ResealText(pairs))) = reply else {
                    debug!(community = %community, author = %author, "the author did not resend locked text yet");
                    engine.late_book().failed(community, author);
                    return;
                };
                let given = engine.take_late_text(community, author, &asked, pairs);
                engine.late_book().answered(community, author, &asked, &given);
                match engine.late_book().start(community, author, true) {
                    Some(next) => asked = next,
                    None => return,
                }
            }
        });
    }

    /// Stores the text an author resent, for the events this device asked it for and still cannot open. Returns
    /// the events stored.
    fn take_late_text(
        &self,
        community: CommunityId,
        author: DeviceId,
        asked: &[EventId],
        pairs: Vec<(EventId, String)>,
    ) -> BTreeSet<EventId> {
        let mut given = BTreeSet::new();
        let mut channels = BTreeSet::new();
        for (id, text) in pairs {
            if !asked.contains(&id) {
                continue;
            }
            let se = self.read().communities.get(&community).and_then(|c| c.stored(&id).cloned());
            // Only the device that signed the event speaks for its text, and the connection proves who answered.
            let Some(se) = se.filter(|se| se.event.body.device == author) else {
                continue;
            };
            if self.accept_opened_text(community, &se, text, None) {
                given.insert(id);
                channels.insert(se.event.body.channel);
            }
        }
        self.late_text_arrived(community, channels);
        given
    }

    /// Text arrived on its own, after the events, so the open views of `channels` refresh.
    fn late_text_arrived(&self, community: CommunityId, channels: BTreeSet<dissent_events::ChannelId>) {
        for channel in channels {
            self.emit(EngineEvent::MessagesChanged {
                community_id: community.to_string(),
                channel_id: channel.to_string(),
            });
        }
    }

    /// Answers `ResealText`: the text of each requested event this device signed, sealed in the MLS form and still
    /// held here, for an active person who was in the group when it was sent and may read its channel.
    pub(crate) fn serve_late_text(&self, from: DeviceId, community: CommunityId, events: &[EventId]) -> Response {
        let own = self.inner.identity.device_id();
        let pairs = {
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
                return Response::ResealText(Vec::new());
            };
            events
                .iter()
                .take(MAX_PER_REQUEST)
                .filter_map(|id| {
                    let se = c.stored(id)?;
                    let body = &se.event.body;
                    let Payload::Sealed { epoch, kind, .. } = &body.payload else {
                        return None;
                    };
                    let mls_form = !matches!(kind, SealedKind::HistoryMessage);
                    if body.device != own || !mls_form || !rule.covers(body.hlc, *epoch) || !c.state().can_read(body.channel, root) {
                        return None;
                    }
                    let (key, hlc) = crate::sealed::content_key(se)?;
                    c.content.get(&key).filter(|(have, _)| *have == hlc).map(|(_, text)| (*id, text.clone()))
                })
                .collect()
        };
        Response::ResealText(pairs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: u8) -> Vec<EventId> {
        (0..n).map(|i| EventId([i; 32])).collect()
    }

    #[test]
    fn one_request_per_author_and_a_failure_waits_unless_the_author_is_seen() {
        let mut book = LateTextBook::default();
        let (c, a) = (CommunityId([1; 32]), DeviceId([2; 32]));
        for id in ids(3) {
            assert!(book.want(c, a, id));
        }
        let asked = book.start(c, a, false).expect("a first request");
        assert_eq!(asked.len(), 3);
        assert!(book.start(c, a, true).is_none(), "one request in flight per author");
        book.failed(c, a);
        assert!(book.start(c, a, false).is_none(), "a failed author waits");
        assert_eq!(book.start(c, a, true).map(|e| e.len()), Some(3), "its beacon asks at once");
    }

    #[test]
    fn an_event_the_author_did_not_give_is_never_asked_again() {
        let mut book = LateTextBook::default();
        let (c, a) = (CommunityId([1; 32]), DeviceId([2; 32]));
        let all = ids(2);
        for id in &all {
            book.want(c, a, *id);
        }
        let asked = book.start(c, a, false).unwrap();
        book.answered(c, a, &asked, &BTreeSet::from([all[0]]));
        assert!(book.start(c, a, true).is_none(), "nothing is left to ask");
        assert!(!book.want(c, a, all[1]), "a refused event is not asked again");
        assert!(book.want(c, a, all[0]), "a given one may be asked again if it locks again");
    }

    #[test]
    fn a_request_asks_for_a_bounded_batch() {
        let mut book = LateTextBook::default();
        let (c, a) = (CommunityId([1; 32]), DeviceId([2; 32]));
        for i in 0..(MAX_PER_REQUEST as u32 + 10) {
            let mut id = [0u8; 32];
            id[..4].copy_from_slice(&i.to_be_bytes());
            book.want(c, a, EventId(id));
        }
        let asked = book.start(c, a, false).unwrap();
        assert_eq!(asked.len(), MAX_PER_REQUEST);
        book.answered(c, a, &asked, &asked.iter().copied().collect());
        assert_eq!(book.start(c, a, false).map(|e| e.len()), Some(10));
    }

    fn hlc(wall_ms: u64) -> Hlc {
        Hlc { wall_ms, counter: 0 }
    }

    #[test]
    fn the_serve_rule_refuses_what_was_sent_before_the_current_membership_or_the_entry_epoch() {
        let rule = ServeRule { present_since: hlc(100), joined_epoch: Some(5) };
        assert!(rule.covers(hlc(100), 5));
        assert!(rule.covers(hlc(200), 9));
        assert!(!rule.covers(hlc(99), 9), "sent before the asker's current membership, as while it was out");
        assert!(!rule.covers(hlc(200), 4), "sealed before the asker's device entered the group");
        let unknown_epoch = ServeRule { present_since: hlc(100), joined_epoch: None };
        assert!(unknown_epoch.covers(hlc(150), 0) && !unknown_epoch.covers(hlc(50), 0));
    }

    #[test]
    fn an_asking_device_is_served_at_most_once_per_gap() {
        let mut book = LateTextBook::default();
        let d = DeviceId([3; 32]);
        assert!(book.may_serve(d));
        assert!(!book.may_serve(d));
        assert!(book.may_serve(DeviceId([4; 32])));
    }
}
