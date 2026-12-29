//! One decoder thread per shown stream.
//!
//! The thread owns its `dissent_video` decoder and reads encoded frames from a bounded queue. It exits when the queue's
//! sender is dropped, which happens when the stream is hidden, the call ends or the hub is dropped, so no thread and
//! no decoder outlives its stream. Only the latest picture is kept, in the stream's [`Slot`].

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use dissent_video::{decode, Codec, PixelFormat, VideoDecoder};

use super::gate::Gate;
use super::slot::{lock, Slot};
use super::stats::Counters;

/// Asks the call's peers for a keyframe (`Engine::request_video_keyframes`).
pub type KeyframeAsk = Arc<dyn Fn() + Send + Sync>;

/// One encoded frame on its way to a decoder.
pub(crate) struct Packet {
    pub keyframe: bool,
    pub av1: bool,
    pub frame_id: u32,
    pub payload: Vec<u8>,
}

/// What the sink and the decoder thread of one stream share.
pub(crate) struct StreamState {
    pub slot: Arc<Slot>,
    pub gate: Mutex<Gate>,
    pub stats: Counters,
    ask: KeyframeAsk,
}

impl StreamState {
    pub fn new(slot: Arc<Slot>, ask: KeyframeAsk) -> Self {
        Self { slot, gate: Mutex::new(Gate::new()), stats: Counters::default(), ask }
    }

    /// A frame was lost: the gate drops deltas until the next keyframe, and a keyframe is asked for when one is due.
    pub fn lost(&self, now: Instant) {
        let due = lock(&self.gate).lost(now);
        if due {
            self.ask_keyframe();
        }
    }

    /// Sends a keyframe request. Called outside every lock.
    pub fn ask_keyframe(&self) {
        self.stats.keyframe_request();
        (self.ask)();
    }
}

/// Counts a running decoder thread for as long as it lives, including when it unwinds.
struct Live(Arc<AtomicUsize>);

impl Drop for Live {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Starts the decoder thread of one stream.
pub(crate) fn spawn(state: Arc<StreamState>, rx: Receiver<Packet>, live: &Arc<AtomicUsize>) -> std::io::Result<JoinHandle<()>> {
    live.fetch_add(1, Ordering::SeqCst);
    // Moved into the thread; if the spawn fails the closure is dropped with it and the count goes back.
    let guard = Live(live.clone());
    let name = format!("video {}{}", state.slot.key().root_id.get(..8).unwrap_or(&state.slot.key().root_id), if state.slot.key().screen { " screen" } else { "" });
    std::thread::Builder::new().name(name).spawn(move || {
        let _guard = guard;
        run(&state, &rx);
    })
}

fn run(state: &StreamState, rx: &Receiver<Packet>) {
    let mut decoder: Option<(Codec, Box<dyn VideoDecoder>)> = None;
    // Set after a decode error: frames already queued behind the bad one are skipped until a keyframe.
    let mut broken = false;
    while let Ok(packet) = rx.recv() {
        let codec = if packet.av1 { Codec::Av1 } else { Codec::H264 };
        let usable = !broken && decoder.as_ref().is_some_and(|(c, _)| *c == codec);
        if !usable {
            if !packet.keyframe {
                state.stats.dropped();
                state.lost(Instant::now());
                continue;
            }
            // A keyframe: start a fresh decoder for it, so no state from before the gap or codec change remains.
            match decode::open(codec) {
                Ok(d) => decoder = Some((codec, d)),
                Err(e) => {
                    tracing::warn!(%e, ?codec, "video decoder did not open");
                    state.stats.error();
                    decoder = None;
                    state.lost(Instant::now());
                    continue;
                }
            }
            broken = false;
        }
        let Some((_, dec)) = decoder.as_mut() else { continue };
        let start = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| dec.decode(&packet.payload, u64::from(packet.frame_id))));
        let took = start.elapsed();
        match result {
            Ok(Ok(frames)) => {
                if let Some(frame) = frames.into_iter().last() {
                    let frame = match frame.format() {
                        PixelFormat::I420 => frame,
                        PixelFormat::Nv12 => frame.to_i420().into_owned(),
                    };
                    state.stats.decoded(took, frame.width(), frame.height());
                    state.slot.publish(frame);
                }
            }
            Ok(Err(e)) => {
                tracing::debug!(%e, "video frame did not decode");
                fail(state, &mut broken, &mut decoder);
            }
            Err(_) => {
                tracing::warn!("video decoder panicked; it restarts at the next keyframe");
                fail(state, &mut broken, &mut decoder);
            }
        }
    }
}

fn fail(state: &StreamState, broken: &mut bool, decoder: &mut Option<(Codec, Box<dyn VideoDecoder>)>) {
    state.stats.error();
    *broken = true;
    *decoder = None;
    state.lost(Instant::now());
}
