//! The alerts area: its rules on hand-made messages, the sealed file on a scratch profile, and (ignored, run only
//! through `scripts/fwtest.sh dissent-desktop-iced lib --ignored alerts::`) two loopback engines where a message from
//! one alerts the other.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use dissent_core::{ConversationSummary, Engine, EngineEvent};
use dissent_ui_model::alerts::{AlertKind, AlertMessage, NotifyGate};
use dissent_ui_model::ui_prefs::NotifyContent;
use iced::futures::StreamExt;
use iced::Task;
use iced_runtime::Action;
use tokio::sync::broadcast;

use super::check::{Candidate, ReminderInfo};
use super::prefs_file::PrefsPath;
use super::{route_key, Msg, Out, State};
use crate::areas::Cx;
use crate::store::Route;

const ME: &str = "me";

fn dm(id: &str, from: &str, text: &str) -> Candidate {
    Candidate {
        message: AlertMessage {
            kind: AlertKind::Dm,
            key: "dm:ada".into(),
            id: id.into(),
            from: from.into(),
            sender: "Ada".into(),
            place: String::new(),
            text: text.into(),
            mentions: false,
        },
        listed: true,
        reminder: None,
    }
}

fn background() -> State {
    State { focused: false, ..State::default() }
}

#[test]
fn a_message_in_the_background_sounds_and_notifies_once() {
    let mut s = background();
    let d = s.decide(&dm("1", "ada", "hello"), ME, false, false, None, 10_000);
    assert!(d.sound);
    let t = d.notify.expect("a notification");
    assert_eq!((t.title.as_str(), t.body.as_str(), t.conv.as_deref()), ("Ada", "New message", Some("dm:ada")), "the sender only, by default");
    let again = s.decide(&dm("1", "ada", "hello"), ME, false, false, None, 20_000);
    assert!(!again.sound && again.notify.is_none(), "one message alerts once");
}

#[test]
fn the_window_in_front_gets_a_sound_but_no_notification() {
    let mut s = State::default();
    let d = s.decide(&dm("1", "ada", "hi"), ME, false, false, None, 10_000);
    assert!(d.sound && d.notify.is_none());
    let d = s.decide(&dm("2", "ada", "hi"), ME, false, false, Some("dm:ada"), 30_000);
    assert!(!d.sound && d.notify.is_none(), "a message arriving on screen is silent");
}

#[test]
fn own_ignored_closed_muted_and_dnd_never_alert() {
    let mut s = background();
    assert!(s.decide(&dm("1", ME, "mine"), ME, false, false, None, 1).notify.is_none());
    assert!(s.decide(&dm("2", "ada", "x"), ME, true, false, None, 1).notify.is_none(), "Do Not Disturb");
    let closed = Candidate { listed: false, ..dm("3", "ada", "x") };
    assert!(s.decide(&closed, ME, false, false, None, 1).notify.is_none());
    s.prefs.mutes.mute("dm:ada", None);
    assert!(s.decide(&dm("4", "ada", "x"), ME, false, false, None, 1).notify.is_none());
    let mention = Candidate { message: AlertMessage { mentions: true, ..dm("5", "ada", "@me").message }, ..dm("5", "ada", "") };
    assert!(s.decide(&mention, ME, false, false, None, 1).notify.is_some(), "a mention alerts through a mute");
    assert!(s.decide(&dm("6", "ada", "x"), "", false, false, None, 1).notify.is_none(), "nothing before the identity loads");
}

#[test]
fn notifications_are_gated_per_conversation_and_by_the_tray_mute() {
    let mut s = background();
    assert!(s.decide(&dm("1", "ada", "a"), ME, false, false, None, 10_000).notify.is_some());
    assert!(s.decide(&dm("2", "ada", "b"), ME, false, false, None, 12_000).notify.is_none(), "a burst shows its first");
    assert!(s.decide(&dm("3", "ada", "c"), ME, false, false, None, 10_000 + NotifyGate::GAP_MS).notify.is_some());
    let muted = s.decide(&dm("4", "ada", "d"), ME, false, true, None, 60_000);
    assert!(muted.notify.is_none() && muted.sound, "the tray's mute holds back notifications, not the sound");
}

#[test]
fn the_content_setting_decides_what_shows() {
    let mut s = background();
    s.sounds.content = NotifyContent::Both;
    let t = s.decide(&dm("1", "ada", "**hi** there"), ME, false, false, None, 1).notify.unwrap();
    assert_eq!((t.title.as_str(), t.body.as_str()), ("Ada", "hi there"));
    s.sounds.content = NotifyContent::Nothing;
    let t = s.decide(&dm("2", "bob", "x"), ME, false, false, None, 99_999).notify.unwrap();
    assert_eq!((t.title.as_str(), t.body.as_str()), ("Dissent", "New message"));
    s.sounds.enabled = false;
    assert!(!s.decide(&dm("3", "eve", "x"), ME, false, false, None, 999_999).sound, "sounds off");
}

