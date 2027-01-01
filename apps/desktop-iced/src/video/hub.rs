//! The hub: takes every received camera and screen frame from the engine, still encoded, and routes it to the decoder
//! thread of its stream.
//!
//! ## The sink's return value
//!
//! The engine calls the sink for every received video frame. `false` makes the engine decode the frame itself and
//! emit a JPEG preview (`EngineEvent::VideoFrame`); `true` means the sink took it. While the hub lives, the sink
//! returns `true` for every frame:
//! - a shown stream's frame goes to its decoder (or is dropped by the drop-until-keyframe policy);
//! - a hidden stream's frame is dropped on the spot.
//!
//! So a stream nobody shows costs neither a decode nor a JPEG. The Iced app draws remote video only through the hub,
//! so it never needs the JPEG previews of remote streams; the self preview is not affected (the engine emits it from
//! its own capture). [`VideoHub::show`] also tells the engine the tile's width (`Engine::set_video_tile`), and
//! [`VideoHub::hide`] removes it, so the sender or relay can pick a smaller layer or stop sending.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::Instant;

use dissent_core::{EncodedSink, EncodedVideo, Engine};
use iced::futures::stream::{self, Stream};
use iced::Subscription;

use super::gate::Verdict;
use super::slot::{lock, FrameReady, SignalBus, Slot};
use super::stats::VideoStats;
use super::tile::VideoTile;
use super::worker::{self, KeyframeAsk, Packet, StreamState};
use super::StreamKey;

/// Encoded frames waiting for one decoder. Past this the decoder is behind: newer frames are dropped until the next
/// keyframe instead of queueing latency.
pub const QUEUE: usize = 3;

struct Route {
    tx: SyncSender<Packet>,
    state: Arc<StreamState>,
    worker: JoinHandle<()>,
    width: u32,
}

/// The part the engine's sink reaches, through a `Weak`. It holds no `Engine`, so the sink stored in the engine
/// never keeps the engine alive.
pub(crate) struct Router {
    routes: Mutex<HashMap<StreamKey, Route>>,
    bus: Arc<SignalBus>,
    ask: KeyframeAsk,
    live: Arc<AtomicUsize>,
    /// Decoder threads of hidden streams. They end on their own once their queue drains; joined on drop.
    ended: Mutex<Vec<JoinHandle<()>>>,
}

impl Router {
    fn new(ask: KeyframeAsk) -> Self {
        Self {
            routes: Mutex::new(HashMap::new()),
            bus: Arc::new(SignalBus::default()),
            ask,
            live: Arc::new(AtomicUsize::new(0)),
            ended: Mutex::new(Vec::new()),
        }
    }

    /// Routes one received frame. Returns what the engine's sink returns: always true (see the module docs).
    pub(crate) fn route(&self, frame: EncodedVideo, now: Instant) -> bool {
        let EncodedVideo { root_id, screen, av1, keyframe, frame_id, payload } = frame;
        let key = StreamKey { root_id, screen };
        let (state, ask) = {
            let routes = lock(&self.routes);
            let Some(route) = routes.get(&key) else {
                // Not shown: dropped here, with no decode and no JPEG.
                return true;
            };
            let state = &route.state;
            state.stats.received();
            let mut gate = lock(&state.gate);
            let ask = match gate.admit(keyframe, now) {
                Verdict::Drop { ask } => {
                    state.stats.dropped();
                    ask
                }
                Verdict::Pass => match route.tx.try_send(Packet { keyframe, av1, frame_id, payload }) {
                    Ok(()) => false,
                    Err(TrySendError::Full(_)) => {
                        state.stats.dropped();
                        gate.lost(now)
                    }
                    // The thread is gone (it can only end early by a panic outside the decoder).
                    Err(TrySendError::Disconnected(_)) => {
                        state.stats.dropped();
                        false
                    }
                },
            };
            (state.clone(), ask)
        };
        if ask {
            state.ask_keyframe();
        }
        true
    }

    /// Starts the decoder of a stream that is not shown yet. Returns false when the thread could not start.
    fn start(&self, key: &StreamKey, width: u32) -> bool {
        let slot = Arc::new(Slot::new(key.clone(), self.bus.clone()));
        let state = Arc::new(StreamState::new(slot, self.ask.clone()));
        let (tx, rx) = sync_channel(QUEUE);
        let worker = match worker::spawn(state.clone(), rx, &self.live) {
            Ok(worker) => worker,
            Err(e) => {
                tracing::warn!(%e, "video decoder thread did not start");
                return false;
            }
        };
        lock(&self.routes).insert(key.clone(), Route { tx, state: state.clone(), worker, width });
        // The decoder starts at a keyframe; ask for one now instead of waiting for the first delta.
        state.lost(Instant::now());
        true
    }

