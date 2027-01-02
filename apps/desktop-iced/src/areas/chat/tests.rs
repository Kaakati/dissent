//! Engine-backed tests of the messaging area: two loopback engines, run only through
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored chat::`.
//!
//! The area is driven on its own, as the app would drive it: engine events go through `on_event` and `flush`, user
//! actions through `update`, and every task's output is fed back until nothing is left. Tasks the area hands to the
//! runtime (scrolling, focus, the clipboard) are dropped here, and `Msg::Out` is the app's to handle.

use std::collections::VecDeque;
use std::time::Duration;

use dissent_core::{CommunityId, Engine, EngineEvent, Mentions};
use dissent_ui_model::history::{HISTORY_CAP, MSG_LIMIT};
use iced::futures::StreamExt;
use iced::Task;
use iced_runtime::Action;
use tokio::sync::broadcast;

use super::composer::{self, Key2};
use super::target::Target;
use super::{Dialog, Msg, State};
use crate::areas::Cx;
use crate::store::{limits, Route};
use crate::testing;

const ROUTE: Route = Route::Home;

fn cx(engine: &Engine) -> Cx<'_> {
    Cx { engine, services: None, route: &ROUTE }
}

/// Runs `task` and everything the area does in response, until no work is left.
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

/// Feeds the engine events that arrived so far, as the app's bridge would, then settles.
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
                let task = state.reread(&cx(engine));
                settle(state, engine, task).await;
            }
            Err(_) => return,
        }
    }
}

async fn until(
    state: &mut State,
    engine: &Engine,
    rx: &mut broadcast::Receiver<EngineEvent>,
    what: &str,
    done: impl Fn(&State) -> bool,
) {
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

/// Types `text` into the composer and presses Enter.
async fn send(state: &mut State, engine: &Engine, text: &str) {
    composer::set_text(&mut state.composer.content, text, text.len(), None);
    act(state, engine, Msg::Key(Key2::Send)).await;
}

fn shown<'a>(state: &'a State, text: &str) -> Option<&'a super::item::Item> {
    state.timeline()?.items.iter().find(|m| m.text == text)
}

/// A server on `a` that `b` joined, and its first channel, open in both areas.
async fn server(a: &Engine, b: &Engine) -> (Target, CommunityId) {
    let summary = a.create_community("Chat test".into()).await.expect("create");
    let id: CommunityId = summary.id.parse().expect("id");
    let channel = match a.community_view(id).expect("view").channels.into_iter().find(|c| !c.voice) {
        Some(c) => c.id,
        None => a.create_channel(id, "general".into()).await.expect("channel").id,
    };
    let invite = a.create_invite(id).await.expect("invite");
    b.join_community(&invite).await.expect("join");
    let b_root = b.me().root_id;
    let end = tokio::time::Instant::now() + Duration::from_secs(60);
    while !a.community_view(id).is_ok_and(|v| v.members.iter().any(|m| m.root_id == b_root)) {
        assert!(tokio::time::Instant::now() < end, "the host lists the joiner");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    (Target::Channel { community: summary.id, channel }, id)
}

async fn open(state: &mut State, engine: &Engine, target: &Target) {
    act(state, engine, Msg::Open(Some(target.clone()))).await;
    assert!(state.timeline().is_some_and(|t| t.loaded()), "the timeline loads on open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn chat_send_receive_edit_react_reply_and_delete_between_two_engines() {
    let (a, mut a_rx, _da) = testing::engine("chat-a").await;
    let (b, mut b_rx, _db) = testing::engine("chat-b").await;
    let (target, _) = server(&a, &b).await;
    let (mut sa, mut sb) = (State::default(), State::default());
    open(&mut sa, &a, &target).await;
    open(&mut sb, &b, &target).await;

    // Send: optimistic row first, then the listed message; the other side receives it.
    send(&mut sa, &a, "hello from a :)").await;
    assert_eq!(sa.composer_text(), "", "the composer clears on send");
    until(&mut sa, &a, &mut a_rx, "a lists its own message", |s| shown(s, "hello from a 🙂").is_some() && s.timeline().is_some_and(|t| t.sending.is_empty())).await;
    until(&mut sb, &b, &mut b_rx, "b receives the message", |s| shown(s, "hello from a 🙂").is_some()).await;
    let id = shown(&sb, "hello from a 🙂").expect("shown").id.clone();

    // React: b's reaction shows at once and reaches a.
    act(&mut sb, &b, Msg::React(id.clone(), "👍".into())).await;
    assert!(shown(&sb, "hello from a 🙂").is_some_and(|m| m.reactions.iter().any(|r| r.emoji == "👍" && r.me)), "optimistic reaction");
    until(&mut sa, &a, &mut a_rx, "a sees b's reaction", |s| {
        shown(s, "hello from a 🙂").is_some_and(|m| m.reactions.iter().any(|r| r.emoji == "👍" && r.count == 1 && !r.me))
    })
    .await;
    // And takes it back.
    act(&mut sb, &b, Msg::React(id.clone(), "👍".into())).await;
    until(&mut sa, &a, &mut a_rx, "a sees the reaction go", |s| shown(s, "hello from a 🙂").is_some_and(|m| m.reactions.is_empty())).await;

    // Edit in place.
    act(&mut sa, &a, Msg::StartEdit(id.clone())).await;
    let (_, editor) = sa.editing.as_mut().expect("editing");
    composer::set_text(&mut editor.content, "hello, edited", 13, None);
    act(&mut sa, &a, Msg::EditKey(Key2::Send)).await;
    until(&mut sb, &b, &mut b_rx, "b sees the edit", |s| shown(s, "hello, edited").is_some_and(|m| m.edited)).await;

    // Up in the empty composer edits the last message there; Enter saves it, and the composer is empty again.
    act(&mut sa, &a, Msg::Key(Key2::EditLast)).await;
    assert_eq!(sa.composer.editing.as_deref(), Some(id.as_str()));
    assert_eq!(sa.composer.text(), "hello, edited");
    composer::set_text(&mut sa.composer.content, "hello, edited again", 19, None);
    act(&mut sa, &a, Msg::Key(Key2::Enter)).await;
    assert!(sa.composer.editing.is_none() && sa.composer.text().is_empty());
    until(&mut sb, &b, &mut b_rx, "b sees the second edit", |s| shown(s, "hello, edited again").is_some()).await;
    // Esc leaves an edit without saving it.
    act(&mut sa, &a, Msg::Key(Key2::EditLast)).await;
    act(&mut sa, &a, Msg::Key(Key2::Escape)).await;
    assert!(sa.composer.editing.is_none() && sa.composer.text().is_empty());

    // Reply: the reply carries a preview of the original.
    act(&mut sb, &b, Msg::Reply(id.clone())).await;
    assert!(sb.composer.reply.is_some());
    send(&mut sb, &b, "a reply").await;
    until(&mut sa, &a, &mut a_rx, "a sees the reply with its preview", |s| {
        shown(s, "a reply").is_some_and(|m| m.reply_to.as_ref().is_some_and(|r| r.id == id))
    })
    .await;

    // Delete after the confirm; the other side loses the message.
    act(&mut sa, &a, Msg::AskDelete(id.clone())).await;
    assert_eq!(sa.dialog(), Some(&Dialog::Delete(id.clone())));
    act(&mut sa, &a, Msg::Confirm).await;
    until(&mut sb, &b, &mut b_rx, "b sees the delete", |s| {
        s.timeline().is_some_and(|t| t.items.iter().find(|m| m.id == id).is_none_or(|m| m.deleted))
    })
    .await;

    // Typing: b's keystrokes show on a's typing line, and stop on send.
    composer::set_text(&mut sb.composer.content, "", 0, None);
    act(&mut sb, &b, Msg::Edit(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Insert('x')))).await;
    until(&mut sa, &a, &mut a_rx, "a sees b typing", |s| !s.typers().is_empty()).await;

    a.shutdown().await.expect("shutdown");
    b.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn chat_pages_up_through_500_messages_without_unbounded_growth() {
    let (a, mut a_rx, _da) = testing::engine("chat-page-a").await;
    let (b, _b_rx, _db) = testing::engine("chat-page-b").await;
    let (target, _) = server(&a, &b).await;
    for i in 0..500 {
        target.send(a.clone(), format!("message {i}"), None, Mentions::default()).await.expect("send");
    }
    let mut s = State::default();
    open(&mut s, &a, &target).await;
    let t = s.timeline().expect("timeline");
    assert_eq!(t.items.len(), MSG_LIMIT, "the first page is one page");
    assert_eq!(t.items.last().map(|m| m.text.as_str()), Some("message 499"));

    // Scroll to the top, page by page: the message that was on top stays in the list, now below the new page.
    let mut pages = 0;
    while s.timeline().is_some_and(|t| t.wants_older()) {
        let anchor = s.timeline().and_then(|t| t.oldest_id()).map(str::to_owned).expect("anchor");
        let before = s.timeline().map_or(0, |t| t.items.len());
        let task = s.read_older(&cx(&a));
        settle(&mut s, &a, task).await;
        let t = s.timeline().expect("timeline");
        let at = t.items.iter().position(|m| m.id == anchor).expect("the anchor stays loaded");
        assert_eq!(at, t.items.len() - before, "the older page lands above the anchor");
        assert!(t.items.len() <= HISTORY_CAP);
        pages += 1;
        assert!(pages < 10, "paging stops");
    }
    let t = s.timeline().expect("timeline");
    assert!(t.history_start, "paging reaches the first message");
    assert_eq!(t.items.iter().filter(|m| m.text.starts_with("message ")).count(), 500);
    assert_eq!(t.items.iter().find(|m| m.text.starts_with("message ")).map(|m| m.text.as_str()), Some("message 0"));

    // A live message lands at the bottom without dropping the scroll-back.
    target.send(a.clone(), "live".into(), None, Mentions::default()).await.expect("send");
    until(&mut s, &a, &mut a_rx, "the live message shows", |s| shown(s, "live").is_some()).await;
    assert!(s.timeline().is_some_and(|t| t.items.iter().any(|m| m.text == "message 0")), "scroll-back is kept");

    // Opening many conversations keeps only a few timelines, and drafts stay bounded.
    for i in 0..(limits::TIMELINES + 3) {
        let other = Target::Group { id: format!("g{i}") };
        composer::set_text(&mut s.composer.content, "draft", 5, None);
        let task = s.update(Msg::Open(Some(other)), &cx(&a));
        // Reads of made-up groups fail; that is fine here.
        settle(&mut s, &a, task).await;
    }
    assert!(s.timelines_len() <= limits::TIMELINES);
    assert!(s.drafts_len() <= composer::DRAFTS);

    a.shutdown().await.expect("shutdown");
    b.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn chat_attachments_send_as_chips_and_download_all_fetches_them() {
    let (a, mut a_rx, da) = testing::engine("chat-files-a").await;
    let (b, mut b_rx, _db) = testing::engine("chat-files-b").await;
    let (target, _) = server(&a, &b).await;
    let (mut sa, mut sb) = (State::default(), State::default());
    open(&mut sa, &a, &target).await;
    open(&mut sb, &b, &target).await;

    let files: Vec<_> = (0..2)
        .map(|i| {
            let p = da.join(format!("notes-{i}.txt"));
            std::fs::write(&p, format!("file {i} ").repeat(2000)).expect("write");
            p
        })
        .collect();
    act(&mut sa, &a, Msg::Picked(files)).await;
    assert_eq!(sa.staged().len(), 2, "picked files are staged as chips");
    act(&mut sa, &a, Msg::Unstage(5)).await;
    assert_eq!(sa.staged().len(), 2, "removing a chip that is not there does nothing");
    send(&mut sa, &a, "two files").await;
    assert!(sa.staged().is_empty());
    until(&mut sa, &a, &mut a_rx, "a lists the files", |s| shown(s, "two files").is_some_and(|m| m.attachments.len() == 2)).await;

    until(&mut sb, &b, &mut b_rx, "b receives the files", |s| shown(s, "two files").is_some_and(|m| m.attachments.len() == 2)).await;
    let id = shown(&sb, "two files").expect("shown").id.clone();
    if shown(&sb, "two files").is_some_and(|m| super::attachments::download_all(&m.attachments).is_some()) {
        act(&mut sb, &b, Msg::DownloadAll(id.clone())).await;
    }
    until(&mut sb, &b, &mut b_rx, "both files are downloaded", |s| {
        shown(s, "two files").is_some_and(|m| m.attachments.iter().all(|a| a.state == "downloaded" && a.local_path.is_some()))
    })
    .await;
    let m = shown(&sb, "two files").expect("shown");
    assert!(super::attachments::download_all(&m.attachments).is_none(), "Download all goes once every file is here");
    let path = m.attachments[0].local_path.clone().expect("saved");
    assert!(std::fs::read_to_string(&path).expect("saved file").starts_with("file "));

    a.shutdown().await.expect("shutdown");
    b.shutdown().await.expect("shutdown");
}

/// The mean luminance (0 dark .. 1 light) of a rendered frame.
fn luminance(ui: &mut iced_test::Simulator<'_, Msg>, theme: &iced::Theme, name: &str) -> f32 {
    let dir = std::env::temp_dir().join("dissent-iced-tests").join(format!("{name}-{}", rand::random::<u64>()));
    let file = dir.join(format!("{name}.png"));
    ui.snapshot(theme).expect("snapshot").matches_image(&file).expect("png written");
    // The simulator names the file `<stem>-<renderer>.png`.
    let png = std::fs::read_dir(&dir).expect("dir").flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "png")).expect("png");
    let img = image::open(&png).expect("decode").into_rgb8();
    let _ = std::fs::remove_dir_all(&dir);
    let n = (img.width() * img.height()) as f32;
    img.pixels().map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0).sum::<f32>() / n
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn chat_renders_in_light_mode_and_its_menu_and_confirm_are_the_kits() {
    use crate::ui::{templates, Kit, Mode};
    let (a, _rx, _da) = testing::engine("chat-light").await;
    let summary = a.create_community("Light".into()).await.expect("create");
    let id: CommunityId = summary.id.parse().expect("id");
    let channel = a.create_channel(id, "lounge".into()).await.expect("channel");
    a.send_message(id, channel.id.parse().expect("id"), "hello in the light".into()).await.expect("send");
    let target = Target::Channel { community: summary.id.clone(), channel: channel.id.clone() };
    let mut s = State::default();
    open(&mut s, &a, &target).await;
    let mid = shown(&s, "hello in the light").expect("listed").id.clone();

    let (light, dark) = (Kit::new(Mode::Light), Kit::new(Mode::Dark));
    let c = cx(&a);
    let lum_light = {
        let mut ui = iced_test::simulator(s.view(&c, &light, Default::default()));
        assert!(ui.find("hello in the light").is_ok(), "the message renders");
        luminance(&mut ui, &light.theme, "chat-light")
    };
    let lum_dark = {
        let mut ui = iced_test::simulator(s.view(&c, &dark, Default::default()));
        luminance(&mut ui, &dark.theme, "chat-dark")
    };
    assert!(lum_light > 0.75, "the light chat is light: {lum_light}");
    assert!(lum_dark < 0.25, "the dark chat is dark: {lum_dark}");

    // The message menu is the kit's: it opens at the pointer and its Delete asks with the kit's confirm.
    act(&mut s, &a, Msg::OpenMenu(mid.clone(), Some(iced::Vector::new(40.0, 10.0)))).await;
    let picked: Vec<Msg> = {
        let mut ui = iced_test::simulator(s.view(&c, &light, Default::default()));
        assert!(ui.find("Copy Message Link").is_ok(), "the menu shows");
        ui.click("Delete Message").expect("delete row");
        ui.into_messages().collect()
    };
    for m in picked {
        act(&mut s, &a, m).await;
    }
    assert_eq!(s.dialog(), Some(&Dialog::Delete(mid.clone())), "Delete asks first");
    assert!(s.menu_for(&mid).is_none(), "picking closes the menu");
    {
        let mut ui = iced_test::simulator(templates::host(s.view(&c, &light, Default::default()), s.layers(&light)));
        assert!(ui.find("Delete this message for everyone? This can't be undone.").is_ok(), "the confirm shows over the chat");
        ui.click("Cancel").expect("cancel");
        for m in ui.into_messages().collect::<Vec<_>>() {
            assert!(matches!(m, Msg::Dismiss));
        }
    }
    act(&mut s, &a, Msg::Dismiss).await;
    assert!(s.dialog().is_none() && s.layers(&light).is_empty());
    a.shutdown().await.expect("shutdown");
}

/// Markdown end to end: Enter inside an open ``` block adds a line instead of sending, the closed message goes out as
/// typed, and the other side receives the same text, its code coloured and its marks read as formatting.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn markdown_is_typed_sent_and_received_as_written() {
    let (a, mut a_rx, _da) = testing::engine("md-a").await;
    let (b, mut b_rx, _db) = testing::engine("md-b").await;
    let (target, _) = server(&a, &b).await;
    let (mut sa, mut sb) = (State::default(), State::default());
    open(&mut sa, &a, &target).await;
    open(&mut sb, &b, &target).await;

    let start = "**Look** at this:\n```rust\nfn main() {}";
    composer::set_text(&mut sa.composer.content, start, start.len(), None);
    act(&mut sa, &a, Msg::Key(Key2::Enter)).await;
    assert_eq!(sa.composer_text(), format!("{start}\n"), "Enter in an open code block adds a line");
    assert!(sa.timeline().is_some_and(|t| t.sending.is_empty()), "nothing was sent");

    let full = "**Look** at this:\n```rust\nfn main() {}\n```\n> ~~old~~ __new__ ||secret||";
    composer::set_text(&mut sa.composer.content, full, full.len(), None);
    act(&mut sa, &a, Msg::Key(Key2::Enter)).await;
    assert_eq!(sa.composer_text(), "", "a closed block sends on Enter");
    until(&mut sb, &b, &mut b_rx, "b receives the markdown as written", |s| shown(s, full).is_some()).await;
    until(&mut sa, &a, &mut a_rx, "a lists it", |s| shown(s, full).is_some()).await;

    use dissent_ui_model::markdown::{parse_blocks, Block, Inline};
    let blocks = parse_blocks(full);
    assert!(matches!(&blocks[0], Block::Para(i) if matches!(i.first(), Some(Inline::Strong(_)))), "{blocks:?}");
    assert!(blocks.iter().any(|b| matches!(b, Block::Code { lang, text } if lang == "rust" && text.contains("fn main"))), "{blocks:?}");
    assert!(blocks.iter().any(|b| matches!(b, Block::Quote(_))), "{blocks:?}");
    assert_eq!(super::rich::spoiler_count(full), 1);
    assert_eq!(dissent_ui_model::markdown::markdown_plain(full).lines().next(), Some("Look at this:"), "previews and notifications drop the marks");
    let _ = (a.shutdown().await, b.shutdown().await);
}

