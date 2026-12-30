//! People area tests: the Friends page and the quick switcher in the headless simulator, and (ignored, run only
//! through `scripts/fwtest.sh dissent-desktop-iced lib --ignored people::`) two loopback engines that become friends
//! through the Add Friend form and the Pending tab, then (with a third friend) start a group.

use std::collections::VecDeque;
use std::time::Duration;

use dissent_core::{Engine, EngineEvent};
use dissent_ui_model::people::FriendsTab;
use dissent_ui_model::switcher::{FOOTER, NOTHING};
use iced::futures::StreamExt;
use iced::Task;
use iced_runtime::Action;
use iced_test::simulator;
use tokio::sync::broadcast;

use super::group::GroupMsg;
use super::switcher::Switcher;
use super::{view, Act, Dialog, Look, Msg, Out, State};
use crate::areas::Cx;
use crate::store::Route;
use crate::ui::{ImageCache, Kit};

fn look<'a>(kit: &'a Kit, images: &'a ImageCache) -> Look<'a> {
    Look { kit, images, conversations: &[], communities: &[], community: None, me: None }
}

/// The Friends page with its Active Now column, as the shell lays them out.
fn friends_page<'a>(state: &'a State, look: Look<'a>) -> iced::Element<'a, Msg> {
    iced::widget::row![view(state, look).into_element(), super::friends_aside(state, look)].into()
}

#[test]
fn the_friends_page_switches_tabs_and_opens_the_add_form() {
    let (kit, images) = (Kit::default(), ImageCache::new());
    let mut state = State::default();
    let msgs: Vec<Msg> = {
        let mut ui = simulator(friends_page(&state, look(&kit, &images)));
        for label in ["Friends", "Online", "All", "Pending", "Add Friend", "Active Now"] {
            assert!(ui.find(label).is_ok(), "shows {label:?}");
        }
        assert!(ui.find("Blocked").is_err(), "the Blocked tab shows only when someone is blocked");
        ui.click("All").expect("All tab");
        ui.click("Add Friend").expect("Add Friend");
        ui.into_messages().collect()
    };
    assert!(msgs.iter().any(|m| matches!(m, Msg::Tab(FriendsTab::All))), "{msgs:?}");
    assert!(msgs.iter().any(|m| matches!(m, Msg::ToggleAdd(true))), "{msgs:?}");

    state.add_open = true;
    let mut ui = simulator(friends_page(&state, look(&kit, &images)));
    assert!(ui.find("Send Friend Request").is_ok());
    assert!(ui.find("Copy contact link").is_ok());
}

/// "My contact link" draws the link's QR code once the link is read, and reading the same link again (an engine
/// event refetches it) does not encode it again.
#[test]
fn the_contact_dialog_shows_the_link_as_a_qr_code_encoded_once() {
    let (kit, images) = (Kit::default(), ImageCache::new());
    let mut s = State { dialog: Some(Dialog::ContactLink), ..State::default() };
    {
        let mut ui = simulator(layers(&s, look(&kit, &images)));
        assert!(ui.find("My contact link").is_ok());
        assert!(ui.find(iced::widget::Id::new(crate::ui::qr::ID)).is_err(), "no code before the link is read");
    }
    let link = std::sync::Arc::new("dissent://contact/dsu1x".to_string());
    s.link_read(0, link.clone());
    s.link_read(0, link.clone());
    assert_eq!(s.contact_qr.builds(), 1, "the same link is encoded once");
    assert_eq!(s.contact_qr.text(), link.as_str());
    let mut ui = simulator(layers(&s, look(&kit, &images)));
    assert!(ui.find(link.as_str()).is_ok(), "the link to copy");
    assert!(ui.find(iced::widget::Id::new(crate::ui::qr::ID)).is_ok(), "and its QR code");
}

