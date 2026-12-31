//! Upload slots: how many tracker seeds this device sends at once. Every seed is available; `SeedingSettings::max_active`
//! is the number of GET requests for seeds served at the same time. See `docs/design/14-file-tracker.md`, "Upload slots".
//!
//! A request that finds the slots full is held, so a slot that frees goes on at once instead of standing idle until
//! someone asks again. A downloader that knows the busy answer (`FEATURE_SEED_SLOTS`) is held for [`BUSY_HOLD`], then
//! refused with iroh-blobs' `RateLimited`, moves on to other holders and asks again later. A downloader that does not know
//! it would count the refusal as a failure and drop this device, so it is held for longer, [`HOLD`]. A freed slot goes to
//! whoever waited longest, so nobody keeps a slot by asking again the moment a slice ends.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use dissent_identity::DeviceId;
use tokio::sync::oneshot;

/// A served request: its connection and request ids.
pub(crate) type RequestKey = (u64, u64);

/// How long a refused downloader keeps its claim on the next free slot.
const CLAIM: Duration = Duration::from_secs(10);
/// How long a held request of a downloader that does not know the busy answer waits for a slot before it is refused.
pub(crate) const HOLD: Duration = Duration::from_secs(30);
/// How long a held request of a downloader that knows the busy answer waits. Refused at once, it paused 250 ms to 4 s
/// before asking again, and a slot that freed meanwhile stood idle, owed to it.
pub(crate) const BUSY_HOLD: Duration = Duration::from_secs(1);
/// Most requests held at once, and most from one device.
const MAX_HELD: usize = 16;
const MAX_HELD_PER_PEER: usize = 4;

/// What a request for a seed gets.
#[derive(Debug)]
pub(crate) enum Take {
    /// Served now. The slot is released when the request ends.
    Granted,
    /// Refused: the slots are full.
    Busy,
    /// Held: the receiver says when it was granted a slot. Dropped unanswered, or after the duration given, it is
    /// refused.
    Held(oneshot::Receiver<()>, Duration),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Room {
    Free,
    Full,
    /// The device holds half the slots while others want one.
    OwnShareTaken,
}

struct Held {
    key: RequestKey,
    device: DeviceId,
    since: Instant,
    grant: oneshot::Sender<()>,
}

#[derive(Default)]
pub(crate) struct Slots {
    active: HashMap<RequestKey, DeviceId>,
    held: VecDeque<Held>,
    /// Devices refused lately, with when: they come first for the next free slot.
    claims: Vec<(DeviceId, Instant)>,
}

impl Slots {
    /// Upload transfers running now.
    pub(crate) fn active(&self) -> usize {
        self.active.len()
    }

    /// Whether `device` may take one of `max` slots now: there is one free that nobody who waited longer is owed, and
    /// it would not hold more than half of them while someone else wants one.
    fn may_take(&mut self, device: DeviceId, max: usize, now: Instant) -> Room {
        self.claims.retain(|(_, at)| now.duration_since(*at) < CLAIM);
        let free = max.saturating_sub(self.active.len());
        // Whoever started waiting before this device is owed a slot first.
        let mine_since = self.claims.iter().find(|(d, _)| *d == device).map(|(_, at)| *at);
        let before = |at: &Instant| mine_since.is_none_or(|mine| *at < mine);
        let owed = self.held.iter().filter(|h| h.device != device && before(&h.since)).count()
            + self.claims.iter().filter(|(d, at)| *d != device && before(at)).count();
        let others_want = owed > 0 || self.active.values().any(|d| *d != device);
        let mine = self.active.values().filter(|d| **d == device).count();
        if others_want && mine >= max.div_ceil(2) && max > 1 {
            Room::OwnShareTaken
        } else if free > owed {
            Room::Free
        } else {
            Room::Full
        }
    }

    /// A request for a seed from `device`. `knows_busy` says whether it understands a busy refusal.
    pub(crate) fn take(&mut self, key: RequestKey, device: DeviceId, max: usize, knows_busy: bool, now: Instant) -> Take {
        let max = max.max(1);
        let room = self.may_take(device, max, now);
        if room == Room::Free {
            self.claims.retain(|(d, _)| *d != device);
            self.active.insert(key, device);
            return Take::Granted;
        }
        let from_peer = self.held.iter().filter(|h| h.device == device).count();
        let room_to_hold = self.held.len() < MAX_HELD && from_peer < MAX_HELD_PER_PEER;
        if knows_busy {
            // A device that already has its share is not owed the next slot: it is already being served.
            if room == Room::Full && room_to_hold {
                return self.hold(key, device, now, BUSY_HOLD);
            }
            if room == Room::Full && !self.claims.iter().any(|(d, _)| *d == device) {
                self.claims.push((device, now));
            }
            return Take::Busy;
        }
        if !room_to_hold {
            return Take::Busy;
        }
        self.hold(key, device, now, HOLD)
    }

