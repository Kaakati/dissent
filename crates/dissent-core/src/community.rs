//! One community's replayed state: its DAG, the signed events behind it, and its gossip wiring.
//!
//! Replay is incremental. A [`Replayer`] follows the DAG, so a new event costs one step at the
//! end of the causal order instead of a full replay.

use crate::error::{CoreError, Result};
use crate::net::ReceiverTask;
use dissent_events::{
    open_event_keyed, CommunityState, Dag, EventId, Hlc, InsertOutcome, Payload, Rejection, Replayer,
    Role, SealKey, SealedKind, SignedEvent,
};
use dissent_identity::{CommunityId, Genesis, RootId};
use dissent_net::TopicSender;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// Outcome of ingesting a batch of verified events.
pub(crate) struct Batch {
    /// Events stored by this batch, including waiting children it released.
    pub stored: Vec<SignedEvent>,
    /// True when an event from this batch still waits for parents we do not have.
    pub stalled: bool,
}

/// Events put into the DAG by one step. Replay has not seen them yet.
struct Step {
    /// Events stored by the step, in the order they entered.
    items: Vec<SignedEvent>,
    /// Ids the DAG reported as entered, for [`Replayer::on_insert`].
    entered: Vec<EventId>,
    stalled: bool,
}

pub(crate) struct Community {
    pub genesis: Genesis,
    /// Stored events in causal order.
    dag: Dag,
    replayer: Replayer,
    /// Stored events that no stored event cites. These are the parents of new local events.
    heads: BTreeSet<EventId>,
    /// Highest HLC among stored events. Local events are stamped above it.
    max_hlc: Option<Hlc>,
    /// Every stored event with its cert. Feeds sync replies and the log.
    signed: BTreeMap<EventId, SignedEvent>,
    /// Events whose parents are missing. Held here so they can be persisted once released.
    waiting: BTreeMap<EventId, SignedEvent>,
    /// Accepted events whose side effects have already been handed out, so each runs once.
    handled: BTreeSet<EventId>,
    /// Fresh private messages this device is listed to read but could not open when they arrived. Each is
    /// announced once, when its channel key arrives. See `note_private_pending`.
    pending_alerts: PendingAlerts,
    /// Set when the keys change. Any accepted event may then have unlocked, so the next
    /// [`Community::take_unhandled`] considers every stored event.
    ring_dirty: bool,
    /// HLC of each user's latest accepted Join. Picks the freshest display name.
    pub join_hlc: BTreeMap<RootId, Hlc>,
    /// Decrypted text by content key: a message or reply id, or the target of an edit. The newest
    /// hlc wins. Local to this device, so it is not part of `CommunityState`.
    pub content: BTreeMap<EventId, (Hlc, String)>,
    /// The salt of each held text whose author committed to it, by the commitment, so this device can resend the
    /// text to a member that cannot open it. See `text_commit` and `late_text`.
    pub salts: crate::world::TextSalts,
    pub sender: Option<Arc<TopicSender>>,
    pub task: Option<ReceiverTask>,
    /// Control keys of the MLS epochs this device has been in. See `epoch_keys`.
    pub epochs: crate::epoch_keys::EpochStore,
    /// The key of each generation of each private channel this device holds. See `private_keys`.
    pub private_keys: crate::private_keys::PrivateKeys,
}

impl Community {
    pub fn new(genesis: Genesis) -> Self {
        let replayer = Replayer::new(genesis.owner);
        Self {
            genesis,
            dag: Dag::new(),
            replayer,
            heads: BTreeSet::new(),
            max_hlc: None,
            signed: BTreeMap::new(),
            waiting: BTreeMap::new(),
            handled: BTreeSet::new(),
            pending_alerts: PendingAlerts::default(),
            ring_dirty: false,
            join_hlc: BTreeMap::new(),
            content: BTreeMap::new(),
            salts: BTreeMap::new(),
            sender: None,
            task: None,
            epochs: Default::default(),
            private_keys: Default::default(),
        }
    }