/// The rail's update tile (its `Ask::ViewUpdate`) opens the update dialog over the app, and Later puts the button
/// away for that release.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn the_rail_update_tile_opens_the_update_dialog() {
    use crate::app::Message;
    let (engine, _rx, dir) = crate::testing::engine("chat-update").await;
    engine.complete_first_run().expect("first run done");
    let mut app = crate::testing::app_on(&engine).await;
    let info = dissent_app::updates::UpdateInfo { version: "0.1.50".into(), current_version: "0.1.49".into(), date: None, notes: None, portable: false };
    app.settings.updates.found = Some(info);
    assert!(crate::testing::screen(&app).find(crate::views::parts::update_tile_id()).is_ok(), "the rail offers the update");
    let task = app.update(Message::Shell(crate::views::shell::Msg::Act(crate::views::shell::Act::Ask(crate::views::shell::Ask::ViewUpdate))));
    crate::testing::settle(&mut app, task).await;
    assert_eq!(app.updates.dialog.as_ref().map(|i| i.version.as_str()), Some("0.1.50"), "the dialog opens on the found update");
    assert!(crate::testing::screen(&app).find("Update available").is_ok(), "the dialog shows over the app");
    let task = app.update(Message::Updates(crate::areas::updates::Msg::Later));
    crate::testing::settle(&mut app, task).await;
    assert!(app.updates.dialog.is_none() && !app.updates.button_shown("0.1.50"), "Later closes it and hides the button for that release");
    assert!(crate::testing::screen(&app).find(crate::views::parts::update_tile_id()).is_err(), "the tile is gone after Later");
    let _ = engine.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}