#[test]
fn a_reminder_notifies_unless_its_conversation_is_muted() {
    let mut s = State::default();
    let r = Candidate { reminder: Some(ReminderInfo { id: "r1".into(), author: "Ada".into(), text: "call mum".into() }), ..dm("m", "", "call mum") };
    let d = s.decide(&r, ME, true, false, None, 1);
    assert_eq!(d.notify.map(|t| t.title), Some("Reminder".into()), "even in front and under Do Not Disturb");
    assert!(s.decide(&r, ME, false, false, None, 2).notify.is_none(), "once");
    let mut muted = State::default();
    muted.prefs.mutes.mute("dm:ada", None);
    assert!(muted.decide(&r, ME, false, false, None, 1).notify.is_none());
}

fn conv(kind: &str, id: &str, unread: u32, mentions: u32) -> ConversationSummary {
    ConversationSummary {
        id: id.into(),
        kind: kind.into(),
        peer: if kind == "dm" { id.into() } else { String::new() },
        members: Vec::new(),
        name: String::new(),
        display_name: id.into(),
        last_text: String::new(),
        last_ms: 0,
        status: None,
        avatar: None,
        decoration: None,
        live_call: None,
        contact_since_ms: None,
        first_seen_ms: None,
        unread,
        mentions,
    }
}

#[test]
fn the_badge_counts_everything_but_the_open_conversation_and_mutes() {
    let mut s = State::default();
    let convs = vec![conv("dm", "ada", 3, 0), conv("group", "g", 2, 1)];
    assert_eq!(s.badge_count(&convs, &[], &Route::Home), Some(5));
    assert_eq!(s.badge_count(&convs, &[], &Route::Dm { peer: "ada".into() }), Some(2), "the open one does not count");
    s.focused = false;
    assert_eq!(s.badge_count(&convs, &[], &Route::Dm { peer: "ada".into() }), Some(5), "unless the window is in the back");
    s.prefs.mutes.mute("group:g", None);
    assert_eq!(s.badge_count(&convs, &[], &Route::Home), Some(4), "a muted one counts its mentions only");
    assert_eq!(s.badge_count(&[], &[], &Route::Home), None);
    // Emitted only on a change.
    assert!(drain(s.badge(&convs, &[], &Route::Home)).iter().any(|m| matches!(m, Msg::Out(Out::Badge(Some(4))))));
    assert!(drain(s.badge(&convs, &[], &Route::Home)).is_empty());
}

#[test]
fn engine_events_queue_one_check_per_conversation() {
    let mut s = State::default();
    let ev = EngineEvent::Dm { peer: "ada".into() };
    assert!(s.on_event(&ev) && s.on_event(&ev));
    assert_eq!(s.pending.len(), 1);
    assert!(!s.on_event(&EngineEvent::CallUpdated));
    for n in 0..super::MAX_PENDING + 5 {
        s.on_event(&EngineEvent::Group { group_id: n.to_string() });
    }
    assert_eq!(s.pending.len(), super::MAX_PENDING, "bounded");
    let on = EngineEvent::InboxHostChanged { root_id: "r".into(), display_name: "Seeder".into(), device_id: "d".into(), on: true };
    assert!(State::toast_for(&on).is_some_and(|t| t.starts_with("Seeder now holds")));
}

#[test]
fn route_keys_match_the_conversation_keys() {
    assert_eq!(route_key(&Route::Server { community: "c".into(), channel: Some("h".into()) }).as_deref(), Some("ch:c:h"));
    assert_eq!(route_key(&Route::Group { id: "g".into() }).as_deref(), Some("group:g"));
    assert_eq!(route_key(&Route::Home), None);
}

/// The outputs of a task that needs no runtime (`Task::done` and batches of them).
fn drain(task: Task<Msg>) -> Vec<Msg> {
    let Some(stream) = iced_runtime::task::into_stream(task) else { return Vec::new() };
    iced::futures::executor::block_on(stream.filter_map(|a| async move { if let Action::Output(m) = a { Some(m) } else { None } }).collect())
}

fn scratch_services() -> (Arc<dissent_app::Services>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join("dissent-iced-tests").join(format!("alerts-{}", rand::random::<u64>()));
    let config = dissent_app::StartupConfig {
        mode: dissent_app::Mode::Custom,
        data_dir: Some(dir.clone()),
        vault: Some(Arc::new(dissent_identity::Vault::ephemeral_for_tests())),
        options: dissent_app::EngineOptions::for_tests(),
    };
    match dissent_app::Services::startup_with(config) {
        dissent_app::Startup::Ready(s) => (s, dir),
        other => panic!("expected a ready profile, got {other:?}"),
    }
}

