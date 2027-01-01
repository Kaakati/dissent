//! Screenshots of the shell and the people screens, for comparing with the shipped design by eye
//! (`target/ui-shots/shell`). Engine-backed, so ignored: `scripts/fwtest.sh dissent-desktop-iced lib --ignored views::shots::`.
//!
//! The conversations and contacts are filled in by hand with the reference mock's people (`ui-next/src/mock/mock.js`),
//! so the Home screens show the same rows as the reference screenshots.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dissent_core::{ContactEntry, ContactsView, ConvMember, ConversationSummary, Presence};
use iced::Task;

use crate::app::{App, Message};
use crate::store::query::Query;
use crate::store::Route;
use crate::testing::{app_on, engine, pump, send, snapshot_png, until};

fn out(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/shell");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.png"))
}

/// Puts `value` in `q` as if a read had returned it.
fn fill<V>(q: &mut Query<V>, value: V) {
    let (task, handle) = Task::<()>::none().abortable();
    drop(task);
    let g = q.begin(handle);
    q.finish(g, value);
}

fn root(n: u64) -> String {
    dissent_core::Identity::create(100 + n).root_id().to_string()
}

fn member(n: u64, name: &str) -> ConvMember {
    ConvMember { root_id: root(n), display_name: name.into(), suffix: String::new(), avatar: None, decoration: None }
}

fn dm(n: u64, name: &str, status: Presence, last: &str) -> ConversationSummary {
    ConversationSummary {
        id: format!("dm{n}"),
        kind: "dm".into(),
        peer: root(n),
        members: vec![member(n, name)],
        name: name.into(),
        display_name: name.into(),
        last_text: last.into(),
        last_ms: 0,
        status: Some(status),
        avatar: None,
        decoration: None,
        live_call: None,
        contact_since_ms: None,
        first_seen_ms: None,
        unread: 0,
        mentions: 0,
    }
}

fn group(id: &str, name: &str, members: Vec<ConvMember>) -> ConversationSummary {
    ConversationSummary { id: id.into(), kind: "group".into(), peer: String::new(), members, name: name.into(), display_name: name.into(), status: None, ..dm(0, "", Presence::Offline, "") }
}

fn contact(n: u64, name: &str, status: Presence) -> ContactEntry {
    ContactEntry {
        root_id: root(n),
        display_name: name.into(),
        suffix: String::new(),
        status,
        online: status != Presence::Offline,
        shared_servers: vec![],
        avatar: None,
        decoration: None,
        contact_since_ms: None,
        first_seen_ms: None,
    }
}

/// The reference mock's Home: its direct and group conversations and its friends.
fn mock_home(app: &mut App) {
    let crew = group("g1", "Saturday workshop crew", vec![member(1, "Maya"), member(2, "Jonas"), member(3, "Omar")]);
    let relay = group("g2", "Relay operators", (0..8).map(|i| member(10 + i, ["Nadia", "Yusuf", "Leila", "Rana", "Maya", "Jonas", "Omar", "Ada"][i as usize])).collect());
    let club = group("g3", "Book club organisers", vec![member(4, "Leila"), member(5, "Rana"), member(6, "Yusuf")]);
    let convs = vec![
        crew,
        dm(2, "Jonas", Presence::Idle, "see you there"),
        relay,
        dm(1, "Maya", Presence::Online, ""),
        club,
        dm(4, "Leila", Presence::Offline, ""),
        dm(3, "Omar", Presence::Dnd, ""),
        dm(5, "Rana", Presence::Online, ""),
        dm(6, "Yusuf", Presence::Online, ""),
        ConversationSummary { unread: 2, ..dm(7, "Nadia", Presence::Online, "Running a seeder for Book club") },
    ];
    fill(&mut app.store.conversations, Arc::new(convs));
    let contacts = ContactsView {
        incoming: vec![contact(8, "Grace", Presence::Online), contact(9, "Linus", Presence::Offline)],
        outgoing: vec![],
        contacts: vec![contact(1, "Maya", Presence::Online), contact(2, "Jonas", Presence::Idle), contact(3, "Omar", Presence::Dnd), contact(4, "Leila", Presence::Offline)],
        blocked: vec![],
    };
    fill(&mut app.people.contacts, Arc::new(contacts));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_home() {
    let (engine, mut rx, _dir) = engine("shot-home").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    for name in ["Book Club", "Kitchen", "Open Source Arabic", "Riverside Makers"] {
        engine.create_community(name.into()).await.expect("community");
    }
    let mut app = app_on(&engine).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.communities.value().is_some_and(|l| l.len() == 4)).await);
    pump(&mut app, &mut rx).await;
    mock_home(&mut app);
    // An update is ready: the rail ends with its tile.
    app.settings.updates.found = Some(dissent_app::updates::UpdateInfo { version: "0.1.50".into(), current_version: "0.1.49".into(), date: None, notes: None, portable: false });
    snapshot_png(&app, 1600.0, 900.0, &out("iced-home"));
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_server() {
    let (engine, mut rx, _dir) = engine("shot-server").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    let s = engine.create_community("Book Club".into()).await.expect("community");
    for name in ["Kitchen", "Open Source Arabic"] {
        engine.create_community(name.into()).await.expect("community");
    }
    let cid = s.id.parse().expect("id");
    engine.create_channel(cid, "photos".into()).await.expect("channel");
    let mut app = app_on(&engine).await;
    let general = engine.community_view(cid).expect("view").channels.into_iter().find(|c| c.name == "general" && !c.voice).map(|c| c.id);
    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: general })).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.community().is_some()).await);
    // The title bar's network line reads the engine's status (loopback here, so the DHT is offline).
    send(&mut app, Message::Titlebar(crate::areas::titlebar::Msg::Refresh)).await;
    pump(&mut app, &mut rx).await;
    mock_home(&mut app);
    snapshot_png(&app, 1600.0, 900.0, &out("iced-server"));
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_popups() {
    use crate::ui::organisms::toast::ToastKind;
    use crate::views::shell::{MenuFor, Msg as ShellMsg};
    let (engine, mut rx, _dir) = engine("shot-popups").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    let s = engine.create_community("Book Club".into()).await.expect("community");
    let mut app = app_on(&engine).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.communities.value().is_some_and(|l| l.len() == 1)).await);
    pump(&mut app, &mut rx).await;
    mock_home(&mut app);
    let _ = app.toasts.push(ToastKind::Info, "Group invite link copied", vec![]);
    let _ = app.toasts.push(ToastKind::Error, "Could not reach the relay", vec![]);
    snapshot_png(&app, 1600.0, 900.0, &out("iced-toast"));
    send(&mut app, Message::Shell(ShellMsg::OpenMenu(MenuFor::Status, iced::Vector::ZERO))).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-me"));
    send(&mut app, Message::Shell(ShellMsg::Menu(crate::ui::MenuMsg::Dismiss))).await;

    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: None })).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.community().is_some()).await);
    let me = engine.me().root_id;
    send(&mut app, Message::People(crate::areas::people::Msg::ShowCard(Some(crate::areas::people::Card::member(me, Some(s.id.clone())))))).await;
    let _ = until(&mut app, &mut rx, Duration::from_secs(2), |_| false).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-member"));
    engine.shutdown().await.expect("shutdown");
}