    fn hold(&mut self, key: RequestKey, device: DeviceId, now: Instant, for_at_most: Duration) -> Take {
        let (grant, wait) = oneshot::channel();
        self.held.push_back(Held { key, device, since: now, grant });
        Take::Held(wait, for_at_most)
    }

    /// Ends a served request, and hands its slot on to the longest-held request that may take it.
    pub(crate) fn release(&mut self, key: RequestKey, max: usize, now: Instant) {
        self.active.remove(&key);
        self.hand_on(max.max(1), now);
    }

    /// Forgets a held request that stopped waiting. It keeps its claim on the next slot, from when it began to wait. A slot
    /// granted to it as it gave up is handed on, or it would stay taken with nothing sent.
    pub(crate) fn forget(&mut self, key: RequestKey, max: usize, now: Instant) {
        if let Some(i) = self.held.iter().position(|h| h.key == key) {
            if let Some(h) = self.held.remove(i) {
                if !self.claims.iter().any(|(d, _)| *d == h.device) {
                    self.claims.push((h.device, h.since));
                }
            }
        }
        if self.active.remove(&key).is_some() {
            self.hand_on(max.max(1), now);
        }
    }

    fn hand_on(&mut self, max: usize, now: Instant) {
        self.held.retain(|h| !h.grant.is_closed());
        while self.active.len() < max {
            let Some(i) = (0..self.held.len()).find(|i| {
                let device = self.held[*i].device;
                let mine = self.active.values().filter(|d| **d == device).count();
                let others_want = self.held.iter().any(|h| h.device != device) || self.active.values().any(|d| *d != device);
                !(others_want && mine >= max.div_ceil(2) && max > 1)
            }) else {
                break;
            };
            let Some(next) = self.held.remove(i) else { break };
            self.claims.retain(|(d, _)| *d != next.device);
            if next.grant.send(()).is_ok() {
                self.active.insert(next.key, next.device);
            }
        }
        let _ = now;
    }