#[test]
fn the_prefs_file_is_sealed_round_trips_and_a_bad_one_is_set_aside() {
    let (services, dir) = scratch_services();
    let path = PrefsPath::of(&services);
    assert!(path.path.starts_with(dir.join("profiles")), "in the profile folder: {}", path.path.display());
    assert_eq!(path.load(&services), Ok(None), "no file yet");
    let mut prefs = dissent_ui_model::view_prefs::ViewPrefs::default();
    prefs.mutes.mute("dm:secret-peer", None);
    prefs.set_collapsed("c", "cat", true);
    path.save(&services, &prefs.encode()).expect("save");
    let raw = std::fs::read(&path.path).expect("written");
    assert!(raw.starts_with(b"DSF\x01"), "the engine's sealed-file magic");
    assert!(!raw.windows(11).any(|w| w == b"secret-peer"), "no plaintext on disk");
    assert_eq!(path.load(&services), Ok(Some(prefs)));

    std::fs::write(&path.path, b"DSF\x01garbage").expect("damage");
    assert_eq!(path.load(&services), Ok(None));
    assert!(path.path.with_extension("bin.bad").is_file(), "set aside, not overwritten");
    drop(services);
    let _ = std::fs::remove_dir_all(&dir);
}

// Engine-backed: run only through scripts/fwtest.sh.

const HOME: Route = Route::Home;

fn cx(engine: &Engine) -> Cx<'_> {
    Cx { engine, services: None, route: &HOME }
}

/// Runs `task` and what the area does in response; returns the `Out`s it asked for.
async fn settle(state: &mut State, engine: &Engine, task: Task<Msg>) -> Vec<Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([task]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let Action::Output(msg) = action {
                if let Msg::Out(o) = &msg {
                    outs.push(o.clone());
                }
                queue.push_back(state.update(msg, &cx(engine)));
            }
        }
    }
    outs
}

/// Feeds the events so far, as the app's bridge would; returns the `Out`s.
async fn pump(state: &mut State, engine: &Engine, rx: &mut broadcast::Receiver<EngineEvent>) -> Vec<Out> {
    let mut outs = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if state.on_event(&event) {
            let task = state.flush(&cx(engine));
            outs.extend(settle(state, engine, task).await);
        }
    }
    outs
}

async fn notified(state: &mut State, engine: &Engine, rx: &mut broadcast::Receiver<EngineEvent>, within: Duration) -> Vec<crate::os::notify::Toast> {
    let end = tokio::time::Instant::now() + within;
    let mut toasts = Vec::new();
    while tokio::time::Instant::now() < end {
        toasts.extend(pump(state, engine, rx).await.into_iter().filter_map(|o| if let Out::Notify(t) = o { Some(t) } else { None }));
        if !toasts.is_empty() {
            return toasts;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    toasts
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn a_channel_message_notifies_the_other_member_unless_the_channel_is_muted() {
    let (a, mut rx, _da) = crate::testing::engine("alerts-a").await;
    let (b, _rx_b, _db) = crate::testing::engine("alerts-b").await;
    b.set_display_name("Bea".into()).await.ok();
    let summary = a.create_community("Alerts".into()).await.expect("create");
    let id: dissent_core::CommunityId = summary.id.parse().expect("id");
    let channel = a.community_view(id).expect("view").channels.into_iter().find(|c| !c.voice).expect("a text channel");
    a.set_server_prefs(id, dissent_core::ServerPrefs { notify: dissent_core::Notify::All, ..Default::default() }).expect("prefs");
    let invite = a.create_invite(id).await.expect("invite");
    b.join_community(&invite).await.expect("join");

    let mut s = State { focused: false, ..State::default() };
    settle(&mut s, &a, Task::done(Msg::Start)).await;
    b.send_message(id, channel.id.parse().expect("channel id"), "hello from b".into()).await.expect("send");
    let toasts = notified(&mut s, &a, &mut rx, Duration::from_secs(60)).await;
    let t = toasts.first().expect("a notification for the new message");
    assert_eq!(t.conv.as_deref(), Some(format!("ch:{}:{}", summary.id, channel.id).as_str()));
    assert!(t.title.ends_with(&format!("· #{}", channel.name)), "names the channel: {}", t.title);
    assert_eq!(t.body, "New message");

    let key = format!("ch:{}:{}", summary.id, channel.id);
    settle(&mut s, &a, Task::done(Msg::Mute { key, until_ms: None })).await;
    tokio::time::sleep(Duration::from_millis(NotifyGate::GAP_MS + 100)).await;
    b.send_message(id, channel.id.parse().expect("channel id"), "muted one".into()).await.expect("send");
    let none = notified(&mut s, &a, &mut rx, Duration::from_secs(8)).await;
    assert!(none.is_empty(), "a muted channel does not notify: {none:?}");
    a.shutdown().await.expect("shutdown a");
    b.shutdown().await.expect("shutdown b");
}
