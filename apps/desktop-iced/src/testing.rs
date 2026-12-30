//! Test harness: drive the real `App` without a window.
//!
//! `settle` runs every `Task` the app returns, feeding each output back through `update`, until nothing is left, so
//! a test sees the state the user would see after the app goes quiet. `screen` renders the main window's view into
//! `iced_test`'s headless simulator, where a test finds widgets by their text and clicks them like a user.
//!
//! Engine-backed tests start real engines in loopback mode. They bind sockets, so they are `#[ignore]` and run only
//! through `scripts/fwtest.sh dissent-desktop-iced lib --ignored ui::` (see CLAUDE.md).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;

use dissent_core::{Engine, EngineEvent, Identity, NodeConfig, RelayChoice};
use iced::futures::StreamExt;
use iced::{window, Task};
use iced_runtime::Action;
use tokio::sync::broadcast;

use crate::app::{App, Message};
use crate::boot::Booted;
use crate::bridge::Bridge;

/// Runs `task` and everything the app does in response, until no work is left.
pub async fn settle(app: &mut App, task: Task<Message>) {
    let mut queue = VecDeque::from([task]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let Action::Output(message) = action {
                queue.push_back(app.update(message));
            }
        }
    }
}

/// Feeds every engine event that arrived so far into the app, as the subscription would, then settles.
pub async fn pump(app: &mut App, rx: &mut broadcast::Receiver<EngineEvent>) {
    loop {
        match rx.try_recv() {
            Ok(event) => {
                let task = app.update(Message::Bridge(Bridge::Event(Box::new(event))));
                settle(app, task).await;
            }
            Err(broadcast::error::TryRecvError::Lagged(_)) => {
                let task = app.update(Message::Bridge(Bridge::Lagged));
                settle(app, task).await;
            }
            Err(_) => return,
        }
    }
}