/// The invite card against real engines: nothing is asked before Show preview; the host's own invite previews as Joined;
/// a stranger's card resolves with Join, and Join from the card makes it a member and turns the button to Joined.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn the_invite_card_previews_on_click_and_joins_from_the_card() {
    use super::invite::{InviteCard, JoinButton};
    let (a, _a_rx, _da) = testing::engine("invite-a").await;
    let (b, _b_rx, _db) = testing::engine("invite-b").await;
    let summary = a.create_community("Invite card".into()).await.expect("create");
    let id: CommunityId = summary.id.parse().expect("id");
    let link = a.create_full_invite(id).await.expect("invite");
    let button = |s: &State| match s.invites.get(&link) {
        Some(InviteCard::Ready { preview, joining }) => Some(JoinButton::of(preview, *joining)),
        _ => None,
    };

    let (mut sa, mut sb) = (State::default(), State::default());
    assert!(sb.invites.get(&link).is_none(), "no preview until Show preview is pressed");
    act(&mut sa, &a, Msg::ShowInvite(link.clone())).await;
    assert_eq!(button(&sa), Some(JoinButton::Open), "the host is a member: Joined, never Join");

    act(&mut sb, &b, Msg::ShowInvite(link.clone())).await;
    assert_eq!(button(&sb), Some(JoinButton::Join), "a stranger is offered Join: {:?}", sb.invites.get(&link));
    act(&mut sb, &b, Msg::JoinInvite(link.clone())).await;
    assert_eq!(button(&sb), Some(JoinButton::Open), "joined from the card");
    assert!(b.communities().iter().any(|c| c.id == summary.id), "b is in the server");
    let _ = a.shutdown().await;
    let _ = b.shutdown().await;
}