/// A 16:9 PNG banner: a diagonal two-colour pattern, so the shot shows the picture and not a fill.
fn banner_png() -> Vec<u8> {
    let img = image::RgbImage::from_fn(320, 180, |x, y| if (x / 20 + y / 20) % 2 == 0 { image::Rgb([40, 120, 200]) } else { image::Rgb([230, 180, 40]) });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("png");
    out.into_inner()
}

/// A server's banner at the top of its channel list: open, then half collapsed by scrolling the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_server_banner() {
    use crate::views::shell::Msg as ShellMsg;
    let (engine, mut rx, _dir) = engine("shot-server-banner").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    let s = engine.create_community("Book Club".into()).await.expect("community");
    let cid = s.id.parse().expect("id");
    engine.set_community_banner(cid, banner_png()).await.expect("banner");
    let mut app = app_on(&engine).await;
    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: None })).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.community().is_some_and(|v| v.banner.is_some())).await);
    let path = app.store.community().and_then(|v| v.banner.clone()).expect("banner path");
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.shell.images.get(crate::ui::ImageKind::Picture, std::path::Path::new(&path)).is_some()).await, "the banner picture loads");
    snapshot_png(&app, 1600.0, 900.0, &out("iced-server-banner"));
    send(&mut app, Message::Shell(ShellMsg::SidebarScrolled(s.id.clone(), 80.0))).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-server-banner-scrolled"));
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_themed_profiles() {
    use crate::views::shell::{MenuFor, Msg as ShellMsg};
    let (engine, mut rx, _dir) = engine("shot-themed").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    engine.set_profile_theme([120, 40, 160], [20, 80, 140]).await.expect("theme");
    engine.set_profile_banner_preset(7).await.expect("preset");
    let s = engine.create_community("Book Club".into()).await.expect("community");
    let mut app = app_on(&engine).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.me.value().is_some_and(|m| m.theme.is_some())).await);
    pump(&mut app, &mut rx).await;
    send(&mut app, Message::Shell(ShellMsg::OpenMenu(MenuFor::Status, iced::Vector::ZERO))).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-me-theme"));
    send(&mut app, Message::Shell(ShellMsg::Menu(crate::ui::MenuMsg::Dismiss))).await;

    // A picture banner on the member card.
    engine.set_profile_banner(banner_png()).await.expect("banner");
    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: None })).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.community().is_some()).await);
    let me = engine.me().root_id;
    send(&mut app, Message::People(crate::areas::people::Msg::ShowCard(Some(crate::areas::people::Card::member(me, Some(s.id.clone())))))).await;
    let _ = until(&mut app, &mut rx, Duration::from_secs(2), |_| false).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-member-theme"));

    // The full profile of someone else with the same colours, its note being edited.
    send(&mut app, Message::People(crate::areas::people::Msg::ShowCard(None))).await;
    let mut maya = (*app.people.profile(&engine.me().root_id).expect("my profile read")).clone();
    maya.root_id = root(7);
    maya.display_name = "Maya".into();
    maya.note = Some("Met at the Saturday workshop".into());
    let user = maya.root_id.clone();
    app.people.set_profile(Arc::new(maya));
    app.people.dialog = Some(crate::areas::people::Dialog::Profile { user, community: None, note: "Met at the Saturday workshop".into(), editing_note: true });
    snapshot_png(&app, 1600.0, 900.0, &out("iced-profile-theme"));
    engine.shutdown().await.expect("shutdown");
}

