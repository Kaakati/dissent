//! Tests of the server area. The pure parts run always; the engine-backed ones start loopback engines and run only
//! through `scripts/fwtest.sh dissent-desktop-iced lib --ignored server::`.
//!
//! The area is driven on its own, as the app would drive it: engine events go through `on_event` and `flush`, user
//! actions through `update`, and every task's output is fed back until nothing is left. Tasks for the runtime (the
//! clipboard) are dropped, and `Msg::Out` is kept in `State::outs` to look at.

use std::collections::VecDeque;
use std::time::Duration;

use dissent_core::{CommunityId, Engine, EngineEvent};
use dissent_ui_model::channel_layout::Entry;
use dissent_ui_model::moderation::Action as Mod;
use iced::futures::StreamExt;
use iced::Task;
use iced_runtime::Action;
use tokio::sync::broadcast;

use super::{ChannelSection, Dialog, LayoutOp, Msg, Optimistic, Out, Section, State};
use crate::areas::Cx;
use crate::store::Route;
use crate::testing;

const ROUTE: Route = Route::Home;

fn cx(engine: &Engine) -> Cx<'_> {
    Cx { engine, services: None, route: &ROUTE }
}

async fn settle(state: &mut State, engine: &Engine, task: Task<Msg>) {
    let mut queue = VecDeque::from([task]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let Action::Output(msg) = action {
                queue.push_back(state.update(msg, &cx(engine)));
            }
        }
    }
}

async fn act(state: &mut State, engine: &Engine, msg: Msg) {
    let task = state.update(msg, &cx(engine));
    settle(state, engine, task).await;
}

async fn pump(state: &mut State, engine: &Engine, rx: &mut broadcast::Receiver<EngineEvent>) {
    loop {
        match rx.try_recv() {
            Ok(event) => {
                if state.on_event(&event) {
                    let task = state.flush(&cx(engine));
                    settle(state, engine, task).await;
                }
            }
            Err(broadcast::error::TryRecvError::Lagged(_)) => {
                let task = state.resync(&cx(engine));
                settle(state, engine, task).await;
            }
            Err(_) => return,
        }
    }
}

