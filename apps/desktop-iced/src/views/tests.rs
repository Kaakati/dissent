//! Shell tests: the rail order and unread rules, the menus as the web UI builds them, the shell rendered in the
//! headless simulator, and (ignored, run only through `scripts/fwtest.sh dissent-desktop-iced lib --ignored views::`)
//! a loopback engine whose server settings, read state and rail order the shell's menus change.

use std::collections::VecDeque;

use dissent_core::{CommunityId, Engine, Notify};
use dissent_ui_model::people::StatusChoice;
use iced::futures::StreamExt;
use iced::{Element, Task};
use iced_runtime::Action;
use iced_test::simulator;

use super::menus;
use super::shell::{reorder, Act, Around, MenuFor, Msg, Out, State};
use super::snapshot::Snapshot;
use crate::areas::{alerts, people, Cx};
use crate::store::{Route, Store, StoreMsg};
use crate::ui::{Entry, Kit, Menu, MenuMsg, Outcome};

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn reorder_moves_one_server_and_ignores_no_ops() {
    let rail = ids(&["a", "b", "c", "d"]);
    assert_eq!(reorder(&rail, "a", Some(2)), Some(ids(&["b", "c", "a", "d"])));
    assert_eq!(reorder(&rail, "d", Some(0)), Some(ids(&["d", "a", "b", "c"])));
    assert_eq!(reorder(&rail, "b", Some(9)), Some(ids(&["a", "c", "d", "b"])), "past the end is the end");
    assert_eq!(reorder(&rail, "b", Some(1)), None, "same place");
    assert_eq!(reorder(&rail, "x", Some(1)), None, "unknown id");
    assert_eq!(reorder(&rail, "a", None), None);
}

#[test]
fn a_server_is_unread_only_through_its_own_channels() {
    let mut s = Snapshot::default();
    s.unread.insert("ch:abc:1".into());
    assert!(s.server_unread("abc"));
    assert!(!s.server_unread("ab"), "a prefix of another server's id is not that server");
    assert!(!s.server_unread("abd"));
    let prefs = dissent_core::ServerPrefs { muted_until: Some(100), ..Default::default() };
    s.prefs.insert("abc".into(), prefs);
    assert!(s.server_muted("abc", 50));
    assert!(!s.server_muted("abc", 150), "the mute ran out");
}

fn labels(entries: &[Entry<Act>]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::Item(i) => Some(i.label.clone()),
            _ => None,
        })
        .collect()
}

struct Parts {
    store: Store,
    alerts: alerts::State,
    people: people::State,
}

impl Parts {
    fn new() -> Self {
        Self { store: Store::default(), alerts: alerts::State::default(), people: people::State::default() }
    }

    fn around(&self) -> Around<'_> {
        Around { store: &self.store, alerts: &self.alerts, people: &self.people, transfers: 0, update: None }
    }
}

#[test]
fn the_status_and_new_conversation_menus_match_the_web_ui() {
    let p = Parts::new();
    let status = menus::entries(&MenuFor::Status, p.around(), None, 0);
    assert_eq!(labels(&status), ["Edit Profile", "Online"], "the card's rows: Edit Profile and the current status");
    assert_eq!(labels(&idle_first(&p)), ["Online", "Idle", "Do Not Disturb", "Invisible"], "the status opens the choices");
    let new = menus::entries(&MenuFor::NewConversation, p.around(), None, 0);
    assert_eq!(labels(&new), ["Add contact", "Create a group"]);
}

const SIZE: iced::Size = iced::Size::new(1200.0, 800.0);

fn frame<'a>(state: &'a State, p: &'a Parts, kit: &'a Kit) -> Element<'a, Msg> {
    let pane: Element<'a, Msg> = iced::widget::text("pane").into();
    state.view(p.around(), kit, crate::ui::templates::Pane::whole(pane), None, |m| m)
}

#[test]
fn home_shows_its_links_and_the_user_panel() {
    let p = Parts::new();
    let kit = Kit::default();
    let state = State::default();
    let mut ui = simulator(frame(&state, &p, &kit));
    // The panel cuts a long name with "…", as the web UI's `truncate` does.
    let unnamed = super::parts::ellipsize("Set a display name", 16.0, super::parts::PANEL_NAME_W);
    for label in ["Find or start a conversation", "Friends", "Invite links", "Transfers", "Saved Messages", "Direct Messages", unnamed.as_str(), "Online"] {
        assert!(ui.find(label).is_ok(), "shows {label:?}");
    }
    ui.click("Friends").expect("Friends row");
    let msgs: Vec<Msg> = ui.into_messages().collect();
    assert!(msgs.iter().any(|m| matches!(m, Msg::Navigate(Route::Home))), "{msgs:?}");
}