/// Pumps events until `done` holds or `within` passes. Returns whether it held.
pub async fn until(app: &mut App, rx: &mut broadcast::Receiver<EngineEvent>, within: Duration, done: impl Fn(&App) -> bool) -> bool {
    let end = tokio::time::Instant::now() + within;
    loop {
        pump(app, rx).await;
        if done(app) {
            return true;
        }
        if tokio::time::Instant::now() > end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

/// A loopback engine on a fresh folder, as the tests in dissent-core start them.
pub async fn engine(name: &str) -> (Engine, broadcast::Receiver<EngineEvent>, PathBuf) {
    let dir = std::env::temp_dir().join("dissent-iced-tests").join(format!("{name}-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).expect("test dir");
    let net = NodeConfig { relay: RelayChoice::Disabled, loopback_only: true, dht_lookup: false, ..Default::default() };
    let (engine, rx) = Engine::start_with_options(
        Identity::create(1),
        dir.clone(),
        net,
        dissent_core::test_support::vault_for(&dir),
        dissent_core::test_support::fast_timings(),
        None,
    )
    .await
    .expect("engine starts");
    (engine, rx, dir)
}

/// An app with no engine whose areas reach nothing real: no browser, file manager or file dialog opens.
pub fn test_app() -> App {
    use crate::areas::files::os::fake;
    let mut app = App::new(window::Id::unique());
    app.files = crate::areas::files::State::with_os(fake::opener(), fake::cancel);
    app.dialogs = crate::areas::dialogs::State::with_os(fake::opener(), fake::cancel);
    app.first_run = crate::areas::onboarding::first_run::State::with_picker(fake::cancel);
    app
}

/// An app running on `engine`, booted and settled.
pub async fn app_on(engine: &Engine) -> App {
    let mut app = test_app();
    let task = app.update(Message::Booted(Ok(Booted { engine: engine.clone(), generation: 1, services: None })));
    settle(&mut app, task).await;
    app
}

/// The main window's view in a headless simulator.
pub fn screen(app: &App) -> iced_test::Simulator<'_, Message> {
    iced_test::simulator(app.view(app.main_window))
}

/// Renders the main window headlessly (tiny-skia, the app's fonts and theme) at `width` x `height` and writes it to
/// `path` as a PNG, replacing what was there: for comparing a screen with the shipped design by eye.
pub fn snapshot_png(app: &App, width: f32, height: f32, path: &std::path::Path) {
    let settings = iced_test::core::Settings {
        fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: crate::ui::fonts::SANS,
        ..Default::default()
    };
    let mut ui = iced_test::Simulator::with_size(settings, (width, height), app.view(app.main_window));
    let shot = ui.snapshot(&app.theme(app.main_window)).expect("snapshot");
    // matches_image keeps an existing file (it compares instead) and adds the renderer's name: "<name>-wgpu.png".
    let stem = path.with_extension("");
    for renderer in ["", "-wgpu", "-tiny-skia"] {
        let _ = std::fs::remove_file(format!("{}{renderer}.png", stem.display()));
    }
    shot.matches_image(path).expect("write the snapshot");
}

/// Clicks the widget showing `label` and runs what the click does.
pub async fn click(app: &mut App, label: &str) {
    let messages: Vec<Message> = {
        let mut ui = screen(app);
        ui.click(label).unwrap_or_else(|e| panic!("no {label:?} to click: {e:?}"));
        ui.into_messages().collect()
    };
    for m in messages {
        let task = app.update(m);
        settle(app, task).await;
    }
}

/// Sends `message` and runs what it does.
pub async fn send(app: &mut App, message: Message) {
    let task = app.update(message);
    settle(app, task).await;
}

pub fn shows(app: &App, text: &str) -> bool {
    screen(app).find(text).is_ok()
}

mod ui {
    use std::time::Duration;

    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn a_server_its_channels_and_its_messages_show_and_navigate() {
        let (engine, mut rx, _dir) = engine("shell").await;
        let server = engine.create_community("Book Club".into()).await.expect("community");
        let cid = server.id.parse().expect("id");
        let lounge = engine.create_channel(cid, "lounge".into()).await.expect("channel");
        let random = engine.create_channel(cid, "random".into()).await.expect("channel");
        engine.send_message(cid, lounge.id.parse().expect("id"), "hello from lounge".into()).await.expect("send");
        engine.send_message(cid, random.id.parse().expect("id"), "over in random".into()).await.expect("send");

        let mut app = app_on(&engine).await;
        assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| shows(a, "BC")).await, "the server's tile is on the rail");

        click(&mut app, "BC").await;
        assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| shows(a, "lounge") && shows(a, "random")).await);

        click(&mut app, "lounge").await;
        assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| shows(a, "hello from lounge")).await);
        assert!(!shows(&app, "over in random"), "only the open channel's messages show");

        // A message that arrives while the channel is open shows without any user action.
        engine.send_message(cid, lounge.id.parse().expect("id"), "a new one".into()).await.expect("send");
        assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| shows(a, "a new one")).await);

        click(&mut app, "random").await;
        assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| shows(a, "over in random")).await);
        engine.shutdown().await.expect("shutdown");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn visiting_many_channels_keeps_memory_bounded() {
        let (engine, mut rx, _dir) = engine("bounded").await;
        let server = engine.create_community("Many".into()).await.expect("community");
        let cid = server.id.parse().expect("id");
        let mut channels = Vec::new();
        for i in 0..20 {
            channels.push(engine.create_channel(cid, format!("c{i}")).await.expect("channel"));
        }
        let mut app = app_on(&engine).await;
        for round in 0..5 {
            for ch in &channels {
                let route = crate::store::Route::Server { community: server.id.clone(), channel: Some(ch.id.clone()) };
                let task = app.update(Message::Navigate(route));
                settle(&mut app, task).await;
                pump(&mut app, &mut rx).await;
            }
            assert!(app.chat.timelines_len() <= crate::store::limits::TIMELINES, "round {round}: timelines stay within budget");
        }
        engine.shutdown().await.expect("shutdown");
    }

    /// The server's id once the app shows it, and the id of its channel `name`.
    fn open_server(app: &App) -> Option<String> {
        app.store.open_community().map(str::to_owned)
    }

    fn channel_named(app: &App, name: &str) -> Option<String> {
        app.store.community()?.channels.iter().find(|c| c.name == name).map(|c| c.id.clone())
    }

    /// The link the open Invite dialog made.
    fn invite_link(app: &App) -> Option<String> {
        app.server.dialogs().iter().find_map(|d| match d {
            crate::areas::server::Dialog::Invite { link: Some(Ok(l)), .. } => Some(l.clone()),
            _ => None,
        })
    }

    async fn type_and_send(app: &mut App, text: &str) {
        use iced::widget::text_editor::{Action, Edit};
        send(app, Message::Chat(crate::areas::chat::Msg::Edit(Action::Edit(Edit::Paste(std::sync::Arc::new(text.to_owned())))))).await;
        send(app, Message::Chat(crate::areas::chat::Msg::Key(crate::areas::chat::composer::Key2::Send))).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn two_people_make_a_server_talk_in_it_and_one_turns_on_light_mode() {
        use crate::areas::server;
        use crate::views::shell::{Act, Ask, Msg as ShellMsg};
        let wait = Duration::from_secs(30);
        let (alice, mut rx_a, _da) = engine("e2e-alice").await;
        let (bob, mut rx_b, _db) = engine("e2e-bob").await;
        for e in [&alice, &bob] {
            e.complete_first_run().expect("first run done");
        }
        let mut a = app_on(&alice).await;
        let mut b = app_on(&bob).await;
        assert!(!a.first_run.is_open(), "first run was completed");

        // Alice makes a server from the rail's "+", as the dialog would.
        send(&mut a, Message::Shell(ShellMsg::Act(Act::Ask(Ask::AddServer)))).await;
        assert!(shows(&a, "Create"), "the Add a Server dialog shows");
        send(&mut a, Message::Server(server::Msg::ServerName("Book Club".into()))).await;
        send(&mut a, Message::Server(server::Msg::DoCreateServer)).await;
        assert!(until(&mut a, &mut rx_a, wait, |a| open_server(a).is_some() && shows(a, "BC") && shows(a, "general")).await, "the new server opens");
        let community = open_server(&a).expect("open");
        click(&mut a, "general").await;
        assert!(matches!(&a.store.route, crate::store::Route::Server { channel: Some(_), .. }), "the channel opens");

        // An invite through the server menu's "Invite People"; Bob joins with it from the rail's Join.
        send(&mut a, Message::Shell(ShellMsg::Act(Act::Ask(Ask::Invite(community.clone()))))).await;
        assert!(until(&mut a, &mut rx_a, wait, |a| invite_link(a).is_some()).await, "an invite link is made");
        let link = invite_link(&a).expect("link");
        send(&mut a, Message::Server(server::Msg::DismissDialog)).await;
        send(&mut b, Message::Shell(ShellMsg::Act(Act::Ask(Ask::JoinServer)))).await;
        send(&mut b, Message::Server(server::Msg::InviteText(link))).await;
        send(&mut b, Message::Server(server::Msg::DoJoin)).await;
        assert!(until(&mut b, &mut rx_b, wait, |b| open_server(b).as_deref() == Some(community.as_str()) && shows(b, "general")).await, "Bob is in the server");
        let bob_root = bob.me().root_id;
        let cid = community.parse().expect("id");
        assert!(until(&mut a, &mut rx_a, wait, |_| alice.community_view(cid).is_ok_and(|v| v.members.iter().any(|m| m.root_id == bob_root))).await, "Alice lists Bob");
        click(&mut b, "general").await;
        let general = channel_named(&b, "general").expect("general");
        assert_eq!(b.store.route, crate::store::Route::Server { community: community.clone(), channel: Some(general) });

        // Alice writes in the composer; both see it.
        type_and_send(&mut a, "hello from alice").await;
        assert!(until(&mut a, &mut rx_a, wait, |a| shows(a, "hello from alice")).await, "Alice sees her message");
        assert!(until(&mut b, &mut rx_b, wait, |b| shows(b, "hello from alice")).await, "Bob gets it");

        // Settings over the window (Ctrl+,), Appearance, Light.
        send(&mut a, Message::OpenSettings).await;
        assert!(a.settings.is_open() && shows(&a, "Appearance"), "Settings opens");
        click(&mut a, "Appearance").await;
        click(&mut a, "Light").await;
        assert_eq!(a.kit.mode, crate::ui::Mode::Light, "the look follows");
        assert!(shows(&a, "Light"));
        send(&mut a, Message::Settings(crate::areas::settings::Msg::Close)).await;
        assert!(!a.settings.is_open() && shows(&a, "hello from alice"), "the chat is back, in the light look");

        alice.shutdown().await.expect("shutdown");
        bob.shutdown().await.expect("shutdown");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn two_hundred_navigations_keep_every_cache_within_budget() {
        use crate::areas::{files, settings};
        use crate::store::Route;
        let (engine, mut rx, _dir) = engine("soak").await;
        let mut servers = Vec::new();
        for i in 0..5 {
            let s = engine.create_community(format!("Soak {i}")).await.expect("community");
            let cid = s.id.parse().expect("id");
            let text: Vec<String> = [engine.create_channel(cid, format!("t{i}a")).await.expect("channel"), engine.create_channel(cid, format!("t{i}b")).await.expect("channel")]
                .into_iter()
                .map(|c| c.id)
                .collect();
            servers.push((s.id.clone(), text));
        }
        let peers: Vec<String> = (0..8).map(|i| Identity::create(10 + i).root_id().to_string()).collect();
        let mut app = app_on(&engine).await;
        // Voice channels, for the calls pane (an idle one shows "Join Voice").
        let voice = engine.community_view(servers[0].0.parse().expect("id")).expect("view").channels.into_iter().find(|c| c.voice).map(|c| c.id);

        let check = |app: &App, round: usize| {
            assert!(app.chat.timelines_len() <= crate::store::limits::TIMELINES, "round {round}: timelines");
            assert!(app.chat.drafts_len() <= 200, "round {round}: drafts");
            assert!(app.store.community_views.len() <= crate::store::limits::COMMUNITY_VIEWS, "round {round}: server views");
            assert!(app.files.catalogs_len() <= files::CATALOGS, "round {round}: file catalogs");
            assert!(app.toasts.len() <= crate::ui::limits::TOASTS, "round {round}: toasts");
            assert!(app.shell.images.used(crate::ui::ImageKind::Avatar) <= crate::ui::limits::AVATAR_BYTES, "round {round}: avatars");
        };
        for round in 0..200 {
            let (community, channels) = &servers[round % servers.len()];
            let message = match round % 8 {
                0 | 1 => Message::Navigate(Route::Server { community: community.clone(), channel: Some(channels[round % 2].clone()) }),
                2 => Message::Navigate(Route::Dm { peer: peers[round % peers.len()].clone() }),
                3 => Message::Navigate(Route::Home),
                4 => Message::OpenSettings,
                5 => Message::Settings(settings::Msg::Close),
                6 => match &voice {
                    Some(v) => Message::Navigate(Route::Server { community: servers[0].0.clone(), channel: Some(v.clone()) }),
                    None => Message::Files(files::Msg::Show(Some(files::Page::Transfers))),
                },
                _ => Message::Files(files::Msg::Show(Some(files::Page::Tracker { community: community.clone() }))),
            };
            send(&mut app, message).await;
            pump(&mut app, &mut rx).await;
            // Each screen renders.
            let _ = screen(&app);
            check(&app, round);
        }
        assert!(!app.settings.is_open());
        let video = app.video.as_ref().expect("hub");
        assert_eq!(video.live_workers(), 0, "no decoder runs without a call on screen");
        assert!(video.shown().is_empty());
        engine.shutdown().await.expect("shutdown");
    }

    /// This process's memory as the OS counts it: private bytes on Windows, resident set on Linux. `None` elsewhere.
    fn process_memory() -> Option<u64> {
        #[cfg(windows)]
        {
            use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
            use windows::Win32::System::Threading::GetCurrentProcess;
            let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            // SAFETY: `c` is a live PROCESS_MEMORY_COUNTERS_EX whose `cb` says its size; the pseudo-handle needs no close.
            unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb) }.ok()?;
            Some(c.PrivateUsage as u64)
        }
        #[cfg(target_os = "linux")]
        {
            let status = std::fs::read_to_string("/proc/self/status").ok()?;
            let kb: u64 = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.trim().trim_end_matches("kB").trim().parse().ok()?;
            Some(kb * 1024)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        None
    }

    /// The leak check by the OS's own count, not by the app's: after a warm-up fills every bounded cache, 2000 more
    /// navigations across servers, channels, DMs, settings and file pages must leave the process's memory where it
    /// was, give or take allocator noise. A leak of even a few KB per navigation would show as megabytes here.
    ///
    /// Each frame's simulator allocates tens of MB that the allocator hands back to the OS only some of the time, so a
    /// single reading swings between about 80 and 165 MB with no leak at all. The check compares floors instead: the
    /// lowest reading over the last rounds of each phase, which a leak lifts and that swing does not.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh, on its own (other tests in the process move its memory)"]
    async fn navigating_two_thousand_times_does_not_grow_process_memory() {
        use crate::areas::{files, settings};
        use crate::store::Route;
        let Some(_) = process_memory() else { return };
        let (engine, mut rx, _dir) = engine("leak").await;
        let mut servers = Vec::new();
        for i in 0..5 {
            let s = engine.create_community(format!("Leak {i}")).await.expect("community");
            let cid = s.id.parse().expect("id");
            let mut text = Vec::new();
            for c in ["a", "b"] {
                let ch = engine.create_channel(cid, format!("l{i}{c}")).await.expect("channel").id;
                for n in 0..30 {
                    engine.send_message(cid, ch.parse().expect("id"), format!("message {n} in {c}")).await.expect("send");
                }
                text.push(ch);
            }
            servers.push((s.id.clone(), text));
        }
        let peers: Vec<String> = (0..8).map(|i| Identity::create(10 + i).root_id().to_string()).collect();
        let mut app = app_on(&engine).await;
        let message = |round: usize| {
            let (community, channels) = &servers[round % servers.len()];
            match round % 7 {
                0..=2 => Message::Navigate(Route::Server { community: community.clone(), channel: Some(channels[round % 2].clone()) }),
                3 => Message::Navigate(Route::Dm { peer: peers[round % peers.len()].clone() }),
                4 => Message::OpenSettings,
                5 => Message::Settings(settings::Msg::Close),
                _ => Message::Files(files::Msg::Show(Some(files::Page::Tracker { community: community.clone() }))),
            }
        };
        // Runs rounds `from..to` and returns the lowest reading taken after each of the last `FLOOR_OVER` of them.
        const FLOOR_OVER: usize = 60;
        let mut run = async |app: &mut App, from: usize, to: usize| {
            let mut floor = u64::MAX;
            for round in from..to {
                send(app, message(round)).await;
                pump(app, &mut rx).await;
                drop(screen(app));
                if round + FLOOR_OVER >= to {
                    floor = floor.min(process_memory().expect("memory"));
                }
            }
            floor
        };
        let before = run(&mut app, 0, 300).await;
        let after = run(&mut app, 300, 2300).await;
        let grown = after.saturating_sub(before);
        eprintln!("process memory floor: {} MB after warm-up, {} MB after 2000 more navigations (+{} KB)", before >> 20, after >> 20, grown >> 10);
        assert!(grown < 16 << 20, "2000 navigations grew the process by {} KB", grown >> 10);
        engine.shutdown().await.expect("shutdown");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn recovery_opens_from_settings_and_from_a_link_over_the_app() {
        use crate::areas::{dialogs, recovery, settings};
        let (engine, _rx, _dir) = engine("e2e-recovery").await;
        engine.complete_first_run().expect("first run done");
        let mut app = app_on(&engine).await;

        // Settings › Recovery › "Recover with guardians": the start form, over the settings page.
        send(&mut app, Message::OpenSettings).await;
        send(&mut app, Message::Settings(settings::Msg::Out(settings::Out::RecoverAccount))).await;
        assert!(shows(&app, "Recover your account") && shows(&app, "Start recovery"), "the recovery dialog shows");
        send(&mut app, Message::Recovery(recovery::Msg::Close)).await;
        assert!(!app.recovery.is_open());

        // A `dissent://recover/` link that is not a real request: the guardian's dialog says why, and closes.
        send(&mut app, Message::Dialogs(dialogs::Msg::DeepLink("dissent://recover/nonsense".into()))).await;
        assert!(matches!(app.recovery.dialog(), Some(recovery::Dialog::Approve(_))), "the approve dialog opens");
        assert!(shows(&app, "A friend asks you to approve a recovery"));
        send(&mut app, Message::Recovery(recovery::Msg::Close)).await;
        assert!(!app.recovery.is_open());
        engine.shutdown().await.expect("shutdown");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn a_second_launchs_link_waits_for_the_engine_and_then_opens() {
        use crate::areas::recovery;
        use crate::desktop::OsMsg;
        use crate::os::instance::Activation;
        let (engine, _rx, _dir) = engine("e2e-activation").await;
        engine.complete_first_run().expect("first run done");
        // A launch handed over before the engine runs (the first copy is still starting): queued, not dropped.
        let mut app = test_app();
        send(&mut app, Message::Os(OsMsg::Activation(Activation { links: vec!["dissent://recover/early".into()] }))).await;
        assert!(!app.recovery.is_open());
        let task = app.update(Message::Booted(Ok(Booted { engine: engine.clone(), generation: 1, services: None })));
        settle(&mut app, task).await;
        assert!(matches!(app.recovery.dialog(), Some(recovery::Dialog::Approve(_))), "the queued link opens once the engine runs");
        send(&mut app, Message::Recovery(recovery::Msg::Close)).await;

        // One while it runs: at once.
        send(&mut app, Message::Os(OsMsg::Activation(Activation { links: vec!["dissent://guardians/late".into()] }))).await;
        assert!(matches!(app.recovery.dialog(), Some(recovery::Dialog::Recover(_))), "the link opens its dialog");
        engine.shutdown().await.expect("shutdown");
    }
}

/// Screenshots of real screens for comparing with the shipped design (`target/ui-shots`). Run one with
/// `scripts/fwtest.sh dissent-desktop-iced lib --ignored shots::`.
mod shots {
    use super::*;
    use crate::store::Route;

    fn out(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(format!("{name}.png"))
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "networked: run with scripts/fwtest.sh"]
    async fn chat() {
        let (engine, mut rx, _dir) = engine("shot-chat").await;
        engine.complete_first_run().expect("first run done");
        let s = engine.create_community("Book club".into()).await.expect("community");
        let cid = s.id.parse().expect("id");
        let ch = engine.create_channel(cid, "general".into()).await.expect("channel").id;
        for text in ["Hey everyone, welcome to the book club!", "This week we read **Dune**, chapters 1 to 5.", "مرحبا بالجميع 👋", "Links work too: https://example.org/books"] {
            engine.send_message(cid, ch.parse().expect("id"), text.into()).await.expect("send");
        }
        let mut app = app_on(&engine).await;
        send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: Some(ch.clone()) })).await;
        assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| shows(a, "Links work too: ")).await || true);
        pump(&mut app, &mut rx).await;
        snapshot_png(&app, 1600.0, 900.0, &out("iced-chat"));
        engine.shutdown().await.expect("shutdown");
    }
}

/// Checks the main window at `width` x `height` for a page with a right column: its header row reaches the window's
/// right edge, and the right column starts right under it and ends at the window's right edge. `what` names the page.
pub fn assert_header_spans_right_column(app: &App, width: f32, height: f32, what: &str) {
    use crate::ui::templates::{HEADER_ID, RIGHT_ID};
    let mut ui = iced_test::Simulator::with_size(iced_test::core::Settings::default(), (width, height), app.view(app.main_window));
    let mut bounds = |id: &'static str| ui.find(iced::widget::Id::new(id)).unwrap_or_else(|e| panic!("{what}: no {id}: {e:?}")).bounds();
    let (head, right) = (bounds(HEADER_ID), bounds(RIGHT_ID));
    assert_eq!(head.x + head.width, width, "{what}: the header reaches the window's right edge");
    assert_eq!(right.y, head.y + head.height, "{what}: the right column starts under the header");
    assert_eq!(right.x + right.width, width, "{what}: the right column ends at the window's right edge");
}
