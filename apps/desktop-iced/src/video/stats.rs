//! Per-stream counters for the call stats overlay. Written by the sink and the decoder thread with relaxed atomics,
//! read by the UI as a [`VideoStats`] snapshot.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

#[derive(Debug, Default)]
pub(crate) struct Counters {
    received: AtomicU64,
    decoded: AtomicU64,
    dropped: AtomicU64,
    errors: AtomicU64,
    keyframe_requests: AtomicU64,
    decode_ns: AtomicU64,
    last_decode_ns: AtomicU64,
    width: AtomicU32,
    height: AtomicU32,
}

impl Counters {
    pub fn received(&self) {
        self.received.fetch_add(1, Relaxed);
    }

    pub fn dropped(&self) {
        self.dropped.fetch_add(1, Relaxed);
    }

    pub fn error(&self) {
        self.errors.fetch_add(1, Relaxed);
    }

    pub fn keyframe_request(&self) {
        self.keyframe_requests.fetch_add(1, Relaxed);
    }

    pub fn decoded(&self, took: Duration, width: u32, height: u32) {
        let ns = u64::try_from(took.as_nanos()).unwrap_or(u64::MAX);
        self.decoded.fetch_add(1, Relaxed);
        self.decode_ns.fetch_add(ns, Relaxed);
        self.last_decode_ns.store(ns, Relaxed);
        self.width.store(width, Relaxed);
        self.height.store(height, Relaxed);
    }

    pub fn snapshot(&self) -> VideoStats {
        let decoded = self.decoded.load(Relaxed);
        let total = self.decode_ns.load(Relaxed);
        VideoStats {
            received: self.received.load(Relaxed),
            decoded,
            dropped: self.dropped.load(Relaxed),
            decode_errors: self.errors.load(Relaxed),
            keyframe_requests: self.keyframe_requests.load(Relaxed),
            avg_decode: Duration::from_nanos(total.checked_div(decoded).unwrap_or(0)),
            last_decode: Duration::from_nanos(self.last_decode_ns.load(Relaxed)),
            width: self.width.load(Relaxed),
            height: self.height.load(Relaxed),
        }
    }
}

/// One stream's counters since it was shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoStats {
    /// Frames the engine handed over for this stream.
    pub received: u64,
    /// Frames decoded to a picture.
    pub decoded: u64,
    /// Frames dropped: the decoder queue was full, or the stream waited for a keyframe.
    pub dropped: u64,
    /// Frames the decoder failed on.
    pub decode_errors: u64,
    /// Keyframe requests this stream sent.
    pub keyframe_requests: u64,
    /// Mean decode time per decoded frame.
    pub avg_decode: Duration,
    /// Decode time of the latest frame.
    pub last_decode: Duration,
    /// Size of the latest decoded picture; 0 before the first.
    pub width: u32,
    pub height: u32,
}