#[test]
fn the_transfers_row_counts_the_active_ones_and_invite_links_asks_for_the_contact_link() {
    let p = Parts::new();
    let kit = Kit::default();
    let state = State::default();
    let idle = simulator(frame(&state, &p, &kit)).find("0 active").is_err();
    assert!(idle, "no badge while nothing runs");
    let busy = Around { transfers: 3, ..p.around() };
    let pane: Element<'_, Msg> = iced::widget::text("pane").into();
    let mut ui = simulator(state.view(busy, &kit, crate::ui::templates::Pane::whole(pane), None, |m| m));
    assert!(ui.find("3 active").is_ok(), "the badge counts running, paused and waiting transfers");
    ui.click("Invite links").expect("Invite links row");
    let msgs: Vec<Msg> = ui.into_messages().collect();
    assert!(msgs.iter().any(|m| matches!(m, Msg::Act(Act::Ask(super::shell::Ask::InviteLinks)))), "{msgs:?}");
}

#[test]
fn the_rail_ends_with_the_update_tile_only_while_an_update_is_ready() {
    let p = Parts::new();
    let kit = Kit::default();
    let state = State::default();
    let tile = super::parts::update_tile_id;
    assert!(simulator(frame(&state, &p, &kit)).find(tile()).is_err(), "no update, no tile");
    let ready = Around { update: Some("0.1.50"), ..p.around() };
    let pane: Element<'_, Msg> = iced::widget::text("pane").into();
    let mut ui = simulator(state.view(ready, &kit, crate::ui::templates::Pane::whole(pane), None, |m| m));
    ui.click(tile()).expect("the rail offers the update");
    let msgs: Vec<Msg> = ui.into_messages().collect();
    assert!(msgs.iter().any(|m| matches!(m, Msg::Act(Act::Ask(super::shell::Ask::ViewUpdate)))), "{msgs:?}");
}

#[test]
fn the_status_menu_picks_a_row_and_offers_durations_for_idle() {
    let p = Parts::new();
    let kit = Kit::default();
    let mut state = State::default();
    state.menu = Some((MenuFor::Status, Menu::new(menus::entries(&MenuFor::Status, p.around(), None, 0))));
    let menu_msgs: Vec<MenuMsg> = {
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), SIZE, frame(&state, &p, &kit));
        // "Online" is also the panel's status line; a row only the menu shows.
        ui.click("Edit Profile").expect("Edit Profile row");
        ui.into_messages().filter_map(|m| if let Msg::Menu(m) = m { Some(m) } else { None }).collect()
    };
    let (_, menu) = state.menu.as_mut().expect("open");
    let picked = menu_msgs.into_iter().find_map(|m| match menu.update(m) {
        Outcome::Pick(a) => Some(a),
        _ => None,
    });
    assert_eq!(picked, Some(Act::Ask(super::shell::Ask::EditProfile)));
    assert!(matches!(&idle_first(&p)[..], [Entry::Item(i), ..] if i.action == Some(Act::Status(StatusChoice::Online, None))), "Online is picked at once");

    let idle = idle_first(&p);
    let Some(Entry::Item(i)) = idle.iter().find(|e| matches!(e, Entry::Item(i) if i.label == "Idle")) else { panic!("Idle") };
    let durations: Vec<String> = i.submenu.iter().filter_map(|e| if let Entry::Item(c) = e { Some(c.label.clone()) } else { None }).collect();
    assert_eq!(durations, ["For 15 minutes", "For 1 hour", "For 8 hours", "For 24 hours", "For 3 days", "Forever"]);
}

/// The status choices: the submenu of the card's status row.
fn idle_first(p: &Parts) -> Vec<Entry<Act>> {
    menus::entries(&MenuFor::Status, p.around(), None, 0)
        .into_iter()
        .find_map(|e| match e {
            Entry::Item(i) if !i.submenu.is_empty() => Some(i.submenu),
            _ => None,
        })
        .expect("the status row")
}

// ---------------------------------------------------------------------------------------------------------------
// Engine-backed (ignored).

async fn fill(store: &mut Store, engine: &Engine) {
    let mut queue = VecDeque::from([store.invalidate_all()]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let Action::Output(m) = action {
                let m: StoreMsg = m;
                queue.push_back(store.update(m, Some(engine)));
            }
        }
    }
}

async fn settle(state: &mut State, p: &Parts, engine: &Engine, task: Task<Msg>) -> Vec<Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([task]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let Action::Output(msg) = action {
                if let Msg::Out(o) = &msg {
                    outs.push(o.clone());
                    continue;
                }
                let cx = Cx { engine, services: None, route: &p.store.route };
                queue.push_back(state.update(msg, &cx, p.around()));
            }
        }
    }
    outs
}