    /// Stops a stream's decoder: its queue's sender is dropped, so the thread exits after the frame it is on.
    fn stop(&self, key: &StreamKey) -> bool {
        let route = lock(&self.routes).remove(key);
        let Some(route) = route else { return false };
        drop(route.tx);
        let mut ended = lock(&self.ended);
        ended.retain(|h| !h.is_finished());
        ended.push(route.worker);
        true
    }

    /// A new subscription: signals go to it, and a picture already waiting is signalled again.
    fn connect(&self) -> tokio::sync::mpsc::UnboundedReceiver<FrameReady> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.bus.connect(tx);
        for route in lock(&self.routes).values() {
            route.state.slot.resignal();
        }
        rx
    }

    fn join_ended(&self) {
        let ended = std::mem::take(&mut *lock(&self.ended));
        for handle in ended {
            let _ = handle.join();
        }
    }
}

impl Drop for Router {
    fn drop(&mut self) {
        let routes = std::mem::take(&mut *lock(&self.routes));
        let mut ended = std::mem::take(&mut *lock(&self.ended));
        // Dropping each route drops its sender; its thread ends after the frame it is decoding.
        ended.extend(routes.into_values().map(|r| r.worker));
        for handle in ended {
            let _ = handle.join();
        }
    }
}

/// The app's video: owned by the app state (one per engine), never global.
pub struct VideoHub {
    router: Arc<Router>,
    engine: Option<Engine>,
    generation: u64,
    /// This device's own camera and screen drawn now, with their physical widths (see [`VideoHub::set_own`]).
    own: HashMap<StreamKey, u32>,
}

impl VideoHub {
    /// Installs the hub's sink on `engine`. `generation` is the engine's generation, which keys the subscription.
    /// One hub per engine: dropping a hub removes the engine's sink.
    pub fn new(engine: &Engine, generation: u64) -> Self {
        let asker = engine.clone();
        let ask: KeyframeAsk = Arc::new(move || {
            // Fails only when no call is running, when there is nobody to ask.
            let _ = asker.request_video_keyframes();
        });
        let router = Arc::new(Router::new(ask));
        let weak = Arc::downgrade(&router);
        let sink: EncodedSink = Arc::new(move |frame| match weak.upgrade() {
            Some(router) => router.route(frame, Instant::now()),
            // The hub is being dropped: nobody shows anything.
            None => true,
        });
        engine.set_encoded_video_sink(Some(sink));
        Self { router, engine: Some(engine.clone()), generation, own: HashMap::new() }
    }

    /// A hub with no engine, for tests that push frames themselves.
    #[cfg(test)]
    pub(crate) fn detached(ask: KeyframeAsk) -> Self {
        Self { router: Arc::new(Router::new(ask)), engine: None, generation: 0, own: HashMap::new() }
    }

    /// Hands one frame to the hub as the engine's sink would.
    #[cfg(test)]
    pub(crate) fn push(&self, frame: EncodedVideo) -> bool {
        self.router.route(frame, Instant::now())
    }

    /// Shows a stream in a tile `width` physical pixels wide: starts its decoder if it has none, and tells the
    /// engine the width (which picks the layer the sender sends). Calling it again only updates the width.
    pub fn show(&mut self, key: StreamKey, width: u32) {
        let changed = {
            let mut routes = lock(&self.router.routes);
            match routes.get_mut(&key) {
                Some(route) if route.width == width => return,
                Some(route) => {
                    route.width = width;
                    true
                }
                None => false,
            }
        };
        if !changed && !self.router.start(&key, width) {
            return;
        }
        if let Some(engine) = &self.engine {
            engine.set_video_tile(&key.root_id, key.screen, width.max(1));
        }
    }

    /// Hides a stream: its decoder thread ends, its picture is dropped, and the engine stops asking for it.
    pub fn hide(&mut self, key: &StreamKey) {
        if self.router.stop(key) {
            if let Some(engine) = &self.engine {
                engine.set_video_tile(&key.root_id, key.screen, 0);
            }
        }
    }

    /// Makes `shown` the whole set of shown streams with their widths: starts, resizes and stops as needed.
    pub fn set_shown(&mut self, shown: impl IntoIterator<Item = (StreamKey, u32)>) {
        let shown: HashMap<StreamKey, u32> = shown.into_iter().collect();
        let gone: Vec<StreamKey> = lock(&self.router.routes).keys().filter(|k| !shown.contains_key(*k)).cloned().collect();
        for key in &gone {
            self.hide(key);
        }
        for (key, width) in shown {
            self.show(key, width);
        }
    }

    /// Makes `own` the whole set of this device's own tiles with their physical widths. Nothing is decoded for them:
    /// the engine makes its previews of this device's capture that wide (`Engine::set_video_tile` with the own root),
    /// so a shared screen's self view is as sharp as its tile, not a small picture stretched over it.
    pub fn set_own(&mut self, own: impl IntoIterator<Item = (StreamKey, u32)>) {
        let own: HashMap<StreamKey, u32> = own.into_iter().collect();
        if own == self.own {
            return;
        }
        if let Some(engine) = &self.engine {
            for key in self.own.keys().filter(|k| !own.contains_key(*k)) {
                engine.set_video_tile(&key.root_id, key.screen, 0);
            }
            for (key, width) in &own {
                engine.set_video_tile(&key.root_id, key.screen, (*width).max(1));
            }
        }
        self.own = own;
    }