#[test]
fn the_switcher_with_nothing_to_offer_says_so() {
    let (kit, images) = (Kit::default(), ImageCache::new());
    let s = Switcher { query: "zzz".into(), ..Switcher::default() };
    let mut ui = simulator(s.view(look(&kit, &images)));
    assert!(ui.find(NOTHING).is_ok());
    assert!(ui.find(FOOTER).is_ok());
}

// ---------------------------------------------------------------------------------------------------------------
// Engine-backed (ignored).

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
                    continue;
                }
                queue.push_back(state.update(msg, &cx(engine)));
            }
        }
    }
    outs
}

/// Feeds the events so far until `done` holds or `within` passes.
async fn until(state: &mut State, engine: &Engine, rx: &mut broadcast::Receiver<EngineEvent>, within: Duration, done: impl Fn(&State) -> bool) -> bool {
    let end = tokio::time::Instant::now() + within;
    loop {
        while let Ok(event) = rx.try_recv() {
            if state.on_event(&event) {
                let t = state.flush(&cx(engine));
                settle(state, engine, t).await;
            }
        }
        let t = state.flush(&cx(engine));
        settle(state, engine, t).await;
        if done(state) {
            return true;
        }
        if tokio::time::Instant::now() > end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn a_friend_request_is_sent_accepted_and_starts_a_group() {
    let (a, mut a_rx, _da) = crate::testing::engine("people-a").await;
    let (b, mut b_rx, _db) = crate::testing::engine("people-b").await;
    let (a_root, b_root) = (a.me().root_id, b.me().root_id);
    let mut sa = State::default();
    let mut sb = State::default();

    // B pastes A's link in Add Friend.
    let t = Task::batch([Task::done(Msg::ToggleAdd(true)), Task::done(Msg::AddText(a.contact_link())), Task::done(Msg::AddSubmit)]);
    let outs = settle(&mut sb, &b, t).await;
    assert!(outs.iter().any(|o| matches!(o, Out::Toast(t) if t.starts_with("Friend request sent"))), "{outs:?}");

    // A sees it on the Pending tab and accepts.
    let pending = |s: &State| s.contacts.value().is_some_and(|c| c.incoming.iter().any(|p| p.root_id == b_root));
    assert!(until(&mut sa, &a, &mut a_rx, Duration::from_secs(20), pending).await, "the request reached A");
    assert_eq!(super::friends::listed(&sa, FriendsTab::Pending).len(), 1);
    settle(&mut sa, &a, Task::done(Msg::Act(Act::Accept(b_root.clone())))).await;
    let friends = |root: String| move |s: &State| s.contacts.value().is_some_and(|c| c.contacts.iter().any(|p| p.root_id == root));
    assert!(until(&mut sa, &a, &mut a_rx, Duration::from_secs(20), friends(b_root.clone())).await, "A lists B");
    assert!(until(&mut sb, &b, &mut b_rx, Duration::from_secs(20), friends(a_root.clone())).await, "B lists A");

    // A starts a group from B's row: one person is not enough (the web UI asks for 2).
    settle(&mut sa, &a, Task::done(Msg::Act(Act::NewGroupWith(vec![(b_root.clone(), "b".into())])))).await;
    assert!(matches!(&sa.dialog, Some(Dialog::NewGroup(_))), "the new group dialog is open");
    let outs = settle(&mut sa, &a, Task::batch([Task::done(Msg::Group(GroupMsg::Name("Crew".into()))), Task::done(Msg::Group(GroupMsg::Create))])).await;
    assert!(outs.is_empty() && sa.dialog.is_some(), "one person does not make a group: {outs:?}");

    // C befriends A too; A adds C to the pick and creates.
    let (c, _c_rx, _dc) = crate::testing::engine("people-c").await;
    let c_root = c.me().root_id;
    c.add_contact(&a.contact_link()).await.expect("c asks a");
    let pending_c = |s: &State| s.contacts.value().is_some_and(|v| v.incoming.iter().any(|p| p.root_id == c_root));
    assert!(until(&mut sa, &a, &mut a_rx, Duration::from_secs(20), pending_c).await, "the request from C reached A");
    settle(&mut sa, &a, Task::done(Msg::Act(Act::Accept(c_root.clone())))).await;
    assert!(until(&mut sa, &a, &mut a_rx, Duration::from_secs(20), friends(c_root.clone())).await, "A lists C");
    let outs = settle(&mut sa, &a, Task::batch([Task::done(Msg::Group(GroupMsg::Toggle(c_root.clone(), true))), Task::done(Msg::Group(GroupMsg::Create))])).await;
    let opened = outs.iter().find_map(|o| if let Out::Open(Route::Group { id }) = o { Some(id.clone()) } else { None });
    let id = opened.unwrap_or_else(|| panic!("the group opens: {outs:?}"));
    assert!(sa.dialog.is_none(), "the dialog closes");
    let group = a.conversations().into_iter().find(|g| g.id == id).expect("listed");
    assert_eq!(group.name, "Crew");
    for who in [&b_root, &c_root] {
        assert!(group.members.iter().any(|m| m.root_id == *who), "{who} is in the group");
    }

    c.shutdown().await.expect("shutdown c");
    a.shutdown().await.expect("shutdown a");
    b.shutdown().await.expect("shutdown b");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn invite_links_shows_my_contact_link_and_a_nickname_saves_on_this_device() {
    let (a, _rx, _da) = crate::testing::engine("people-nick").await;
    let (b, _rxb, _db) = crate::testing::engine("people-nick-b").await;
    let b_root = b.me().root_id;
    let (kit, images) = (Kit::default(), ImageCache::new());
    let mut s = State::default();

    // Home's "Invite links": the contact link to copy, and the address.
    settle(&mut s, &a, Task::done(Msg::OpenContactLink)).await;
    assert!(matches!(s.dialog, Some(Dialog::ContactLink)));
    let me = a.me().root_id;
    let mut l = look(&kit, &images);
    l.me = Some(&me);
    {
        let mut ui = simulator(layers(&s, l));
        assert!(ui.find("My contact link").is_ok());
        assert!(ui.find("Share this so someone can message you directly, even without a shared server.").is_ok());
        assert!(ui.find(a.contact_link().as_str()).is_ok(), "the link shows once read");
        // The shipped `AddressCard`: the short form of the `dsu1…` address; the tip and Copy carry the full one.
        let short = dissent_ui_model::people::short_address(&me.parse::<dissent_core::RootId>().unwrap().address());
        assert!(ui.find(short.as_str()).is_ok(), "the address shows, shortened");
    }
    settle(&mut s, &a, Task::done(Msg::CloseDialog)).await;

    // "Set nickname": shown in place of their name, on this device only.
    settle(&mut s, &a, Task::done(Msg::OpenNickname { user: b_root.clone(), name: "Bob".into() })).await;
    {
        let mut ui = simulator(layers(&s, look(&kit, &images)));
        assert!(ui.find("Nickname for Bob").is_ok());
        assert!(ui.find("Shown in place of the name, only on this device.").is_ok());
    }
    settle(&mut s, &a, Task::done(Msg::NicknameText("Bobby".into()))).await;
    let outs = settle(&mut s, &a, Task::done(Msg::SaveNickname)).await;
    assert!(s.dialog.is_none(), "Save closes the dialog");
    assert!(outs.iter().any(|o| matches!(o, Out::ConversationsChanged)), "the conversation list is read again: {outs:?}");
    let root: dissent_core::RootId = b_root.parse().unwrap();
    assert_eq!(a.user_profile(root).nickname.as_deref(), Some("Bobby"));
    a.shutdown().await.expect("shutdown");
    b.shutdown().await.expect("shutdown");
}

/// The area's layers over a blank base, for the simulator.
fn layers<'a>(s: &'a State, look: Look<'a>) -> iced::Element<'a, Msg> {
    crate::ui::templates::host(iced::widget::Space::new(), s.layers(look))
}