async fn until(state: &mut State, engine: &Engine, rx: &mut broadcast::Receiver<EngineEvent>, what: &str, done: impl Fn(&State) -> bool) {
    let end = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        pump(state, engine, rx).await;
        if done(state) {
            return;
        }
        assert!(tokio::time::Instant::now() < end, "timed out waiting until {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Waits for an engine-side condition.
async fn eventually(what: &str, done: impl Fn() -> bool) {
    let end = tokio::time::Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(tokio::time::Instant::now() < end, "timed out waiting until {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Presses the confirm button of the open confirm dialog.
async fn confirm(state: &mut State, engine: &Engine) {
    let ask = state.confirm().expect("a confirm is open").action.clone();
    act(state, engine, Msg::Confirmed(ask)).await;
}

fn opened(state: &State) -> Option<String> {
    state.outs.iter().rev().find_map(|o| match o {
        Out::OpenServer(id) => Some(id.clone()),
        _ => None,
    })
}

#[test]
fn optimistic_changes_show_until_a_read_after_success_and_go_on_failure() {
    let mut o = Optimistic::default();
    o.push("a");
    o.push("b");
    o.push("a");
    assert_eq!(o.len(), 2, "the same change is held once");
    o.drop_item(&"b");
    assert_eq!(o.iter().copied().collect::<Vec<_>>(), ["a"]);
    o.landed();
    assert_eq!(o.len(), 1, "an unsettled change outlives a read that may predate it");
    o.settle(&"a");
    o.landed();
    assert!(o.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn server_create_profile_channels_categories_and_layout() {
    let (a, mut rx, _d) = testing::engine("server-a").await;
    let mut s = State::default();

    // Create a server from the Servers dialog: the name defaults from the display name, and the new server opens.
    act(&mut s, &a, Msg::CreateServer).await;
    assert!(matches!(s.dialogs(), [Dialog::Servers(_)]));
    act(&mut s, &a, Msg::ServerName("Test Club".into())).await;
    act(&mut s, &a, Msg::DoCreateServer).await;
    let id = opened(&s).expect("the new server opens");
    assert!(s.dialogs().is_empty(), "the dialog closes");
    let cid: CommunityId = id.parse().unwrap();
    assert_eq!(a.community_view(cid).unwrap().name, "Test Club");

    // Server Profile: rename and describe; Save publishes, and the form follows the saved values.
    act(&mut s, &a, Msg::OpenSettings(id.clone())).await;
    assert!(s.server_page().and_then(|p| p.profile.as_ref()).is_some(), "the profile form loads");
    act(&mut s, &a, Msg::Name("Renamed Club".into())).await;
    act(&mut s, &a, Msg::TraitEmoji(0, "🪵".into())).await;
    act(&mut s, &a, Msg::Save).await;
    assert!(s.outs.iter().any(|o| matches!(o, Out::Toast(_, t) if t.contains("label"))), "an emoji without a label is refused");
    act(&mut s, &a, Msg::TraitLabel(0, "Woodwork".into())).await;
    act(&mut s, &a, Msg::Preset(3)).await;
    act(&mut s, &a, Msg::Save).await;
    let v = a.community_view(cid).unwrap();
    assert_eq!((v.name.as_str(), v.banner_preset, v.traits.len()), ("Renamed Club", Some(3), 1));
    until(&mut s, &a, &mut rx, "the form has nothing left to save", |s| s.server_page().is_some_and(|p| !p.dirty())).await;

    // Escape with unsaved changes shakes instead of closing.
    act(&mut s, &a, Msg::Name("Unsaved".into())).await;
    act(&mut s, &a, Msg::Close).await;
    assert!(s.server_page().is_some_and(|p| p.shake == 1));
    act(&mut s, &a, Msg::Reset).await;
    act(&mut s, &a, Msg::Close).await;
    assert!(!s.page_open());

    // Create a text channel: the name is cleaned, and the channel opens.
    act(&mut s, &a, Msg::CreateChannel { community: id.clone(), voice: false, category: None }).await;
    act(&mut s, &a, Msg::NewChName("Hello World".into())).await;
    act(&mut s, &a, Msg::DoCreateChannel).await;
    let channel = s
        .outs
        .iter()
        .find_map(|o| match o {
            Out::OpenChannel { channel, .. } => Some(channel.clone()),
            _ => None,
        })
        .expect("the new channel opens");
    assert!(a.community_view(cid).unwrap().channels.iter().any(|c| c.id == channel && c.name == "hello-world"));

    // A voice channel keeps its spaces and does not open.
    act(&mut s, &a, Msg::CreateChannel { community: id.clone(), voice: true, category: None }).await;
    act(&mut s, &a, Msg::NewChName("Lounge Room".into())).await;
    act(&mut s, &a, Msg::DoCreateChannel).await;
    assert!(a.community_view(cid).unwrap().channels.iter().any(|c| c.voice && c.name == "Lounge Room"));

    // Channel Settings: rename and slowmode.
    act(&mut s, &a, Msg::EditChannel { community: id.clone(), channel: channel.clone() }).await;
    act(&mut s, &a, Msg::ChName("Renamed Channel".into())).await;
    act(&mut s, &a, Msg::Slowmode(60)).await;
    act(&mut s, &a, Msg::ChSave).await;
    let c = a.community_view(cid).unwrap().channels.into_iter().find(|c| c.id == channel).unwrap();
    assert_eq!((c.name.as_str(), c.slowmode_s), ("renamed-channel", 60));
    until(&mut s, &a, &mut rx, "the channel form follows", |s| s.channel_page().and_then(|p| p.form.as_ref()).is_some_and(|f| !f.dirty())).await;

    // Make it private for moderators.
    act(&mut s, &a, Msg::ChannelSection(ChannelSection::Permissions)).await;
    assert!(s.channel_page().and_then(|p| p.access.as_ref()).is_some(), "access loads");
    act(&mut s, &a, Msg::AccessPrivate(true)).await;
    act(&mut s, &a, Msg::AccessRole("moderator".into())).await;
    act(&mut s, &a, Msg::AccessSave).await;
    let access = a.channel_access(cid, channel.parse().unwrap()).unwrap();
    assert!(access.private && access.roles.contains(&"moderator"));
    act(&mut s, &a, Msg::Close).await;

    // Categories: create one, move the channel into it, rename it.
    act(&mut s, &a, Msg::OpenSettingsAt(id.clone(), Section::Channels)).await;
    act(&mut s, &a, Msg::CreateCategory(id.clone())).await;
    act(&mut s, &a, Msg::CategoryName("Stuff".into())).await;
    act(&mut s, &a, Msg::DoCategory).await;
    until(&mut s, &a, &mut rx, "the category is saved", |s| s.view_data().is_some_and(|v| v.layout.is_some()) && s.pending_len() == 0).await;
    let cat = s
        .layout()
        .iter()
        .find_map(|e| match e {
            Entry::Category(k) if k.name == "Stuff" => Some(k.id.clone()),
            _ => None,
        })
        .expect("the category shows");
    act(&mut s, &a, Msg::Layout(id.clone(), LayoutOp::MoveTo { channel: channel.clone(), category: Some(cat.clone()) })).await;
    let in_cat = |s: &State| s.layout().iter().any(|e| matches!(e, Entry::Category(k) if k.id == cat && k.channels.contains(&channel)));
    assert!(in_cat(&s), "the move shows at once");
    until(&mut s, &a, &mut rx, "the move is saved", |s| s.pending_len() == 0 && in_cat(s)).await;
    act(&mut s, &a, Msg::RenameCategory { community: id.clone(), category: cat.clone(), name: "Stuff".into() }).await;
    act(&mut s, &a, Msg::CategoryName("Things".into())).await;
    act(&mut s, &a, Msg::DoCategory).await;
    until(&mut s, &a, &mut rx, "the rename is saved", |s| {
        s.pending_len() == 0 && s.layout().iter().any(|e| matches!(e, Entry::Category(k) if k.name == "Things"))
    })
    .await;

    // Delete the category after the confirm: its channel stays.
    act(&mut s, &a, Msg::DeleteCategory { community: id.clone(), category: cat.clone(), name: "Things".into() }).await;
    confirm(&mut s, &a).await;
    until(&mut s, &a, &mut rx, "the category goes", |s| {
        s.pending_len() == 0 && !s.layout().iter().any(|e| matches!(e, Entry::Category(k) if k.id == cat))
    })
    .await;
    assert!(a.community_view(cid).unwrap().channels.iter().any(|c| c.id == channel));

    // Delete the channel after the confirm.
    act(&mut s, &a, Msg::EditChannel { community: id.clone(), channel: channel.clone() }).await;
    act(&mut s, &a, Msg::AskDeleteChannel).await;
    confirm(&mut s, &a).await;
    assert!(!s.page_open(), "Channel Settings closes");
    assert!(!a.community_view(cid).unwrap().channels.iter().any(|c| c.id == channel));
    a.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn server_join_by_invite_roles_moderation_and_invites_between_two_engines() {
    let (a, mut a_rx, _da) = testing::engine("server-ra").await;
    let (b, mut b_rx, _db) = testing::engine("server-rb").await;
    let summary = a.create_community("Roles test".into()).await.unwrap();
    let id = summary.id.clone();
    let cid: CommunityId = id.parse().unwrap();
    let (mut sa, mut sb) = (State::default(), State::default());

    // a's Invite dialog makes a link; b joins it through the deep-link confirm.
    act(&mut sa, &a, Msg::Invite(id.clone())).await;
    let link = match sa.dialogs() {
        [Dialog::Invite { link: Some(Ok(l)), .. }] => l.clone(),
        _ => panic!("the invite dialog shows a link"),
    };
    act(&mut sa, &a, Msg::DismissDialog).await;
    act(&mut sb, &b, Msg::JoinServer(Some(link))).await;
    match sb.dialogs() {
        [Dialog::Join { preview: Some(Ok(p)), .. }] => assert_eq!(p.name, "Roles test"),
        _ => panic!("the join confirm previews the server"),
    }
    act(&mut sb, &b, Msg::DoJoin).await;
    assert_eq!(opened(&sb).as_deref(), Some(id.as_str()), "the joined server opens");
    let b_root = b.me().root_id;
    eventually("a lists b", || a.community_view(cid).is_ok_and(|v| v.members.iter().any(|m| m.root_id == b_root))).await;

    // A custom role with Manage Channels, given to b. Until roles grant permissions, b cannot make channels.
    act(&mut sa, &a, Msg::OpenSettingsAt(id.clone(), Section::Roles)).await;
    assert!(sa.roles_data().is_some(), "roles load");
    act(&mut sa, &a, Msg::SelectRole(None)).await;
    act(&mut sa, &a, Msg::RoleName("Builders".into())).await;
    act(&mut sa, &a, Msg::RoleColor("#3498db".into())).await;
    act(&mut sa, &a, Msg::RolePerm("manage_channels".into())).await;
    act(&mut sa, &a, Msg::SaveRole).await;
    let role = sa.server_page().and_then(|p| p.role.as_ref()).and_then(|f| f.id.clone()).expect("the role is saved");
    until(&mut sa, &a, &mut a_rx, "the role lists", |s| s.roles_shown().iter().any(|r| r.id == role)).await;
    act(&mut sa, &a, Msg::AssignRole { user: b_root.clone(), on: true }).await;
    let holds = |s: &State| s.roles_shown().iter().find(|r| r.id == role).is_some_and(|r| s.holds(r, &b_root));
    assert!(holds(&sa), "the assignment shows at once");
    until(&mut sa, &a, &mut a_rx, "the assignment is saved", |s| s.pending_len() == 0 && holds(s)).await;

    act(&mut sa, &a, Msg::RolesHonored(true)).await;
    if sa.confirm().is_some() {
        confirm(&mut sa, &a).await;
    }
    until(&mut sa, &a, &mut a_rx, "roles grant permissions", |s| s.roles_data().is_some_and(|r| r.honored)).await;
    eventually("b may manage channels", || b.community_view(cid).is_ok_and(|v| v.can_manage_channels)).await;
    let made = b.create_channel(cid, "by-b".into()).await.expect("b makes a channel through the role");
    eventually("a sees b's channel", || a.community_view(cid).is_ok_and(|v| v.channels.iter().any(|c| c.id == made.id))).await;

    // Moderation: make b a moderator, then ban and unban, each showing at once.
    act(&mut sa, &a, Msg::Section(Section::Members)).await;
    act(&mut sa, &a, Msg::Moderate { community: id.clone(), user: b_root.clone(), action: Mod::GrantModerator }).await;
    if sa.confirm().is_some() {
        confirm(&mut sa, &a).await;
    }
    let b_state = |s: &State| s.view_data().and_then(|v| v.members.iter().find(|m| m.root_id == b_root)).map(|m| s.member_state(m));
    until(&mut sa, &a, &mut a_rx, "b is a moderator", |s| s.pending_len() == 0 && b_state(s).is_some_and(|(r, _)| r == "moderator")).await;
    act(&mut sa, &a, Msg::Moderate { community: id.clone(), user: b_root.clone(), action: Mod::Ban }).await;
    confirm(&mut sa, &a).await;
    assert!(b_state(&sa).is_some_and(|(_, banned)| banned), "the ban shows at once");
    until(&mut sa, &a, &mut a_rx, "the ban is saved", |s| s.pending_len() == 0 && b_state(s).is_some_and(|(_, banned)| banned)).await;
    act(&mut sa, &a, Msg::Section(Section::Bans)).await;
    act(&mut sa, &a, Msg::Moderate { community: id.clone(), user: b_root.clone(), action: Mod::Unban }).await;
    if sa.confirm().is_some() {
        confirm(&mut sa, &a).await;
    }
    until(&mut sa, &a, &mut a_rx, "the unban is saved", |s| s.pending_len() == 0 && b_state(s).is_some_and(|(_, banned)| !banned)).await;

    // Invites: make one with an expiry, list it, revoke it.
    act(&mut sa, &a, Msg::Section(Section::Invites)).await;
    act(&mut sa, &a, Msg::InviteExpiry(1)).await;
    act(&mut sa, &a, Msg::NewInvite { full: false }).await;
    until(&mut sa, &a, &mut a_rx, "the invites list", |s| s.invites_data().is_some_and(|i| i.iter().any(|i| i.expires_ms.is_some()))).await;
    let inv = sa.invites_data().unwrap().iter().find(|i| i.expires_ms.is_some()).unwrap().clone();
    act(&mut sa, &a, Msg::Revoke(inv.id.clone())).await;
    until(&mut sa, &a, &mut a_rx, "the revoke is saved", |s| s.pending_len() == 0 && s.invites_data().is_some_and(|l| l.iter().any(|i| i.id == inv.id && i.revoked))).await;

    // Delete the role after the confirm.
    act(&mut sa, &a, Msg::Section(Section::Roles)).await;
    act(&mut sa, &a, Msg::SelectRole(Some(role.clone()))).await;
    act(&mut sa, &a, Msg::DeleteRole).await;
    confirm(&mut sa, &a).await;
    assert!(!sa.roles_shown().iter().any(|r| r.id == role), "the delete shows at once");
    until(&mut sa, &a, &mut a_rx, "the delete is saved", |s| s.pending_len() == 0 && s.roles_data().is_some_and(|r| !r.roles.iter().any(|r| r.id == role))).await;

    // b leaves after the confirm.
    act(&mut sb, &b, Msg::LeaveServer { community: id.clone(), name: "Roles test".into() }).await;
    confirm(&mut sb, &b).await;
    assert!(sb.outs.contains(&Out::Left(id.clone())));
    pump(&mut sb, &b, &mut b_rx).await;
    assert!(b.community_view(cid).is_err(), "b no longer has the server");
    a.shutdown().await.expect("shutdown");
    b.shutdown().await.expect("shutdown");
}