    /// This device's own tiles as last set, with their widths.
    #[cfg(test)]
    pub(crate) fn own(&self) -> &HashMap<StreamKey, u32> {
        &self.own
    }

    /// Hides every stream, as when the call ends.
    pub fn hide_all(&mut self) {
        self.set_shown([]);
        self.set_own([]);
    }

    /// The tile that draws a shown stream; `None` when the stream is not shown.
    pub fn tile(&self, key: &StreamKey) -> Option<VideoTile> {
        lock(&self.router.routes).get(key).map(|r| VideoTile::new(r.state.slot.clone()))
    }

    /// The streams shown now.
    pub fn shown(&self) -> Vec<StreamKey> {
        lock(&self.router.routes).keys().cloned().collect()
    }

    /// A shown stream's counters, for the call stats overlay.
    pub fn stats(&self, key: &StreamKey) -> Option<VideoStats> {
        lock(&self.router.routes).get(key).map(|r| r.state.stats.snapshot())
    }

    /// Decoder threads running now. Zero once no stream is shown and the hidden ones finished their last frame.
    pub fn live_workers(&self) -> usize {
        self.router.live.load(Ordering::SeqCst)
    }

    /// Waits for the decoder threads of hidden streams to end. They end on their own within one decode; this is for
    /// tests and shutdown paths that must see them gone.
    pub fn join_ended(&self) {
        self.router.join_ended();
    }

    /// The latest picture of a stream, taken as the tile would take it.
    #[cfg(test)]
    pub(crate) fn take_frame(&self, key: &StreamKey) -> Option<dissent_video::Frame> {
        lock(&self.router.routes).get(key).and_then(|r| r.state.slot.take())
    }

    /// Shows a stream whose decoder is the caller: the returned receiver is its queue, and no thread runs.
    #[cfg(test)]
    pub(crate) fn attach(&self, key: &StreamKey) -> std::sync::mpsc::Receiver<Packet> {
        let slot = Arc::new(Slot::new(key.clone(), self.router.bus.clone()));
        let state = Arc::new(StreamState::new(slot, self.router.ask.clone()));
        let (tx, rx) = sync_channel(QUEUE);
        let worker = std::thread::spawn(|| {});
        lock(&self.router.routes).insert(key.clone(), Route { tx, state, worker, width: 1 });
        rx
    }

    #[cfg(test)]
    pub(crate) fn route_at(&self, frame: EncodedVideo, now: Instant) -> bool {
        self.router.route(frame, now)
    }

    /// Puts a picture in a stream's slot as its decoder would.
    #[cfg(test)]
    pub(crate) fn publish(&self, key: &StreamKey, frame: dissent_video::Frame) {
        let slot = lock(&self.router.routes).get(key).map(|r| r.state.slot.clone());
        if let Some(slot) = slot {
            slot.publish(frame);
        }
    }

    #[cfg(test)]
    pub(crate) fn live_counter(&self) -> Arc<AtomicUsize> {
        self.router.live.clone()
    }

    /// The stream the subscription runs.
    #[cfg(test)]
    pub(crate) fn signal_stream(&self) -> impl Stream<Item = FrameReady> + Send + use<> {
        signals(&SubKey { generation: self.generation, router: Arc::downgrade(&self.router) })
    }

    /// `FrameReady` for each stream whose new picture is waiting to be drawn; at most one pending per stream.
    pub fn subscription(&self) -> Subscription<FrameReady> {
        Subscription::run_with(SubKey { generation: self.generation, router: Arc::downgrade(&self.router) }, signals)
    }
}

impl Drop for VideoHub {
    fn drop(&mut self) {
        if let Some(engine) = &self.engine {
            engine.set_encoded_video_sink(None);
            for key in lock(&self.router.routes).keys().chain(self.own.keys()) {
                engine.set_video_tile(&key.root_id, key.screen, 0);
            }
        }
        // The router drops with the last `Arc` (this one; the sink and the subscription hold `Weak`s), joining every
        // decoder thread.
    }
}

struct SubKey {
    generation: u64,
    router: Weak<Router>,
}

impl Hash for SubKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.generation.hash(state);
        (self.router.as_ptr() as usize).hash(state);
    }
}

fn signals(key: &SubKey) -> impl Stream<Item = FrameReady> + use<> {
    // Holds only the receiver: when the hub is dropped the sender goes with it and the stream ends.
    let rx = key.router.upgrade().map(|router| router.connect());
    stream::unfold(rx, |rx| async move {
        let mut rx = rx?;
        let ready = rx.recv().await?;
        Some((ready, Some(rx)))
    })
}
