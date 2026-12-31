//! How the files this device sends are moving (`docs/design/08-files.md`, "Upload progress"). Two steps, each said
//! only as far as this device can see it:
//!
//! - Preparing: before its message goes out, a file is encrypted into the local blob store. `Files::add_with_progress`
//!   reports the ciphertext written, which goes out as `EngineEvent::UploadPreparing` by the file's path: the message
//!   and the attachment id do not exist yet.
//! - Sending: once the message is out, other devices fetch the ciphertext, from this device or from any other that
//!   holds it. The blob gate counts each chunk this device serves (`blob_gate::count_served`), and this book adds them
//!   up per receiving device: how many devices it is sending to now, how far the furthest of them is, and how many have
//!   had a whole copy from this device ("delivered"). A copy fetched from someone else is not counted, since this device
//!   never sees it.
//!
//! In memory only, so a restart forgets it and the card shows the file as it did before. Bounded: at most
//! [`MAX_UPLOADS`] files of [`MAX_RECEIVERS`] devices each. A file is forgotten [`FORGET_AFTER_MS`] after it last moved,
//! and at once when its blob is let go (its message deleted, see `blob_release`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use dissent_identity::DeviceId;
use serde::Serialize;

use crate::engine::{now_ms, Engine};
use crate::views::EngineEvent;

/// The most files followed at once. A new one past this drops the one that moved longest ago.
pub(crate) const MAX_UPLOADS: usize = 128;
/// The most devices followed for one file. Bytes to a device past this are not counted.
pub(crate) const MAX_RECEIVERS: usize = 256;
/// A file nothing moved for in this long is forgotten, and its card shows it as before.
pub(crate) const FORGET_AFTER_MS: u64 = 30 * 60_000;
/// Two progress events of one file are at least this far apart, like a download's.
pub(crate) const TELL_EVERY_MS: u64 = 100;
/// A device still counts as receiving for this long after its last request ended. A download in slices asks once per
/// slice, so without this the count would blink between slices.
pub(crate) const RECEIVING_MS: u64 = 2_000;
/// The span a send rate is measured over.
const RATE_MS: u64 = 1_000;

/// Where a file this device sent stands, as its card shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UploadView {
    /// Devices this device is sending the file to now.
    pub sending_to: u32,
    /// How far the furthest of them is, `0..1`. Zero while it sends to none.
    pub progress: f64,
    /// Bytes per second going out for this file now, to all of them.
    pub rate_bps: u64,
    /// Devices that had a whole copy from this device.
    pub delivered: u32,
}

/// One device fetching a file from this one.
#[derive(Debug, Default)]
struct Receiver {
    bytes: u64,
    /// Its requests for the file that are still open.
    open: u32,
    /// When its last request ended or its last bytes went.
    last_ms: u64,
}

impl Receiver {
    fn receiving(&self, now: u64) -> bool {
        self.open > 0 || now.saturating_sub(self.last_ms) < RECEIVING_MS
    }
}

/// One file this device sent.
#[derive(Debug)]
struct Upload {
    id: String,
    cipher_size: u64,
    receivers: HashMap<DeviceId, Receiver>,
    delivered: u32,
    /// When it last moved, or was sent.
    touched_ms: u64,
    /// When the UI last heard of it.
    told_ms: Option<u64>,
    /// Whether the UI last heard it as sending, so a change of that is told at once.
    told_sending: bool,
    /// A check after the last request ended is waiting, so the end is told once the count has settled.
    settling: bool,
    /// The send rate: bytes in the current span, when it began, and the rate of the last whole span.
    span_bytes: u64,
    span_ms: u64,
    rate_bps: u64,
}

impl Upload {
    fn new(id: String, cipher_size: u64, now: u64) -> Self {
        Upload {
            id,
            cipher_size,
            receivers: HashMap::new(),
            delivered: 0,
            touched_ms: now,
            told_ms: None,
            told_sending: false,
            settling: false,
            span_bytes: 0,
            span_ms: now,
            rate_bps: 0,
        }
    }

    fn view(&self, now: u64) -> UploadView {
        let size = self.cipher_size.max(1) as f64;
        let (sending_to, progress) = self
            .receivers
            .values()
            .filter(|r| r.receiving(now) && r.bytes < self.cipher_size)
            .fold((0u32, 0f64), |(n, furthest), r| (n + 1, furthest.max((r.bytes as f64 / size).min(1.0))));
        // The last whole span's rate, or the current span's once it is past due: a send that stops slows to zero.
        let rate_bps = if sending_to == 0 {
            0
        } else if now.saturating_sub(self.span_ms) > 2 * RATE_MS {
            self.span_bytes.saturating_mul(1000) / now.saturating_sub(self.span_ms).max(1)
        } else {
            self.rate_bps
        };
        UploadView { sending_to, progress, rate_bps, delivered: self.delivered }
    }

