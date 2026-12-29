//! The latest decoded picture of one stream, and the coalesced redraw signal.
//!
//! A decoder thread [`Slot::publish`]es each picture into its stream's slot, replacing the one before: there is no
//! queue of decoded frames, so a slow UI never makes memory grow and always draws the newest picture. The first
//! picture after the UI took the last one sends one [`FrameReady`] signal; later pictures send nothing until the
//! tile takes the frame ([`Slot::take`], done in the shader's `prepare`). So at most one signal per stream is ever
//! pending, the UI redraws at most at the stream's frame rate, and a window that is not drawn (minimised) stops
//! getting signals altogether.

use std::sync::{Arc, Mutex, MutexGuard};

use dissent_video::Frame;
use tokio::sync::mpsc::UnboundedSender;

use super::StreamKey;

/// A new picture of a stream is ready to draw.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FrameReady(pub StreamKey);

/// Where `FrameReady` signals go: the sender of the running subscription, when there is one.
#[derive(Debug, Default)]
pub(crate) struct SignalBus {
    tx: Mutex<Option<UnboundedSender<FrameReady>>>,
}

impl SignalBus {
    /// Sends one signal. False when no subscription listens, so the caller does not mark one pending.
    fn send(&self, key: &StreamKey) -> bool {
        lock(&self.tx).as_ref().is_some_and(|tx| tx.send(FrameReady(key.clone())).is_ok())
    }

    /// Makes `tx` the subscription's sender, replacing (and closing) any earlier one.
    pub fn connect(&self, tx: UnboundedSender<FrameReady>) {
        *lock(&self.tx) = Some(tx);
    }
}

#[derive(Default)]
struct Latest {
    frame: Option<Frame>,
    /// A signal for this stream was sent and the tile has not taken a frame since.
    pending: bool,
}

pub struct Slot {
    key: StreamKey,
    bus: Arc<SignalBus>,
    latest: Mutex<Latest>,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot").field("key", &self.key).finish_non_exhaustive()
    }
}

impl Slot {
    pub(crate) fn new(key: StreamKey, bus: Arc<SignalBus>) -> Self {
        Self { key, bus, latest: Mutex::new(Latest::default()) }
    }

    pub fn key(&self) -> &StreamKey {
        &self.key
    }

    /// Puts `frame` in the slot, dropping a picture the UI has not taken yet, and signals if none is pending.
    pub(crate) fn publish(&self, frame: Frame) {
        let mut latest = lock(&self.latest);
        latest.frame = Some(frame);
        if !latest.pending {
            // Sent under the lock, so a `take` racing with this publish cannot clear `pending` between the check and
            // the send and leave a picture without a signal.
            latest.pending = self.bus.send(&self.key);
        }
    }

    /// Takes the newest picture, if one landed since the last take, and consumes the pending signal.
    pub fn take(&self) -> Option<Frame> {
        let mut latest = lock(&self.latest);
        latest.pending = false;
        latest.frame.take()
    }

    /// Sends the signal again after the subscription restarted, when a picture is waiting; otherwise clears it.
    pub(crate) fn resignal(&self) {
        let mut latest = lock(&self.latest);
        latest.pending = latest.frame.is_some() && self.bus.send(&self.key);
    }

    #[cfg(test)]
    pub(crate) fn pending(&self) -> bool {
        lock(&self.latest).pending
    }
}

/// Locks `m`, carrying on with the data if a thread panicked while holding it: every value guarded here stays
/// consistent after each single assignment.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dissent_video::PixelFormat;

    fn frame(w: u32, h: u32, pts: u64) -> Frame {
        Frame::new(w, h, PixelFormat::I420, pts, vec![0; dissent_video::frame::frame_len(w, h)]).unwrap()
    }

    fn slot() -> (Arc<Slot>, tokio::sync::mpsc::UnboundedReceiver<FrameReady>) {
        let bus = Arc::new(SignalBus::default());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        bus.connect(tx);
        (Arc::new(Slot::new(StreamKey::camera("alice"), bus)), rx)
    }

    fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<FrameReady>) -> usize {
        let mut n = 0;
        while rx.try_recv().is_ok() {
            n += 1;
        }
        n
    }

    #[test]
    fn many_pictures_before_a_take_send_one_signal_and_keep_only_the_newest() {
        let (slot, mut rx) = slot();
        for pts in 0..10 {
            slot.publish(frame(4, 4, pts));
        }
        assert_eq!(drain(&mut rx), 1, "one signal for ten pictures");
        assert!(slot.pending());
        assert_eq!(slot.take().map(|f| f.pts_us()), Some(9), "the newest picture");
        assert!(!slot.pending());
        assert!(slot.take().is_none(), "a picture is taken once");
    }

    #[test]
    fn a_picture_after_a_take_signals_again() {
        let (slot, mut rx) = slot();
        slot.publish(frame(4, 4, 0));
        slot.take();
        slot.publish(frame(4, 4, 1));
        assert_eq!(drain(&mut rx), 2);
    }

    #[test]
    fn no_signal_while_nobody_takes_pictures() {
        let (slot, mut rx) = slot();
        slot.publish(frame(4, 4, 0));
        assert_eq!(drain(&mut rx), 1);
        // The window is minimised: nothing draws, so nothing takes. A minute of video costs no further UI wake-up.
        for pts in 1..1800 {
            slot.publish(frame(4, 4, pts));
        }
        assert_eq!(drain(&mut rx), 0);
    }

    #[test]
    fn without_a_subscription_nothing_is_marked_pending_and_a_new_one_gets_the_waiting_picture() {
        let bus = Arc::new(SignalBus::default());
        let slot = Slot::new(StreamKey::screen("bob"), bus.clone());
        slot.publish(frame(4, 4, 0));
        assert!(!slot.pending(), "no listener: no pending signal that nobody would consume");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        bus.connect(tx);
        slot.resignal();
        assert_eq!(rx.try_recv().ok(), Some(FrameReady(StreamKey::screen("bob"))));
        assert!(slot.pending());
    }
}