fn audio_devices() -> dissent_app::voice::AudioDevices {
    use dissent_app::voice::DeviceEntry;
    let dev = |name: &str, default: bool, kind: &'static str, sub: Option<&str>| DeviceEntry { name: name.into(), is_default: default, subtitle: sub.map(str::to_string), kind };
    dissent_app::voice::AudioDevices {
        inputs: vec![dev("Microphone (USB Audio)", true, "other", Some("USB")), dev("Headset Microphone (WH-1000XM4)", false, "headset", Some("Bluetooth"))],
        outputs: vec![dev("Speakers (Realtek Audio)", true, "other", None), dev("Headphones (WH-1000XM4)", false, "headset", Some("Bluetooth")), dev("DELL U2720Q", false, "display", Some("HDMI"))],
        default_input: Some("Microphone (USB Audio)".into()),
        default_output: Some("Speakers (Realtek Audio)".into()),
        input: None,
        output: Some("Headphones (WH-1000XM4)".into()),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_device_menus() {
    use crate::ui::MenuMsg;
    use crate::views::shell::Msg as ShellMsg;
    let (engine, mut rx, _dir) = engine("shot-devices").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    let mut app = app_on(&engine).await;
    assert!(!app.shell.audio, "tests never list a device");
    pump(&mut app, &mut rx).await;
    // The listed devices are handed in, as the listing would.
    send(&mut app, Message::Shell(ShellMsg::DeviceMenu(true))).await;
    send(&mut app, Message::Shell(ShellMsg::Devices(Ok(Arc::new(audio_devices()))))).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-mic-menu"));
    send(&mut app, Message::Shell(ShellMsg::Menu(MenuMsg::Hover { level: 0, index: 0 }))).await;
    send(&mut app, Message::Shell(ShellMsg::Menu(MenuMsg::Press { level: 0, index: 0 }))).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-mic-devices"));
    send(&mut app, Message::Shell(ShellMsg::Menu(MenuMsg::Dismiss))).await;
    send(&mut app, Message::Shell(ShellMsg::DeviceMenu(false))).await;
    send(&mut app, Message::Shell(ShellMsg::Devices(Ok(Arc::new(audio_devices()))))).await;
    send(&mut app, Message::Shell(ShellMsg::Menu(MenuMsg::Press { level: 0, index: 0 }))).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-output-devices"));
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn shell_voice_card() {
    use dissent_core::{VoiceChannelView, VoiceParticipantView};
    let (engine, mut rx, _dir) = engine("shot-voice-card").await;
    engine.complete_first_run().expect("first run done");
    engine.set_display_name("Sami".into()).await.expect("name");
    let s = engine.create_community("Book Club".into()).await.expect("community");
    let cid = s.id.parse().expect("id");
    let lounge = engine.create_voice_channel(cid, "Lounge".into()).await.expect("voice channel");
    let mut app = app_on(&engine).await;
    send(&mut app, Message::Navigate(Route::Server { community: s.id.clone(), channel: None })).await;
    assert!(until(&mut app, &mut rx, Duration::from_secs(5), |a| a.store.community().is_some()).await);
    pump(&mut app, &mut rx).await;
    // The call as other devices would report it: me in the lounge.
    let me = engine.me().root_id;
    let mut view = app.store.community().expect("view").clone();
    view.voice_channels = vec![VoiceChannelView {
        id: lounge.id.clone(),
        name: "Lounge".into(),
        participants: vec![VoiceParticipantView { root_id: me.clone(), display_name: "Sami".into(), muted: true, deafened: false, speaking: false }],
    }];
    fill(app.store.community_views.get_mut(&s.id).expect("query"), Arc::new(view));
    send(&mut app, Message::People(crate::areas::people::Msg::ShowCard(Some(crate::areas::people::Card::voice(me, s.id.clone()))))).await;
    let _ = until(&mut app, &mut rx, Duration::from_secs(2), |_| false).await;
    snapshot_png(&app, 1600.0, 900.0, &out("iced-voice-card"));
    engine.shutdown().await.expect("shutdown");
}