    fn expired(&self, now: u64) -> bool {
        now.saturating_sub(self.touched_ms) > FORGET_AFTER_MS && !self.receivers.values().any(|r| r.open > 0)
    }

    /// Whether the UI hears of this now: at once when it starts or stops sending, or a device got its whole copy;
    /// otherwise at most every [`TELL_EVERY_MS`].
    fn tell(&mut self, now: u64, urgent: bool) -> Tell {
        let sending = self.view(now).sending_to > 0;
        if sending != self.told_sending {
            self.told_sending = sending;
            self.told_ms = Some(now);
            return Tell::Phase;
        }
        if urgent || self.told_ms.is_none_or(|at| now.saturating_sub(at) >= TELL_EVERY_MS) {
            self.told_ms = Some(now);
            return Tell::Progress;
        }
        Tell::Nothing
    }

    fn receiver(&mut self, device: DeviceId) -> Option<&mut Receiver> {
        if !self.receivers.contains_key(&device) && self.receivers.len() >= MAX_RECEIVERS {
            return None;
        }
        Some(self.receivers.entry(device).or_default())
    }
}

/// What a change means for the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tell {
    Nothing,
    /// The progress moved: an `UploadProgress`.
    Progress,
    /// The file started or stopped being sent: an `UploadProgress`, and a `TransfersChanged` for the Transfers page.
    Phase,
}

/// The files this device sent, by blob hash. Shared between the world (whose views read it) and the blob gate (which
/// feeds it on every chunk), so neither takes the other's lock.
#[derive(Clone, Debug, Default)]
pub(crate) struct UploadBook(Arc<Mutex<HashMap<[u8; 32], Upload>>>);

impl UploadBook {
    fn lock(&self) -> MutexGuard<'_, HashMap<[u8; 32], Upload>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Follows a file this device just sent.
    pub(crate) fn track(&self, hash: [u8; 32], id: String, cipher_size: u64, now: u64) {
        let mut book = self.lock();
        book.retain(|_, u| !u.expired(now));
        if !book.contains_key(&hash) && book.len() >= MAX_UPLOADS {
            if let Some(oldest) = book.iter().min_by_key(|(_, u)| u.touched_ms).map(|(h, _)| *h) {
                book.remove(&oldest);
            }
        }
        book.entry(hash).or_insert_with(|| Upload::new(id, cipher_size, now)).touched_ms = now;
    }

    /// Stops following these blobs.
    pub(crate) fn forget(&self, hashes: &[[u8; 32]]) {
        let mut book = self.lock();
        for hash in hashes {
            book.remove(hash);
        }
    }

    /// A request of `device` for `hash` began.
    pub(crate) fn started(&self, device: DeviceId, hash: [u8; 32], now: u64) -> Tell {
        self.change(hash, now, |u| {
            if let Some(r) = u.receiver(device) {
                r.open += 1;
                r.last_ms = now;
            }
            false
        })
    }

    /// `bytes` more of `hash` went to `device`.
    pub(crate) fn served(&self, device: DeviceId, hash: [u8; 32], bytes: u64, now: u64) -> Tell {
        self.change(hash, now, |u| {
            let size = u.cipher_size;
            let Some(r) = u.receiver(device) else { return false };
            let before = r.bytes;
            r.bytes = r.bytes.saturating_add(bytes);
            r.last_ms = now;
            let crossed = before < size && r.bytes >= size;
            if crossed {
                u.delivered += 1;
            }
            u.span_bytes = u.span_bytes.saturating_add(bytes);
            let span = now.saturating_sub(u.span_ms);
            if span >= RATE_MS {
                u.rate_bps = u.span_bytes.saturating_mul(1000) / span.max(1);
                u.span_bytes = 0;
                u.span_ms = now;
            }
            crossed
        })
    }

    /// A request of `device` for `hash` ended. Returns, beside what to tell, whether a settle check should follow: the
    /// file has no open request left and none is waiting.
    pub(crate) fn ended(&self, device: DeviceId, hash: [u8; 32], now: u64) -> (Tell, bool) {
        let mut settle = false;
        let tell = self.change(hash, now, |u| {
            if let Some(r) = u.receivers.get_mut(&device) {
                r.open = r.open.saturating_sub(1);
                r.last_ms = now;
            }
            if !u.settling && !u.receivers.values().any(|r| r.open > 0) {
                u.settling = true;
                settle = true;
            }
            false
        });
        (tell, settle)
    }

