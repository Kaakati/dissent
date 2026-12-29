//! Call video, decoded natively: the replacement for the Tauri window's WebCodecs path (docs/design/20-native-ui-iced.md,
//! "Video goes straight to the GPU").
//!
//! ```text
//! engine call loop ── EncodedSink ──> VideoHub ── bounded queue (3) ──> decoder thread (one per shown stream)
//!                                        │ hidden stream: dropped, no decode, no JPEG       │
//!                                        │ queue full / decode error: drop until keyframe,  │ latest picture only
//!                                        │ ask for a keyframe (≤ 1/s per stream)            v
//!                                        └──────── subscription: FrameReady ───────── Slot (one frame)
//!                                                  (≤ 1 pending per stream)               │ taken in prepare
//!                                                                                         v
//!                                                         VideoTile (shader widget) ─> persistent Y/U/V textures
//! ```
//!
//! Wiring, in the app: create one [`VideoHub`] per engine (at boot, keyed by the engine generation) and keep it in
//! the app state; batch [`VideoHub::subscription`] (mapped to a message whose handler does nothing: the message alone
//! makes Iced redraw); call [`VideoHub::set_shown`] whenever the set of visible video tiles or their widths change,
//! and [`VideoHub::hide_all`] when the call ends; draw with `hub.tile(&key).map(|t| t.fit(..).view())`; read
//! [`VideoHub::stats`] for the stats overlay. A stream in the pop-out window is the same key shown in that window's
//! view.

mod gate;
mod hub;
mod slot;
mod stats;
mod tile;
mod worker;

#[cfg(test)]
mod tests;

pub use gate::ASK_EVERY;
pub use hub::{VideoHub, QUEUE};
pub use slot::FrameReady;
pub use stats::VideoStats;
pub use tile::{Fit, VideoTile};
pub use worker::KeyframeAsk;

/// One received video stream: a peer's camera, or their shared screen.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamKey {
    /// The sender's root id, as `EncodedVideo::root_id`.
    pub root_id: String,
    pub screen: bool,
}

impl StreamKey {
    pub fn camera(root_id: impl Into<String>) -> Self {
        Self { root_id: root_id.into(), screen: false }
    }

    pub fn screen(root_id: impl Into<String>) -> Self {
        Self { root_id: root_id.into(), screen: true }
    }
}