    /// Requests held now.
    #[cfg(test)]
    fn held(&self) -> usize {
        self.held.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn granted(t: &Take) -> bool {
        matches!(t, Take::Granted)
    }

    #[test]
    fn requests_are_served_up_to_the_slots_then_refused_at_once() {
        let mut s = Slots::default();
        let now = Instant::now();
        assert!(granted(&s.take((1, 1), dev(1), 2, true, now)));
        assert!(granted(&s.take((2, 1), dev(2), 2, true, now)));
        // The hold is full, so the next is refused at once.
        let mut waits = Vec::new();
        for n in 0..MAX_HELD as u64 {
            let Take::Held(w, BUSY_HOLD) = s.take((10 + n, 1), dev(10 + n as u8), 2, true, now) else { panic!("held briefly") };
            waits.push(w);
        }
        assert!(matches!(s.take((3, 1), dev(3), 2, true, now), Take::Busy));
        assert_eq!(s.active(), 2);
        s.release((1, 1), 2, now);
        assert_eq!(s.active(), 2, "the slot went straight to the longest-held request");
    }

    #[test]
    fn a_slot_that_frees_goes_at_once_to_a_held_downloader_that_knows_busy() {
        let mut s = Slots::default();
        let now = Instant::now();
        assert!(granted(&s.take((1, 1), dev(1), 1, true, now)));
        let Take::Held(mut wait, for_at_most) = s.take((2, 1), dev(2), 1, true, now) else { panic!("held") };
        assert_eq!(for_at_most, BUSY_HOLD, "held briefly, then refused");
        assert!(wait.try_recv().is_err());
        s.release((1, 1), 1, now);
        assert!(wait.try_recv().is_ok(), "no slot stands idle while someone waits");
        // The one that just finished asks again: it is held behind nobody, and the slot is taken.
        assert!(matches!(s.take((1, 2), dev(1), 1, true, now), Take::Held(..)));
    }

    #[test]
    fn a_slot_granted_as_its_request_gave_up_is_handed_on() {
        let mut s = Slots::default();
        let now = Instant::now();
        assert!(granted(&s.take((1, 1), dev(1), 1, true, now)));
        let Take::Held(_first, _) = s.take((2, 1), dev(2), 1, false, now) else { panic!("held") };
        let Take::Held(mut second, _) = s.take((3, 1), dev(3), 1, false, now) else { panic!("held") };
        // The slot frees and goes to the first held request, whose wait ended at the same moment.
        s.release((1, 1), 1, now);
        assert_eq!(s.active(), 1);
        s.forget((2, 1), 1, now);
        assert_eq!(s.active(), 1, "the slot was not lost");
        assert!(second.try_recv().is_ok(), "it went to the next one waiting");
    }

    #[test]
    fn a_refused_downloader_gets_the_next_slot_before_one_that_just_finished() {
        let mut s = Slots::default();
        let now = Instant::now();
        assert!(granted(&s.take((1, 1), dev(1), 1, true, now)));
        // The second is held briefly and gives up before the slot frees: it keeps its claim.
        assert!(matches!(s.take((2, 1), dev(2), 1, true, now), Take::Held(..)));
        s.forget((2, 1), 1, now);
        s.release((1, 1), 1, now);
        // The first asks again straight away for its next slice: the slot is owed to the second, so the first waits.
        let Take::Held(mut first, _) = s.take((1, 2), dev(1), 1, true, now) else { panic!("held") };
        assert!(granted(&s.take((2, 2), dev(2), 1, true, now)));
        assert!(first.try_recv().is_err());
        // When the second's request ends, the first takes the slot at once.
        s.release((2, 2), 1, now);
        assert!(first.try_recv().is_ok());
        s.release((1, 2), 1, now);
        // A claim lapses, so a downloader that went away does not block the slot for good.
        assert!(granted(&s.take((4, 1), dev(4), 1, true, now)));
        assert!(matches!(s.take((5, 1), dev(5), 1, true, now), Take::Held(..)));
        s.forget((5, 1), 1, now);
        s.release((4, 1), 1, now);
        assert!(matches!(s.take((3, 1), dev(3), 1, true, now), Take::Held(..)), "the slot is owed to the fifth");
        s.forget((3, 1), 1, now);
        let later = now + CLAIM + Duration::from_secs(1);
        assert!(granted(&s.take((3, 2), dev(3), 1, true, later)));
    }

    #[test]
    fn no_peer_takes_more_than_half_while_someone_else_wants_one() {
        let mut s = Slots::default();
        let now = Instant::now();
        // Alone, a peer may use every slot.
        for r in 0..4 {
            assert!(granted(&s.take((1, r), dev(1), 4, true, now)));
        }
        let mut s = Slots::default();
        assert!(granted(&s.take((1, 1), dev(1), 4, true, now)));
        assert!(granted(&s.take((2, 1), dev(2), 4, true, now)));
        assert!(granted(&s.take((1, 2), dev(1), 4, true, now)));
        assert!(matches!(s.take((1, 3), dev(1), 4, true, now), Take::Busy), "two of four is its half");
        assert!(granted(&s.take((2, 2), dev(2), 4, true, now)));
    }

    #[test]
    fn a_downloader_that_does_not_know_busy_is_held_and_granted_when_a_slot_frees() {
        let mut s = Slots::default();
        let now = Instant::now();
        assert!(granted(&s.take((1, 1), dev(1), 1, true, now)));
        let Take::Held(mut wait, for_at_most) = s.take((2, 1), dev(2), 1, false, now) else { panic!("held") };
        assert_eq!(for_at_most, HOLD);
        assert_eq!(s.held(), 1);
        assert!(wait.try_recv().is_err(), "not yet");
        // A new client asking meanwhile does not jump the queue.
        let Take::Held(mut third, _) = s.take((3, 1), dev(3), 1, true, now) else { panic!("held") };
        s.release((1, 1), 1, now);
        assert!(wait.try_recv().is_ok(), "granted when the slot freed");
        assert!(third.try_recv().is_err(), "the later one still waits");
        assert_eq!(s.active(), 1);
        assert_eq!(s.held(), 1);
    }

    #[test]
    fn the_hold_is_bounded_and_a_request_that_stopped_waiting_is_skipped() {
        let mut s = Slots::default();
        let now = Instant::now();
        assert!(granted(&s.take((0, 0), dev(9), 1, true, now)));
        let mut waits = Vec::new();
        for r in 0..MAX_HELD_PER_PEER as u64 {
            let Take::Held(w, _) = s.take((1, r), dev(1), 1, false, now) else { panic!("held") };
            waits.push(w);
        }
        assert!(matches!(s.take((1, 99), dev(1), 1, false, now), Take::Busy), "one device's share of the hold");
        for n in 2..(2 + (MAX_HELD - MAX_HELD_PER_PEER) as u8) {
            assert!(matches!(s.take((n as u64, 0), dev(n), 1, false, now), Take::Held(..)));
        }
        assert!(matches!(s.take((50, 0), dev(50), 1, false, now), Take::Busy), "the whole hold is full");
        // The first held request gave up: the slot goes to the next one still waiting.
        let first = waits.remove(0);
        drop(first);
        s.forget((1, 0), 1, now);
        s.release((0, 0), 1, now);
        let mut second = waits.remove(0);
        assert!(second.try_recv().is_ok());
    }
}