#[tokio::test]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn the_server_menu_mutes_sets_notifications_and_the_rail_reorders() {
    let (engine, _rx, _dir) = crate::testing::engine("shell").await;
    let first = engine.create_community("First".into()).await.expect("create");
    let second = engine.create_community("Second".into()).await.expect("create");
    let mut p = Parts::new();
    fill(&mut p.store, &engine).await;
    let mut state = State::default();
    let cx = Cx { engine: &engine, services: None, route: &p.store.route };
    let t = state.flush(&cx, &p.store, &[], &[]);
    settle(&mut state, &p, &engine, t).await;
    assert!(state.snapshot().is_some(), "the snapshot landed");

    let entries = menus::entries(&MenuFor::Server(first.id.clone()), p.around(), state.snapshot(), super::shell::now_ms());
    let names = labels(&entries);
    for l in ["Mark As Read", "Invite to Server", "Mute Server", "Notification Settings", "Hide Muted Channels", "Server Settings", "Copy Server Address"] {
        assert!(names.iter().any(|n| n == l), "server menu has {l:?}: {names:?}");
    }
    assert!(!names.iter().any(|n| n == "Leave Server"), "the owner cannot leave");

    let cid: CommunityId = first.id.parse().expect("id");
    let t = Task::done(Msg::Act(Act::MuteServer(first.id.clone(), Some(60_000))));
    let outs = settle(&mut state, &p, &engine, t).await;
    assert!(engine.server_prefs(cid).is_muted(super::shell::now_ms()), "muted for a minute");
    assert!(outs.iter().any(|o| matches!(o, Out::CountsChanged)));
    let t = Task::done(Msg::Act(Act::Notify(first.id.clone(), Notify::All)));
    settle(&mut state, &p, &engine, t).await;
    assert_eq!(engine.server_prefs(cid).notify, Notify::All);
    assert!(engine.server_prefs(cid).is_muted(super::shell::now_ms()), "changing the level keeps the mute");
    let t = Task::done(Msg::Act(Act::UnmuteServer(first.id.clone())));
    settle(&mut state, &p, &engine, t).await;
    assert!(!engine.server_prefs(cid).is_muted(super::shell::now_ms()));

    // Drag First onto Second.
    let order_before: Vec<String> = engine.communities().into_iter().map(|c| c.id).collect();
    let (from, to) = (order_before[0].clone(), order_before[1].clone());
    let t = Task::batch([Task::done(Msg::Press(from.clone())), Task::done(Msg::Enter(to.clone())), Task::done(Msg::Release)]);
    let outs = settle(&mut state, &p, &engine, t).await;
    assert!(outs.iter().any(|o| matches!(o, Out::CommunitiesChanged)), "{outs:?}");
    let order: Vec<String> = engine.communities().into_iter().map(|c| c.id).collect();
    assert_eq!(order, vec![to, from], "the dragged server moved");
    assert_ne!(first.id, second.id);
    engine.shutdown().await.expect("shutdown");
}

#[test]
fn the_device_menus_list_the_default_then_each_device_and_keep_the_other_side() {
    use dissent_app::voice::{AudioDevices, DeviceEntry};
    let dev = |name: &str, default: bool| DeviceEntry { name: name.into(), is_default: default, subtitle: None, kind: "other" };
    let d = AudioDevices {
        inputs: vec![dev("Mic A", true), dev("Mic B", false)],
        outputs: vec![dev("Out A", true)],
        default_input: Some("Mic A".into()),
        default_output: Some("Out A".into()),
        input: Some("Mic B".into()),
        output: None,
    };
    let settings = dissent_app::voice_settings::VoiceSettings::default();
    let mic = menus::devices(true, Some(&d), &settings);
    assert_eq!(labels(&mic), ["Input Device", "Input Profile", "Voice Settings"]);
    let Entry::Item(picker) = &mic[0] else { panic!("the device row") };
    assert_eq!(picker.sub.as_deref(), Some("Mic B"), "the chosen device shows under the row");
    let picks: Vec<_> = picker.submenu.iter().filter_map(|e| if let Entry::Item(i) = e { Some((i.label.clone(), i.mark, i.action.clone())) } else { None }).collect();
    assert_eq!(picks.len(), 3, "the system default, then each device");
    assert_eq!(picks[2], ("Mic B".into(), crate::ui::organisms::menu::Mark::Radio(true), Some(Act::Device { input: true, name: Some("Mic B".into()) })));
    assert_eq!(picks[0].2, Some(Act::Device { input: true, name: None }));
    let output = menus::devices(false, None, &settings);
    assert_eq!(labels(&output), ["Output Device", "Voice Settings"], "no input profile on the output menu, and no list before one is read");
}