/// Polls through the area, as a user makes them: Create a Poll from the dialog, a pick and Vote on the other side,
/// the count on both, then the author's End Poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn chat_poll_is_created_voted_on_and_ended_between_two_engines() {
    use super::poll::PollMsg;
    let (a, mut a_rx, _da) = testing::engine("chat-poll-a").await;
    let (b, mut b_rx, _db) = testing::engine("chat-poll-b").await;
    let (target, _) = server(&a, &b).await;
    let (mut sa, mut sb) = (State::default(), State::default());
    open(&mut sa, &a, &target).await;
    open(&mut sb, &b, &target).await;

    act(&mut sa, &a, Msg::Poll(PollMsg::Open)).await;
    for m in [
        PollMsg::Question("Lunch?".into()),
        PollMsg::Answer(0, "Pizza".into()),
        PollMsg::Answer(1, "Sushi".into()),
        PollMsg::AddAnswer,
        PollMsg::Answer(2, "Tacos".into()),
        PollMsg::Duration(dissent_ui_model::polls::Duration::OneHour),
    ] {
        act(&mut sa, &a, Msg::Poll(m)).await;
    }
    assert!(sa.poll_form().is_some_and(|f| f.can_post()));
    act(&mut sa, &a, Msg::Poll(PollMsg::Post)).await;
    assert!(sa.poll_form().is_none(), "the dialog closes once posted");

    let poll_of = |s: &State| shown(s, "Lunch?").and_then(|m| m.poll.clone().map(|p| (m.id.clone(), p)));
    until(&mut sb, &b, &mut b_rx, "b receives the poll", |s| poll_of(s).is_some()).await;
    let (id, p) = poll_of(&sb).expect("poll");
    assert_eq!((p.answers.len(), p.multi, p.voters), (3, false, 0));

    // b picks Sushi, then changes to Tacos before voting: a single-answer poll keeps the newest pick.
    act(&mut sb, &b, Msg::Poll(PollMsg::Pick(id.clone(), 1))).await;
    act(&mut sb, &b, Msg::Poll(PollMsg::Pick(id.clone(), 2))).await;
    act(&mut sb, &b, Msg::Poll(PollMsg::Vote(id.clone()))).await;
    until(&mut sb, &b, &mut b_rx, "b sees its vote", |s| poll_of(s).is_some_and(|(_, p)| p.answers[2].mine && p.voters == 1)).await;
    until(&mut sa, &a, &mut a_rx, "a counts b's vote", |s| {
        poll_of(s).is_some_and(|(_, p)| p.answers.iter().map(|x| x.votes).collect::<Vec<_>>() == [0, 0, 1])
    })
    .await;

    act(&mut sa, &a, Msg::Poll(PollMsg::End(id.clone()))).await;
    until(&mut sb, &b, &mut b_rx, "b sees the poll closed", |s| poll_of(s).is_some_and(|(_, p)| p.ended_ms.is_some())).await;
    a.shutdown().await.expect("shutdown");
    b.shutdown().await.expect("shutdown");
}