    /// The settle check after the last request ended: what to tell now, and whether to check again later. A device
    /// that still counts as receiving with no request open (its bytes came after the check was set) is checked again;
    /// one with a request open is not, since that request's end sets the next check.
    pub(crate) fn settled(&self, hash: [u8; 32], now: u64) -> (Tell, bool) {
        let mut book = self.lock();
        let Some(u) = book.get_mut(&hash) else { return (Tell::Nothing, false) };
        let open = u.receivers.values().any(|r| r.open > 0);
        let again = !open && u.view(now).sending_to > 0;
        u.settling = again;
        (u.tell(now, true), again)
    }

    fn change(&self, hash: [u8; 32], now: u64, f: impl FnOnce(&mut Upload) -> bool) -> Tell {
        let mut book = self.lock();
        let Some(u) = book.get_mut(&hash) else { return Tell::Nothing };
        u.touched_ms = now;
        let urgent = f(u);
        u.tell(now, urgent)
    }

    /// The file `id`, while it is followed.
    pub(crate) fn view(&self, id: &str, now: u64) -> Option<UploadView> {
        self.lock().values().find(|u| u.id == id && !u.expired(now)).map(|u| u.view(now))
    }

    /// The file whose blob is `hash`, with its id.
    pub(crate) fn view_of_blob(&self, hash: &[u8; 32], now: u64) -> Option<(String, UploadView)> {
        self.lock().get(hash).map(|u| (u.id.clone(), u.view(now)))
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().len()
    }
}

impl Engine {
    /// A request of `device` for `hash` began. Only a file this device sent is followed.
    pub(crate) fn upload_started(&self, device: DeviceId, hash: [u8; 32]) {
        let tell = self.inner.uploads.started(device, hash, now_ms());
        self.tell_upload(hash, tell);
    }

    /// `bytes` more of `hash` went to `device`.
    pub(crate) fn upload_served(&self, device: DeviceId, hash: [u8; 32], bytes: u64) {
        let tell = self.inner.uploads.served(device, hash, bytes, now_ms());
        self.tell_upload(hash, tell);
    }

    /// A request of `device` for `hash` ended. Once the last one has, the end is told when the count has settled.
    pub(crate) fn upload_ended(&self, device: DeviceId, hash: [u8; 32]) {
        let (tell, settle) = self.inner.uploads.ended(device, hash, now_ms());
        self.tell_upload(hash, tell);
        if settle {
            let engine = self.clone();
            self.spawn_task(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(RECEIVING_MS + TELL_EVERY_MS)).await;
                    let (tell, again) = engine.inner.uploads.settled(hash, now_ms());
                    engine.tell_upload(hash, tell);
                    if !again {
                        break;
                    }
                }
            });
        }
    }

    fn tell_upload(&self, hash: [u8; 32], tell: Tell) {
        if tell == Tell::Nothing {
            return;
        }
        if let Some((attachment_id, upload)) = self.inner.uploads.view_of_blob(&hash, now_ms()) {
            self.emit(EngineEvent::UploadProgress { attachment_id, upload });
        }
        if tell == Tell::Phase {
            self.emit(EngineEvent::TransfersChanged);
        }
    }
}

/// Paces the preparing reports of one file: at most one per [`TELL_EVERY_MS`], and always the last.
#[derive(Debug, Default)]
pub(crate) struct PreparePace {
    told: Option<std::time::Instant>,
}