    /// Rebuilds a community from events read off disk. The caller has verified each event.
    pub fn load(genesis: Genesis, items: Vec<SignedEvent>) -> Self {
        let mut c = Self::new(genesis);
        let step = c.store(items);
        c.replayer.apply_all(&c.dag);
        c.after_change(&step.entered, &[]);
        c
    }

    pub fn id(&self) -> CommunityId {
        self.genesis.community
    }

    /// The community's name: the latest accepted rename, or the genesis name.
    pub fn name(&self) -> &str {
        self.state()
            .name
            .as_ref()
            .map_or(self.genesis.name.as_str(), |(_, name)| name.as_str())
    }

    /// The canonical owner. After a key rotation this is the new root, not the genesis owner.
    pub fn owner(&self) -> RootId {
        self.state().owner
    }

    /// The replayed state of the community.
    pub fn state(&self) -> &CommunityState {
        self.replayer.state()
    }

    /// The keys this community's sealed control events open with.
    pub fn ring(&self) -> &[SealKey] {
        self.replayer.ring()
    }

    /// The encryption keys of the MLS epochs that open member-sealed control events.
    pub fn epoch_ring(&self) -> &[dissent_events::EpochKey] {
        self.replayer.epoch_ring()
    }

    /// The event as replay reads it, opened with both the secret ring and the epoch ring.
    pub fn open<'a>(
        &self,
        ev: &'a dissent_events::Event,
    ) -> std::result::Result<std::borrow::Cow<'a, dissent_events::Event>, dissent_events::OpenError> {
        dissent_events::control::open_event_keyed(ev, self.ring(), self.replayer.epoch_ring())
    }

    /// How many stored `HistorySupport` events `device` signed. Tests check that a device declares once.
    #[cfg(test)]
    pub(crate) fn history_declarations_by(&self, device: &dissent_identity::DeviceId) -> usize {
        self.dag
            .causal_order()
            .into_iter()
            .filter(|e| e.body.device == *device)
            .filter(|e| matches!(self.open(e), Ok(ev) if matches!(ev.body.payload, Payload::HistorySupport { .. })))
            .count()
    }

    /// The stored rename that set the current name, if a rename did. The invite preview hands it
    /// to a joiner as proof of the name.
    pub fn latest_rename(&self) -> Option<SignedEvent> {
        let (hlc, name) = self.state().name.as_ref()?;
        self.signed
            .values()
            .filter(|se| se.event.body.hlc == *hlc && !self.is_rejected(&se.event.id))
            .find(|se| {
                self.open(&se.event).is_ok_and(|plain| {
                    matches!(&plain.body.payload, Payload::CommunityRename { name: n } if n == name)
                })
            })
            .cloned()
    }

    /// Installs the keys that open sealed control events, and rebuilds the replay if they changed.
    pub fn set_ring(&mut self, ring: Vec<SealKey>) {
        self.replayer.set_ring(&self.dag, ring);
        self.join_times_refresh();
        self.ring_dirty = true;
    }

    /// Installs the encryption keys of the MLS epochs, and rebuilds the replay if they changed.
    pub fn set_epoch_ring(&mut self, epochs: Vec<dissent_events::EpochKey>) {
        self.replayer.set_epoch_ring(&self.dag, epochs);
        self.join_times_refresh();
        self.ring_dirty = true;
    }

    /// Notes a fresh private message that `me` is listed to read, but whose channel key is not held yet, so it
    /// is unreadable now. Its key may arrive later, and then the message is new to this device. Messages the
    /// device could already open, and messages `me` is not listed to read, are not noted.
    pub fn note_private_pending(&mut self, se: &SignedEvent, me: RootId) {
        let Ok(opened) = self.open(&se.event) else {
            return;
        };
        let Payload::PrivateSealed { kind, generation, .. } = &opened.body.payload else {
            return;
        };
        if !matches!(kind, SealedKind::Message | SealedKind::Reply { .. }) {
            return;
        }
        let channel = opened.body.channel;
        if !self.state().can_read(channel, me) || self.private_keys.contains_key(&(channel, *generation)) {
            return;
        }
        self.pending_alerts.note(se.event.id);
    }

    /// True once, for a message noted by `note_private_pending` whose key has now arrived.
    pub fn take_pending_alert(&mut self, id: &EventId) -> bool {
        self.pending_alerts.take(id)
    }

    /// Accepted events whose side effects have not run yet, in causal order, and marks them as
    /// handled. `stored` are the events the last step stored. After a key change every stored
    /// event is considered, since any of them may have unlocked.
    pub fn take_unhandled(&mut self, stored: &[SignedEvent]) -> Vec<SignedEvent> {
        let rejected: BTreeSet<EventId> = self.rejected_ids().into_iter().collect();
        let candidates: Vec<EventId> = if std::mem::take(&mut self.ring_dirty) {
            self.dag.causal_order().iter().map(|ev| ev.id).collect()
        } else {
            stored.iter().map(|se| se.event.id).collect()
        };
        let fresh: Vec<EventId> = candidates
            .into_iter()
            .filter(|id| !rejected.contains(id) && self.handled.insert(*id))
            .collect();
        self.signed_for(&fresh)
    }

    pub fn is_member(&self, user: &RootId) -> bool {
        self.state().members.get(user).is_some_and(|m| !m.left)
    }

    pub fn is_rejected(&self, id: &EventId) -> bool {
        self.state().rejected.iter().any(|(rejected, _)| rejected == id)
    }

    /// For tests: where one event stands on this device, as text: stored, waiting for parents (and which are missing),
    /// rejected, opened, and the payload's kind.
    #[cfg(feature = "test-hooks")]
    pub(crate) fn event_debug(&self, id: &EventId) -> String {
        let stored = self.signed.get(id);
        let waiting = self.waiting.get(id);
        let missing: Vec<String> = waiting
            .map(|se| se.event.body.parents.iter().filter(|p| !self.signed.contains_key(p)).map(|p| p.to_string()[..8].to_string()).collect())
            .unwrap_or_default();
        let rejected = self.state().rejected.iter().find(|(r, _)| r == id).map(|(_, why)| format!("{why:?}"));
        let kind = stored.or(waiting).map(|se| {
            let k = format!("{:?}", se.event.body.payload);
            k.chars().take(60).collect::<String>()
        });
        format!(
            "stored {}, waiting {} (missing parents {missing:?}), rejected {rejected:?}, opened {}, handled {}, kind {kind:?}, waiting total {}, heads {}",
            stored.is_some(),
            waiting.is_some(),
            self.content.contains_key(id),
            self.handled.contains(id),
            self.waiting.len(),
            self.heads.len(),
        )
    }

    /// Hashes of the stored events no other stored event cites, sorted.
    pub fn heads(&self) -> Vec<EventId> {
        self.heads.iter().copied().collect()
    }

    /// HLC of the newest stored event.
    pub fn max_hlc(&self) -> Option<Hlc> {
        self.max_hlc
    }

    /// `(wall time, id)` for every stored event. The sync index is built from these.
    pub fn index_items(&self) -> Vec<(u64, EventId)> {
        self.signed
            .values()
            .map(|se| (se.event.body.hlc.wall_ms, se.event.id))
            .collect()
    }

    /// Accepted secret rotations, oldest generation first: the generation and the sealed secret.
    pub fn rotations_in_order(&self) -> Vec<(u64, [u8; 32], Vec<u8>)> {
        let mut out: Vec<(u64, [u8; 32], Vec<u8>)> = self
            .signed
            .values()
            .filter(|se| !self.is_rejected(&se.event.id))
            .filter_map(|se| match &se.event.body.payload {
                Payload::SecretRotation {
                    generation, sealed, ..
                } => Some((*generation, se.event.id.0, sealed.clone())),
                _ => None,
            })
            .collect();
        out.sort_by_key(|(generation, _, _)| *generation);
        out
    }

    /// The stored event `id`, if this device holds it.
    pub(crate) fn stored(&self, id: &EventId) -> Option<&SignedEvent> {
        self.signed.get(id)
    }

    /// Stored sealed events, in causal order.
    pub fn sealed_in_order(&self) -> Vec<SignedEvent> {
        let mut out: Vec<SignedEvent> = self
            .signed
            .values()
            .filter_map(|se| match &se.event.body.payload {
                Payload::Sealed { .. } | Payload::PrivateSealed { .. } => Some(se.clone()),
                // A private-channel message, or a public one of a newer kind (a poll vote), is stored as a carrier.
                // Open it, so the unseal pass sees its epoch or generation and clear kind. The event keeps its id,
                // which keys its text.
                Payload::SealedControl {
                    generation: dissent_events::CARRIER_GENERATION,
                    ..
                } => self
                    .open(&se.event)
                    .ok()
                    .filter(|ev| matches!(ev.body.payload, Payload::PrivateSealed { .. } | Payload::Sealed { .. }))
                    .map(|ev| SignedEvent {
                        event: ev.into_owned(),
                        cert: se.cert.clone(),
                    }),
                _ => None,
            })
            .collect();
        out.sort_by_key(|se| (se.event.body.hlc, se.event.id));
        out
    }

    /// The stored events with these ids, in causal order. Unknown ids are skipped.
    pub fn signed_for(&self, ids: &[EventId]) -> Vec<SignedEvent> {
        let mut out: Vec<SignedEvent> = ids
            .iter()
            .filter_map(|id| self.signed.get(id).cloned())
            .collect();
        out.sort_by_key(|se| (se.event.body.hlc, se.event.id));
        out
    }

    /// `owner`, `admin`, `moderator`, or `member`.
    pub fn role_of(&self, user: &RootId) -> &'static str {
        if *user == self.owner() {
            return "owner";
        }
        match self.state().roles.get(user) {
            Some(roles) if roles.contains(&Role::Admin) => "admin",
            Some(roles) if roles.contains(&Role::Moderator) => "moderator",
            _ => "member",
        }
    }

    pub fn handle_of(&self, user: &RootId) -> Option<String> {
        self.state()
            .handles
            .iter()
            .find(|(_, holder)| *holder == user)
            .map(|(handle, _)| handle.clone())
    }

    /// Stores events that already passed `SignedEvent::verify`, then folds them into the state.
    ///
    /// An event whose parents are missing waits. It is stored when the parents arrive.
    pub fn ingest(&mut self, items: Vec<SignedEvent>) -> Batch {
        let rejected_before = self.rejected_ids();
        let step = self.store(items);
        if !step.entered.is_empty() {
            self.replayer.on_insert(&self.dag, &step.entered);
            self.after_change(&step.entered, &rejected_before);
        }
        Batch {
            stored: step.items,
            stalled: step.stalled,
        }
    }

    /// Adds a locally authored event, but only if replay accepts it.
    ///
    /// The caller stamps the event above [`Self::max_hlc`]. The new event then sorts after every
    /// applied event, which is the case where [`Replayer::would_reject`] is exact.
    /// Returns every event the step stored, the new one and any waiting children it released.
    pub fn author(&mut self, se: SignedEvent) -> Result<Vec<SignedEvent>> {
        let id = se.event.id;
        if self.max_hlc.is_some_and(|max| se.event.body.hlc <= max) {
            return Err(CoreError::Invalid(
                "a local event must sort after every stored event".into(),
            ));
        }
        if let Some(why) = self.replayer.would_reject(&se.event) {
            return Err(CoreError::Rejected(format!("{why:?}")));
        }
        let rejected_before = self.rejected_ids();
        let step = self.store(vec![se]);
        if !step.items.iter().any(|stored| stored.event.id == id) {
            return Err(CoreError::Invalid("parents of the new event are missing".into()));
        }
        self.replayer.on_insert(&self.dag, &step.entered);
        self.after_change(&step.entered, &rejected_before);
        // Local events are handled by the caller that authored them, not by the inbound path.
        self.handled.extend(step.items.iter().map(|se| se.event.id));
        Ok(step.items)
    }

    /// Puts events into the DAG and the signed set. Replay is left to the caller.
    fn store(&mut self, items: Vec<SignedEvent>) -> Step {
        let mut step = Step {
            items: Vec::new(),
            entered: Vec::new(),
            stalled: false,
        };
        let mut seen = Vec::new();
        for se in items {
            let id = se.event.id;
            if self.signed.contains_key(&id) || self.waiting.contains_key(&id) {
                continue;
            }
            seen.push(id);
            match self.dag.insert(se.event.clone()) {
                Ok(InsertOutcome::Inserted { entered }) => {
                    for eid in entered {
                        let item = if eid == id {
                            Some(se.clone())
                        } else {
                            self.waiting.remove(&eid)
                        };
                        if let Some(item) = item {
                            self.signed.insert(eid, item.clone());
                            step.items.push(item);
                        }
                        step.entered.push(eid);
                    }
                }
                Ok(InsertOutcome::Pending { .. }) => {
                    self.waiting.insert(id, se);
                }
                Ok(InsertOutcome::Duplicate) | Err(_) => {}
            }
        }
        step.stalled = seen.iter().any(|id| self.waiting.contains_key(id));
        step
    }

    /// Bookkeeping after events entered the DAG: heads, the newest HLC, and join times.
    fn after_change(&mut self, entered: &[EventId], rejected_before: &[EventId]) {
        self.heads.extend(entered.iter().copied());
        let mut joined = false;
        for id in entered {
            let Some(ev) = self.dag.get(id) else {
                continue;
            };
            for parent in &ev.body.parents {
                self.heads.remove(parent);
            }
            if self.max_hlc.is_none_or(|max| ev.body.hlc > max) {
                self.max_hlc = Some(ev.body.hlc);
            }
            joined |= open_event_keyed(ev, self.replayer.ring(), self.replayer.epoch_ring())
                .is_ok_and(|plain| is_join(&plain.body.payload));
        }
        if joined || self.rejected_ids() != rejected_before {
            self.join_times_refresh();
        }
    }

    fn join_times_refresh(&mut self) {
        self.join_hlc = join_times(&self.dag, self.replayer.ring(), self.replayer.epoch_ring(), &self.state().rejected);
    }

    fn rejected_ids(&self) -> Vec<EventId> {
        self.state().rejected.iter().map(|(id, _)| *id).collect()
    }
}

