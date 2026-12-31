//! Screenshots of the call screens for comparing with the shipped design by eye (`target/ui-shots/calls/`). They
//! start an engine for the shell around the call, so they are networked: run them with
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::shots::`. The call itself is made up: it is put in
//! the area's state as if the engine had read it, and no camera, microphone or screen is opened.

use std::path::PathBuf;
use std::sync::Arc;

use dissent_core::{
    CallQuality, CallRoute, CallScope, CallView, LiveCallView, LiveMember, LiveParticipant, LiveRoute, ParticipantView, PathView, Topology,
};
use iced::Task;

use super::ringing::{Member, Ringing};
use super::{LiveInfo, Msg, Place, Snapshot};
use dissent_ui_model::call_end::EndReason;
use crate::app::{App, Message};
use crate::store::Route;
use crate::testing::{app_on, assert_header_spans_right_column, engine, send, snapshot_png};

fn out(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/calls");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.png"))
}

const PEOPLE: [(&str, &str); 5] = [("maya0001", "Maya"), ("jonas001", "Jonas"), ("leila001", "Leila"), ("omar0001", "Omar"), ("rana0001", "Rana")];

fn person(root: &str, name: &str) -> ParticipantView {
    ParticipantView {
        root_id: root.into(),
        display_name: name.into(),
        muted: matches!(name, "Leila" | "Omar"),
        deafened: false,
        video: false,
        speaking: name == "Maya",
        forwarder: name == "Jonas",
        path: PathView::Direct,
        video_paused: false,
        screen_paused: false,
        screen: false,
        screen_audio: false,
    }
}

fn call(scope: CallScope, peer: Option<&str>, count: usize) -> CallView {
    CallView {
        id: "call".into(),
        scope,
        peer: peer.map(Into::into),
        peer_name: peer.map(|_| PEOPLE[0].1.into()),
        muted: false,
        deafened: false,
        camera: false,
        started_ms: super::now_ms().saturating_sub(5 * 60_000),
        route: CallRoute { kind: "forwarded".into(), title: "Forwarded".into(), detail: String::new() },
        participants: PEOPLE.iter().take(count).map(|(r, n)| person(r, n)).collect(),
        topology: Topology::P2p,
        quality: CallQuality { rtt_ms: Some(42.0), loss_pct: 0.0, jitter_ms: 3.0, flagged: 0 },
        key_epoch: 1,
        frames_received: 0,
        cannot_decrypt: false,
        forwarded_by: None,
        self_speaking: false,
        channel_name: Some("workshop".into()),
        community_name: Some("Riverside Makers".into()),
    }
}

/// Puts `call` in the area as the engine would, with this device's person called Sami.
fn put_call(app: &mut App, call: Option<CallView>) {
    let me = app.calls.me().map(|(r, _)| r.to_owned()).unwrap_or_else(|| "sami0001".into());
    let (_, handle) = Task::<Msg>::none().abortable();
    let g = app.calls.snapshot.begin(handle);
    app.calls.snapshot.finish(g, Arc::new(Snapshot { call, me_root: me, me_name: "Sami".into() }));
    app.calls.main_visible = true;
}

/// Renders once so the stage's sensors report their sizes, feeds what they sent back, then renders the screenshot.
async fn shoot(app: &mut App, name: &str) {
    for _ in 0..2 {
        let messages: Vec<Message> = {
            let settings = iced_test::core::Settings {
                fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
                default_font: crate::ui::fonts::SANS,
                ..Default::default()
            };
            let mut ui = iced_test::Simulator::with_size(settings, (1600.0, 900.0), app.view(app.main_window));
            let _ = ui.snapshot(&app.theme(app.main_window));
            ui.into_messages().filter(|m| matches!(m, Message::Calls(Msg::StageSize(_) | Msg::SplitSize(_)))).collect()
        };
        for m in messages {
            let _ = app.update(m);
        }
    }
    // `matches_image` keeps an existing `-wgpu` file when it differs, so the old shot goes first.
    let _ = std::fs::remove_file(out(&format!("{name}-wgpu")));
    snapshot_png(app, 1600.0, 900.0, &out(name));
}

/// A group call's lobby as the engine would read it: three of the six members in, for 12 minutes.
fn lobby_info() -> crate::store::query::Query<Arc<LiveInfo>> {
    let (_, handle) = Task::<Msg>::none().abortable();
    let mut q = crate::store::query::Query::default();
    let g = q.begin(handle);
    q.finish(
        g,
        Arc::new(LiveInfo {
            live: Some(LiveCallView {
                started_ms: super::now_ms().saturating_sub(12 * 60_000),
                started_by: "Jonas".into(),
                total: 6,
                route: LiveRoute { kind: "forwarded" },
                participants: PEOPLE.iter().take(3).map(|(r, n)| LiveParticipant { root_id: (*r).into(), display_name: (*n).into(), muted: false, speaking: false }).collect(),
                not_in: PEOPLE.iter().skip(3).map(|(r, n)| LiveMember { root_id: (*r).into(), display_name: (*n).into() }).collect(),
                scope: None,
            }),
            name: "Saturday workshop crew".into(),
            group: true,
            members: 6,
        }),
    );
    q
}

async fn server_with_voice(name: &str) -> (dissent_core::Engine, App, String, String, PathBuf) {
    let (engine, _rx, dir) = engine(name).await;
    engine.complete_first_run().expect("first run done");
    let s = engine.create_community("Riverside Makers".into()).await.expect("community");
    let cid: dissent_core::CommunityId = s.id.parse().expect("id");
    engine.create_channel(cid, "general".into()).await.expect("channel");
    let voice = engine.create_voice_channel(cid, "workshop".into()).await.expect("voice").id;
    let mut app = app_on(&engine).await;
    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: Some(voice.clone()) })).await;
    (engine, app, s.id, voice, dir)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::shots::"]
async fn voice_channel_idle_and_in_a_call() {
    let (engine, mut app, community, voice, _dir) = server_with_voice("shot-voice").await;
    shoot(&mut app, "iced-voice-idle").await;
    put_call(&mut app, Some(call(CallScope::Channel, None, 5)));
    app.calls.connection = Some(Place::Channel { community, channel: voice });
    shoot(&mut app, "iced-voice").await;
    app.calls.ringing = Some(Ringing {
        call_id: "ring".into(),
        group: Some("g".into()),
        name: "Saturday workshop crew".into(),
        caller: Member { root_id: "maya0001".into(), display_name: "Maya".into() },
        verified: false,
        in_call: 3,
        total: 6,
        members_in: PEOPLE.iter().take(3).map(|(r, n)| Member { root_id: (*r).into(), display_name: (*n).into() }).collect(),
    });
    shoot(&mut app, "iced-ringgroup").await;
    app.calls.ringing = Some(Ringing {
        call_id: "ring".into(),
        group: None,
        name: "Maya".into(),
        caller: Member { root_id: "maya0001".into(), display_name: "Maya".into() },
        verified: true,
        in_call: 1,
        total: 2,
        members_in: Vec::new(),
    });
    shoot(&mut app, "iced-ringdm").await;
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::shots::"]
async fn a_direct_call_its_lobby_and_the_split() {
    let (engine, _rx, _dir) = engine("shot-dm").await;
    engine.complete_first_run().expect("first run done");
    let mut app = app_on(&engine).await;
    let peer = "maya0001".to_owned();
    send(&mut app, Message::Navigate(Route::Dm { peer: peer.clone() })).await;
    put_call(&mut app, None);
    app.calls.live = Some((format!("dm:{peer}"), lobby_info()));
    app.calls.devices = Some(Arc::new(dissent_app::voice::AudioDevices {
        inputs: Vec::new(),
        outputs: Vec::new(),
        default_input: None,
        default_output: None,
        input: None,
        output: None,
    }));
    shoot(&mut app, "iced-lobby").await;
    app.calls.live = None;
    put_call(&mut app, Some(call(CallScope::Dm, Some(&peer), 5)));
    shoot(&mut app, "iced-groupcall").await;
    engine.shutdown().await.expect("shutdown");
}

/// Every page with a right column draws its header across the pane and the column, the column starting under it:
/// Friends, a server's text channel, a DM, a call lobby, a direct call's split and a voice channel's call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::shots::"]
async fn every_right_column_starts_under_a_spanning_header() {
    let (engine, mut app, community, voice, _dir) = server_with_voice("layout-panes").await;
    let (w, h) = (1600.0, 900.0);
    let check = |app: &App, what: &str| assert_header_spans_right_column(app, w, h, what);
    send(&mut app, Message::Navigate(Route::Home)).await;
    check(&app, "Friends");
    let general = engine.community_view(community.parse().expect("id")).expect("view").channels.into_iter().find(|c| !c.voice).map(|c| c.id);
    send(&mut app, Message::Navigate(Route::Server { community: community.clone(), channel: general })).await;
    check(&app, "a text channel with its members");
    send(&mut app, Message::Navigate(Route::Server { community: community.clone(), channel: Some(voice.clone()) })).await;
    put_call(&mut app, Some(call(CallScope::Channel, None, 5)));
    app.calls.connection = Some(Place::Channel { community, channel: voice });
    check(&app, "a voice channel's call with its details");
    put_call(&mut app, None);
    app.calls.connection = None;
    let peer = "maya0001".to_owned();
    send(&mut app, Message::Navigate(Route::Dm { peer: peer.clone() })).await;
    check(&app, "a DM with the profile panel");
    app.calls.live = Some((format!("dm:{peer}"), lobby_info()));
    check(&app, "a call lobby with its roster");
    app.calls.live = None;
    put_call(&mut app, Some(call(CallScope::Dm, Some(&peer), 5)));
    check(&app, "a direct call's split with the profile panel");
    engine.shutdown().await.expect("shutdown");
}

/// Lands `call` through the area's own update, as an engine read would, so the end summary and the alone clock are
/// worked out as in the app.
fn land(app: &mut App, call: Option<CallView>) {
    let me = app.calls.me().map(|(r, _)| r.to_owned()).unwrap_or_else(|| "sami0001".into());
    let (_, handle) = Task::<Msg>::none().abortable();
    let g = app.calls.snapshot.begin(handle);
    let _ = app.update(Message::Calls(Msg::Loaded(g, Ok(Arc::new(Snapshot { call, me_root: me, me_name: "Sami".into() })))));
    app.calls.main_visible = true;
}

/// How a call ends: alone in a voice channel (counting down), the channel's summary after the automatic leave, a
/// direct call still ringing, the other side gone, a dropped direct call's strip over the conversation, and a direct
/// call declined or rung out.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh dissent-desktop-iced lib --ignored calls::shots::"]
async fn how_a_call_ends() {
    let (engine, mut app, community, voice, _dir) = server_with_voice("shot-ends").await;
    app.calls.connection = Some(Place::Channel { community: community.clone(), channel: voice.clone() });
    land(&mut app, Some(call(CallScope::Channel, None, 3)));
    land(&mut app, Some(call(CallScope::Channel, None, 0)));
    // Alone for 19 seconds: the strip says 2:41 is left.
    app.calls.seen.alone_since = Some(super::now_ms().saturating_sub(19_000));
    app.calls.now_ms = super::now_ms();
    shoot(&mut app, "iced-call-alone").await;
    // The engine leaves and says why; the summary takes the Join board's place, and the call bar keeps saying so.
    app.calls.seen.left_alone = true;
    land(&mut app, None);
    let e = app.calls.ended().expect("a summary");
    assert_eq!(e.reason, EndReason::Alone);
    assert_eq!(e.people.len(), 3, "everyone who was there, though they had gone");
    shoot(&mut app, "iced-call-ended-channel").await;

    let peer = "maya0001".to_owned();
    send(&mut app, Message::Navigate(Route::Dm { peer: peer.clone() })).await;
    assert!(app.calls.ended().is_none(), "moving on from the summary dismisses it");
    land(&mut app, Some(call(CallScope::Dm, Some(&peer), 0)));
    app.calls.now_ms = super::now_ms();
    shoot(&mut app, "iced-call-calling").await;
    land(&mut app, Some(call(CallScope::Dm, Some(&peer), 1)));
    land(&mut app, Some(call(CallScope::Dm, Some(&peer), 0)));
    app.calls.seen.alone_since = Some(super::now_ms().saturating_sub(64_000));
    app.calls.now_ms = super::now_ms();
    shoot(&mut app, "iced-call-they-left").await;
    land(&mut app, Some(call(CallScope::Dm, Some(&peer), 1)));
    // Gone with Maya still in it and no word from the engine: the connection was lost.
    land(&mut app, None);
    assert_eq!(app.calls.ended().map(|e| e.reason), Some(EndReason::Dropped));
    shoot(&mut app, "iced-call-ended-dm").await;
    // A direct call Maya declines says so; one that rings out says she didn't pick up.
    land(&mut app, Some(call(CallScope::Dm, Some(&peer), 0)));
    app.calls.seen.declined = true;
    land(&mut app, None);
    assert_eq!(app.calls.ended().map(|e| e.reason), Some(EndReason::Declined));
    shoot(&mut app, "iced-call-declined").await;
    land(&mut app, Some(call(CallScope::Dm, Some(&peer), 0)));
    land(&mut app, None);
    assert_eq!(app.calls.ended().map(|e| e.reason), Some(EndReason::NoAnswer));
    shoot(&mut app, "iced-call-no-answer").await;
    engine.shutdown().await.expect("shutdown");
}