impl PreparePace {
    /// Whether `(done, total)` is told.
    pub(crate) fn due(&mut self, done: u64, total: u64) -> bool {
        let due = done >= total || self.told.is_none_or(|at| at.elapsed() >= Duration::from_millis(TELL_EVERY_MS));
        if due {
            self.told = Some(std::time::Instant::now());
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u64 = 1_000_000;

    fn device(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn book() -> UploadBook {
        let b = UploadBook::default();
        b.track([1; 32], "a".into(), SIZE, 0);
        b
    }

    #[test]
    fn a_file_nobody_fetches_is_sent_to_no_one() {
        let b = book();
        assert_eq!(b.view("a", 10), Some(UploadView { sending_to: 0, progress: 0.0, rate_bps: 0, delivered: 0 }));
        assert_eq!(b.view("other", 10), None, "only files this device sent are followed");
        assert_eq!(b.started(device(1), [9; 32], 10), Tell::Nothing, "a blob it did not send is not its business");
    }

    #[test]
    fn serving_a_device_counts_its_progress_and_a_whole_copy_as_delivered() {
        let b = book();
        assert_eq!(b.started(device(1), [1; 32], 100), Tell::Phase, "starting to send is told at once");
        assert_eq!(b.served(device(1), [1; 32], SIZE / 4, 250), Tell::Progress);
        assert_eq!(b.served(device(1), [1; 32], SIZE / 4, 260), Tell::Nothing, "paced to one report per 100 ms");
        let v = b.view("a", 260).expect("followed");
        assert_eq!((v.sending_to, v.progress, v.delivered), (1, 0.5, 0));
        assert_eq!(b.served(device(1), [1; 32], SIZE / 2, 270), Tell::Phase, "a whole copy ends the send at once");
        let v = b.view("a", 270).expect("followed");
        assert_eq!((v.sending_to, v.delivered), (0, 1), "a device with the whole file is no longer sent to");
        // The same device fetching again is not a second delivery.
        b.served(device(1), [1; 32], SIZE, 400);
        assert_eq!(b.view("a", 400).map(|v| v.delivered), Some(1));
    }

    #[test]
    fn the_furthest_of_several_devices_is_the_progress() {
        let b = book();
        b.started(device(1), [1; 32], 0);
        b.started(device(2), [1; 32], 0);
        b.served(device(1), [1; 32], SIZE / 10, 10);
        b.served(device(2), [1; 32], SIZE * 3 / 10, 20);
        let v = b.view("a", 20).expect("followed");
        assert_eq!(v.sending_to, 2);
        assert!((v.progress - 0.3).abs() < 1e-9, "{}", v.progress);
    }

    #[test]
    fn a_download_in_slices_does_not_blink_and_its_end_settles() {
        let b = book();
        b.started(device(1), [1; 32], 0);
        b.served(device(1), [1; 32], SIZE / 10, 10);
        let (_, settle) = b.ended(device(1), [1; 32], 20);
        assert!(settle, "the last open request ended: a settle check follows");
        assert_eq!(b.view("a", 500).map(|v| v.sending_to), Some(1), "between two slices it still counts");
        let (_, again) = b.ended(device(1), [1; 32], 30);
        assert!(!again, "one settle check at a time");
        assert_eq!(b.settled([1; 32], 1_000), (Tell::Progress, true), "bytes still counted as coming: checked again");
        assert_eq!(b.settled([1; 32], 30 + RECEIVING_MS), (Tell::Phase, false), "settled: no longer sending");
        assert_eq!(b.view("a", 30 + RECEIVING_MS).map(|v| v.sending_to), Some(0));
    }

    #[test]
    fn the_rate_follows_the_bytes_and_drops_when_they_stop() {
        let b = book();
        b.started(device(1), [1; 32], 0);
        for t in 1..=20u64 {
            b.served(device(1), [1; 32], 10_000, t * 100);
        }
        let rate = b.view("a", 2_000).expect("followed").rate_bps;
        assert!((90_000..=110_000).contains(&rate), "{rate}");
        assert_eq!(b.view("a", 6_000).map(|v| v.rate_bps), Some(0), "nothing for seconds: no rate");
    }

    #[test]
    fn the_book_is_bounded_and_forgets() {
        let b = UploadBook::default();
        for i in 0..(MAX_UPLOADS as u64 + 10) {
            let mut hash = [0u8; 32];
            hash[..8].copy_from_slice(&i.to_le_bytes());
            b.track(hash, format!("f{i}"), SIZE, i);
        }
        assert_eq!(b.len(), MAX_UPLOADS);
        assert!(b.view("f0", 200).is_none(), "the oldest went first");
        assert!(b.view(&format!("f{}", MAX_UPLOADS + 9), 200).is_some());
        assert!(b.view(&format!("f{}", MAX_UPLOADS + 9), FORGET_AFTER_MS + 1_000).is_none(), "quiet for long: forgotten");
        let one = book();
        one.forget(&[[1; 32]]);
        assert!(one.view("a", 0).is_none(), "a released blob is forgotten at once");
        let wide = book();
        for n in 0..=MAX_RECEIVERS {
            let mut d = [0u8; 32];
            d[..8].copy_from_slice(&(n as u64).to_le_bytes());
            wide.started(DeviceId(d), [1; 32], 0);
        }
        assert_eq!(wide.view("a", 0).map(|v| v.sending_to), Some(MAX_RECEIVERS as u32), "devices past the cap are not followed");
    }

    #[test]
    fn preparing_reports_are_paced_but_the_last_always_goes() {
        let mut pace = PreparePace::default();
        assert!(pace.due(1, 10));
        assert!(!pace.due(2, 10));
        assert!(pace.due(10, 10));
    }
}