/// A join that names its author: a person's, or a seeder's storage join, so a seeder is shown by the
/// name it joined with rather than as `anon·<suffix>`.
fn is_join(payload: &Payload) -> bool {
    matches!(payload, Payload::Join { .. } | Payload::JoinVia { .. } | Payload::JoinAsStorage { .. })
}

/// HLC of the latest accepted Join per author, storage joins included.
fn join_times(
    dag: &Dag,
    ring: &[SealKey],
    epochs: &[dissent_events::EpochKey],
    rejected: &[(EventId, Rejection)],
) -> BTreeMap<RootId, Hlc> {
    let bad: BTreeSet<EventId> = rejected.iter().map(|(id, _)| *id).collect();
    let mut out: BTreeMap<RootId, Hlc> = BTreeMap::new();
    for stored in dag.causal_order() {
        let Ok(ev) = open_event_keyed(stored, ring, epochs) else {
            continue;
        };
        if !is_join(&ev.body.payload) || bad.contains(&ev.id) {
            continue;
        }
        let latest = out.entry(ev.body.author).or_insert(ev.body.hlc);
        if ev.body.hlc > *latest {
            *latest = ev.body.hlc;
        }
    }
    out
}

/// Most private messages kept as pending alerts. A flood of unreadable messages drops the oldest.
const PENDING_ALERTS_MAX: usize = 500;

/// Ids of fresh private messages awaiting their key, oldest first, at most `PENDING_ALERTS_MAX`.
#[derive(Default)]
pub(crate) struct PendingAlerts(VecDeque<EventId>);

impl PendingAlerts {
    /// Keeps `id`. The oldest id is dropped once the set is full.
    pub(crate) fn note(&mut self, id: EventId) {
        if self.0.contains(&id) {
            return;
        }
        if self.0.len() == PENDING_ALERTS_MAX {
            self.0.pop_front();
        }
        self.0.push_back(id);
    }

    /// True once for a kept id: it is removed.
    pub(crate) fn take(&mut self, id: &EventId) -> bool {
        match self.0.iter().position(|kept| kept == id) {
            Some(at) => {
                self.0.remove(at);
                true
            }
            None => false,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests;
