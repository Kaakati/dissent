//! Tests of the call area. The unit tests drive the state with made-up calls and a detached video hub; the
//! engine-backed tests run two loopback engines and only through
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::`.
//!
//! The area is driven on its own, as the app drives it: engine events go through `on_event_task`, `on_event` and
//! `flush`, user actions through `update`, and every task's output is fed back until nothing is left. Window tasks
//! are dropped here, and `Msg::Out` is the app's to handle.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use dissent_core::{
    CallQuality, CallRoute, CallScope, CallView, Engine, EngineEvent, ParticipantView, PathView, TestCapture, Topology,
};
use iced::futures::StreamExt;
use iced::{Size, Task};
use iced_runtime::Action;
use tokio::sync::broadcast;

use super::{Board, Ended, Msg, Out, Place, Snapshot, State, Toggle};
use dissent_ui_model::call_end::{CallKind, EndReason, RosterSound};
use crate::areas::Cx;
use crate::store::Route;
use crate::testing;
use crate::video::{StreamKey, VideoHub};

const ME: &str = "me";
const BOB: &str = "bob";

fn person(root: &str, screen: bool) -> ParticipantView {
    ParticipantView {
        root_id: root.into(),
        display_name: root.to_uppercase(),
        muted: false,
        deafened: false,
        video: false,
        speaking: false,
        forwarder: false,
        path: PathView::Direct,
        video_paused: false,
        screen_paused: false,
        screen,
        screen_audio: false,
    }
}

fn dm_call(peer: &str, screen: bool) -> CallView {
    CallView {
        id: "call".into(),
        scope: CallScope::Dm,
        peer: Some(peer.into()),
        peer_name: None,
        muted: false,
        deafened: false,
        camera: false,
        started_ms: 0,
        route: CallRoute { kind: "direct".into(), title: "Direct".into(), detail: String::new() },
        participants: vec![person(peer, screen)],
        topology: Topology::P2p,
        quality: CallQuality { rtt_ms: None, loss_pct: 0.0, jitter_ms: 0.0, flagged: 0 },
        key_epoch: 0,
        frames_received: 0,
        cannot_decrypt: false,
        forwarded_by: None,
        self_speaking: false,
        channel_name: None,
        community_name: None,
    }
}

/// Puts `call` in the state as if the engine had read it.
fn with_call(state: &mut State, call: Option<CallView>) {
    let (_, handle) = Task::<Msg>::none().abortable();
    let g = state.snapshot.begin(handle);
    state.snapshot.finish(g, Arc::new(Snapshot { call, me_root: ME.into(), me_name: "Me".into() }));
}

fn hub() -> VideoHub {
    let asks = Arc::new(AtomicUsize::new(0));
    VideoHub::detached(Arc::new(move || {
        asks.fetch_add(1, Ordering::SeqCst);
    }))
}

fn dm(peer: &str) -> Route {
    Route::Dm { peer: peer.into() }
}

#[test]
fn the_call_board_shows_only_where_the_call_is() {
    let mut s = State::default();
    let lounge = Route::Server { community: "c".into(), channel: Some("v".into()) };
    assert_eq!(s.board(&Route::Home, false), None);
    assert_eq!(s.board(&lounge, true), Some(Board::Idle));
    assert_eq!(s.board(&lounge, false), None, "a text channel keeps its chat");
    with_call(&mut s, Some(dm_call(BOB, false)));
    assert_eq!(s.board(&dm(BOB), false), Some(Board::Call));
    assert_eq!(s.board(&dm("carol"), false), None);
    s.joining = Some((Place::of_route(&lounge).expect("a place"), "#v".into()));
    assert_eq!(s.board(&lounge, true), Some(Board::Joining));
}

#[test]
fn an_ended_call_shows_its_summary_only_where_it_was() {
    let mut s = State::default();
    let lounge = Route::Server { community: "c".into(), channel: Some("v".into()) };
    s.ended = Some(Ended {
        place: Place::of_route(&lounge).expect("a place"),
        kind: CallKind::Channel,
        name: "#v".into(),
        reason: EndReason::Alone,
        lasted_ms: 60_000,
        people: Vec::new(),
        at_ms: 0,
        shown: true,
    });
    assert_eq!(s.board(&lounge, true), Some(Board::Ended), "the summary takes the Join board's place");
    assert_eq!(s.board(&dm(BOB), false), None);
    with_call(&mut s, Some(dm_call(BOB, false)));
    assert_eq!(s.board(&dm(BOB), false), Some(Board::Call));
    assert_eq!(s.board(&lounge, true), Some(Board::Idle), "in another call, the channel offers to join again");
    s.now_ms = super::ENDED_BAR_MS;
    assert!(s.ended_recently().is_none(), "the call bar lets go of it after a few seconds");
}

#[test]
fn tiles_are_decoded_only_while_the_call_screen_shows_them() {
    let mut s = State::default();
    let mut video = hub();
    with_call(&mut s, Some(dm_call(BOB, true)));
    s.stage = Some(Size::new(800.0, 600.0));
    s.scale = 1.5;

    s.sync_video(&dm(BOB), Some(&mut video));
    let screen = StreamKey::screen(BOB);
    let mut shown = video.shown();
    shown.sort_by_key(|k| !k.screen);
    assert_eq!(shown, vec![screen.clone(), StreamKey::camera(BOB)], "the shared screen fills the stage, Bob's camera is in the strip");
    let width = s.shown.iter().find(|(k, _)| *k == screen).map(|(_, w)| *w);
    assert_eq!(width, Some(((800.0 - 16.0) * 1.5_f32).round() as u32), "the hub is told physical pixels");

    // Browsing elsewhere, hidden to the tray, or collapsed: nothing is decoded.
    s.sync_video(&Route::Home, Some(&mut video));
    assert!(video.shown().is_empty());
    s.sync_video(&dm(BOB), Some(&mut video));
    s.main_visible = false;
    s.sync_video(&dm(BOB), Some(&mut video));
    assert!(video.shown().is_empty());
    s.main_visible = true;
    s.collapsed = true;
    s.sync_video(&dm(BOB), Some(&mut video));
    assert!(video.shown().is_empty());
    s.collapsed = false;

    // The call ends: every decoder goes.
    s.sync_video(&dm(BOB), Some(&mut video));
    // The decoders of the streams hidden above end on their own once their queues close; wait for them, so only
    // the two shown now are counted.
    video.join_ended();
    assert_eq!(video.live_workers(), 2);
    with_call(&mut s, None);
    s.sync_video(&dm(BOB), Some(&mut video));
    assert!(video.shown().is_empty());
    video.join_ended();
    assert_eq!(video.live_workers(), 0);
}

#[test]
fn a_grid_decodes_every_remote_camera_and_never_your_own() {
    let mut s = State::default();
    let mut video = hub();
    with_call(&mut s, Some(dm_call(BOB, false)));
    s.stage = Some(Size::new(800.0, 400.0));
    s.sync_video(&dm(BOB), Some(&mut video));
    assert_eq!(video.shown(), vec![StreamKey::camera(BOB)]);
    assert!(s.shown.iter().all(|(k, _)| k.root_id != ME));
    with_call(&mut s, None);
    s.sync_video(&dm(BOB), Some(&mut video));
    video.join_ended();
}

#[test]
fn a_popped_out_screen_is_decoded_for_its_window_alone() {
    let mut s = State::default();
    let mut video = hub();
    with_call(&mut s, Some(dm_call(BOB, true)));
    s.stage = Some(Size::new(800.0, 600.0));
    s.popout = Some(super::Popout {
        window: Some(iced::window::Id::unique()),
        root_id: BOB.into(),
        name: "BOB".into(),
        size: Some(Size::new(1000.0, 600.0)),
        scale: 2.0,
        fullscreen: false,
        on_top: false,
    });
    // Browsing elsewhere keeps the pop-out's stream: its window is on screen.
    s.sync_video(&Route::Home, Some(&mut video));
    assert_eq!(s.shown, vec![(StreamKey::screen(BOB), 2000)]);
    // On the call screen the stage shows Bob's camera tile instead of a second copy of the screen.
    s.sync_video(&dm(BOB), Some(&mut video));
    assert_eq!(s.shown.iter().filter(|(k, _)| k.screen).count(), 1);
    with_call(&mut s, None);
    s.popout = None;
    s.sync_video(&dm(BOB), Some(&mut video));
    video.join_ended();
}

// ----- Engine-backed -----

struct Side {
    engine: Engine,
    rx: broadcast::Receiver<EngineEvent>,
    state: State,
    route: Route,
    video: Option<VideoHub>,
    outs: Vec<Out>,
}

impl Side {
    async fn new(name: &str) -> Self {
        let (engine, rx, _dir) = testing::engine(name).await;
        engine.set_test_capture(TestCapture::Pattern);
        engine.set_display_name(name.into()).await.expect("display name");
        Self { engine, rx, state: State::default(), route: Route::Home, video: None, outs: Vec::new() }
    }

    fn root(&self) -> String {
        self.engine.me().root_id
    }

    async fn settle(&mut self, task: Task<Msg>) {
        let mut queue = VecDeque::from([task]);
        while let Some(task) = queue.pop_front() {
            let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
            while let Some(action) = stream.next().await {
                if let Action::Output(msg) = action {
                    if let Msg::Out(o) = &msg {
                        self.outs.push(o.clone());
                    }
                    let cx = Cx { engine: &self.engine, services: None, route: &self.route };
                    queue.push_back(self.state.update(msg, &cx, self.video.as_mut()));
                }
            }
        }
    }

    async fn act(&mut self, msg: Msg) {
        let cx = Cx { engine: &self.engine, services: None, route: &self.route };
        let task = self.state.update(msg, &cx, self.video.as_mut());
        self.settle(task).await;
    }

    async fn pump(&mut self) {
        loop {
            match self.rx.try_recv() {
                Ok(event) => {
                    let cx = Cx { engine: &self.engine, services: None, route: &self.route };
                    let first = self.state.on_event_task(&event, &cx);
                    let task = if self.state.on_event(&event) { Task::batch([first, self.state.flush(&cx)]) } else { first };
                    self.settle(task).await;
                }
                Err(broadcast::error::TryRecvError::Lagged(_)) => {
                    let cx = Cx { engine: &self.engine, services: None, route: &self.route };
                    let task = self.state.resync(&cx);
                    self.settle(task).await;
                }
                Err(_) => break,
            }
        }
        // The app runs a sync after every message; a tick stands for that here.
        self.act(Msg::Tick).await;
    }

    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            self.pump().await;
            if done(self) {
                return;
            }
            assert!(tokio::time::Instant::now() < end, "timed out waiting until {what}");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }
}

async fn contacts(a: &Side, b: &Side) {
    a.engine.add_contact(&b.engine.contact_link()).await.expect("a adds b");
    b.engine.add_contact(&a.engine.contact_link()).await.expect("b adds a");
    let end = tokio::time::Instant::now() + Duration::from_secs(60);
    let lists = |e: &Engine, root: &str| e.list_contacts().contacts.iter().any(|c| c.root_id == root);
    while !(lists(&a.engine, &b.root()) && lists(&b.engine, &a.root())) {
        assert!(tokio::time::Instant::now() < end, "contacts never listed each other");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::"]
async fn a_dm_call_rings_shows_decoded_camera_tiles_and_ends_with_no_decoders() {
    let mut alice = Side::new("alice").await;
    let mut bob = Side::new("bob").await;
    contacts(&alice, &bob).await;
    let (a_root, b_root) = (alice.root(), bob.root());
    alice.route = dm(&b_root);
    bob.route = dm(&a_root);
    bob.video = Some(VideoHub::new(&bob.engine, 1));

    // Alice calls; Bob's area rings with Alice as the caller.
    alice.act(Msg::StartCall(Place::Dm { peer: b_root.clone() })).await;
    assert!(alice.state.call().is_some(), "the caller is in the call at once");
    bob.until("bob's area rings", |s| s.state.ringing().is_some()).await;
    let ring = bob.state.ringing().expect("ringing").clone();
    assert_eq!(ring.caller.root_id, a_root);
    assert_eq!(ring.name, "alice");
    assert!(!ring.is_group());

    // Bob answers from the dialog: the ringing goes, the area navigates to the call and shows it.
    bob.act(Msg::Answer { video: false }).await;
    assert!(bob.state.ringing().is_none());
    assert!(bob.outs.contains(&Out::Navigate(dm(&a_root))));
    bob.until("bob is in the call with alice", |s| s.state.call().is_some_and(|c| c.participants.iter().any(|p| p.root_id == a_root))).await;
    alice.until("alice sees bob join", |s| s.state.call().is_some_and(|c| c.participants.iter().any(|p| p.root_id == b_root))).await;
    assert_eq!(bob.state.board(&bob.route, false), Some(Board::Call));

    // Alice turns her test-pattern camera on; Bob's stage is laid out and shows it.
    alice.act(Msg::Toggle(Toggle::Camera)).await;
    assert!(alice.state.camera(), "the camera button shows on at once");
    bob.act(Msg::StageSize(Size::new(960.0, 540.0))).await;
    let key = StreamKey::camera(a_root.clone());
    assert_eq!(bob.video.as_ref().expect("hub").shown(), vec![key.clone()], "only the visible tile is decoded");
    bob.until("alice's camera decodes on bob's tile", |s| {
        let v = s.video.as_ref().expect("hub");
        v.stats(&key).is_some_and(|st| st.decoded > 0) && v.tile(&key).is_some()
    })
    .await;
    assert!(bob.state.has_picture(bob.video.as_ref().expect("hub"), &key));

    // Browsing away stops the decoder; coming back starts it again.
    bob.route = Route::Home;
    bob.act(Msg::Navigated).await;
    assert!(bob.video.as_ref().expect("hub").shown().is_empty());
    bob.route = dm(&a_root);
    bob.act(Msg::Navigated).await;
    assert_eq!(bob.video.as_ref().expect("hub").shown(), vec![key.clone()]);

    // Bob leaves: the call goes from his screen at once, its summary takes its place, and every decoder thread ends.
    bob.act(Msg::Leave).await;
    assert!(bob.state.call().is_none());
    assert_eq!(bob.state.board(&bob.route, false), Some(Board::Ended), "the summary shows at once, not after the engine is done");
    let ended = bob.state.ended().expect("a summary").clone();
    assert_eq!((ended.kind, ended.reason, ended.name.as_str()), (CallKind::Direct, EndReason::YouLeft, "alice"));
    assert_eq!(ended.people.iter().map(|(r, _)| r.as_str()).collect::<Vec<_>>(), [a_root.as_str()]);
    bob.until("bob's call is over", |s| s.state.call().is_none() && s.state.connection().is_none()).await;
    let video = bob.video.as_ref().expect("hub");
    assert!(video.shown().is_empty());
    video.join_ended();
    assert_eq!(video.live_workers(), 0, "no decoder runs after the call");

    // Alice is alone now: her call says Bob left and counts down, and the leave sound played.
    alice.until("alice sees bob leave", |s| s.state.call().is_some_and(|c| c.participants.is_empty())).await;
    assert!(alice.state.alone_ms().is_some() && alice.state.had_others());
    assert!(alice.outs.contains(&Out::Sound(RosterSound::Leave)));
    alice.act(Msg::Leave).await;
    alice.until("alice's call is over", |s| s.state.call().is_none()).await;
    assert!(!alice.state.camera());
    assert_eq!(alice.state.ended().map(|e| e.reason), Some(EndReason::TheyLeft), "she hung up after he had");
    // Call back starts a new call to Bob, and the summary goes with it.
    alice.act(Msg::Again).await;
    alice.until("alice calls bob again", |s| s.state.call().is_some()).await;
    assert!(alice.state.ended().is_none());
    alice.act(Msg::Leave).await;
    assert_eq!(alice.state.ended().map(|e| e.reason), Some(EndReason::Cancelled));
    alice.act(Msg::DismissEnded).await;
    assert_eq!(alice.state.board(&alice.route, false), None, "dismissed, the conversation is back as it was");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::"]
async fn a_declined_call_stops_ringing_and_a_quick_reply_reaches_the_caller() {
    let mut alice = Side::new("alice").await;
    let mut bob = Side::new("bob").await;
    contacts(&alice, &bob).await;
    let b_root = bob.root();

    alice.act(Msg::StartCall(Place::Dm { peer: b_root.clone() })).await;
    bob.until("bob's area rings", |s| s.state.ringing().is_some()).await;
    bob.act(Msg::QuickReply("Can't talk now".into())).await;
    assert!(bob.state.ringing().is_none(), "the reply declines the call");
    assert!(bob.state.call().is_none());
    // Declined with nobody else in it, Alice's call ends on its own and says Bob declined, not that it rang out.
    alice.until("alice's call ends unanswered", |s| s.state.call().is_none()).await;
    assert_eq!(alice.state.ended().map(|e| e.reason), Some(EndReason::Declined));
    let end = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let got = alice.engine.conversations().into_iter().any(|c| c.kind == "dm" && c.peer == b_root && c.last_text.contains("Can't talk now"));
        if got {
            break;
        }
        assert!(tokio::time::Instant::now() < end, "the quick reply never reached alice");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    alice.act(Msg::Leave).await;
}
