//! Tests of the files area. The pure rules (filters, sort, pager, transfer tabs and actions) run as unit tests; the
//! views render in `iced_test`'s simulator; the engine-backed ones are `#[ignore]` and run only through
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored files::`.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use dissent_core::tracker::catalog::{FilesView, ListingView, StandingView};
use dissent_core::{Engine, EngineEvent, MessageRef, TransferView};
use iced::futures::StreamExt;
use iced::Task;
use iced_runtime::Action as RtAction;
use tokio::sync::broadcast;

use super::os::{fake, Open};
use super::tracker::{self, Change, Filters, Health, SortKey, Tab};
use super::transfers::{self, Action};
use super::{view, Loaded, Msg, Out, Page, State};
use crate::areas::Cx;
use crate::store::Route;
use crate::testing;

/// The look the views draw with in these tests.
static KIT: std::sync::LazyLock<crate::ui::Kit> = std::sync::LazyLock::new(crate::ui::Kit::default);

fn listing(i: usize, seeders: u32, tags: &[&str]) -> ListingView {
    ListingView {
        id: format!("l{i:05}"),
        category: if i.is_multiple_of(2) { "even".into() } else { "odd".into() },
        name: format!("File {i:05}.txt"),
        ext: "txt".into(),
        kind: if i.is_multiple_of(3) { "Video".into() } else { "Document".into() },
        mime: "text/plain".into(),
        size: i as u64 * 1000,
        cipher_size: 0,
        pieces: 1,
        fingerprint: "ab".repeat(32),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        description: String::new(),
        lister: String::new(),
        lister_name: format!("lister{}", i % 7),
        added_ms: 1_700_000_000_000 + i as u64,
        also_listed_by: Vec::new(),
        seeders,
        leechers: 0,
        completed: i as u32,
        mine: i.is_multiple_of(5),
        local: if i.is_multiple_of(4) { "seeding".into() } else { "none".into() },
        local_path: None,
        danger: None,
        over_limit: None,
        progress: 0.0,
        can_edit: false,
        folder: None,
    }
}

fn catalog(n: usize) -> FilesView {
    FilesView {
        can_manage: true,
        categories: Vec::new(),
        listings: (0..n).map(|i| listing(i, (i % 7) as u32, if i.is_multiple_of(10) { &["rare"] } else { &["common"] })).collect(),
        locked: 0,
        standing: StandingView {
            level: 1,
            level_name: "Newcomer".into(),
            next: None,
            credited_bytes: 0,
            served_members: 0,
            uploaded: 0,
            downloaded: 0,
            ratio: None,
        },
        rules: Default::default(),
        all_types: vec!["Document".into(), "Video".into()],
    }
}

fn transfer(id: &str, state: &str) -> TransferView {
    TransferView {
        id: id.into(),
        message_id: format!("m-{id}"),
        direction: "download".into(),
        name: format!("{id}.zip"),
        size: 1024,
        state: state.into(),
        progress: 0.5,
        peers: 1,
        started_ms: 0,
        local_path: (state == "done").then(|| format!("C:/downloads/{id}.zip")),
        error: (state == "failed").then(|| "No source answered".into()),
        rate_bps: 0,
        sources: Vec::new(),
        pieces: None,
    }
}

#[test]
fn fp1_the_default_is_25_per_page_sorted_by_seeders_largest_first() {
    let f = Filters::default();
    assert_eq!((f.page_size, f.page, f.sort, f.desc), (25, 1, SortKey::Seeders, true));
    let view = catalog(100);
    let rows = f.rows(&view);
    assert!(rows.windows(2).all(|w| w[0].seeders >= w[1].seeders));
    assert_eq!(tracker::page_range(rows.len(), 1, 25), 0..25);
}

#[test]
fn fp2_fp3_page_turns_move_and_new_listings_do_not() {
    let mut f = Filters::default();
    f.apply(Change::Page(3));
    assert_eq!(f.page, 3);
    f.apply(Change::Page(2));
    assert_eq!(f.page, 2);
    // A catalog that grows keeps the page.
    f.clamp_page(catalog(200).listings.len());
    assert_eq!(f.page, 2);
    f.apply(Change::Open(Some("l00001".into())));
    assert_eq!(f.page, 2, "opening a listing is not a filter change");
}

#[test]
fn fp4_to_fp7_every_filter_change_returns_to_page_1() {
    for change in [
        Change::PageSize(50),
        Change::Tag("rare".into()),
        Change::Query("file 0001".into()),
        Change::Sort(SortKey::Name),
        Change::Health(Health::Dead),
        Change::ToggleType("Video".into()),
        Change::Category(Some("odd".into())),
        Change::Tab(Tab::Uploads),
    ] {
        let mut f = Filters { page: 4, ..Filters::default() };
        f.apply(change.clone());
        assert_eq!(f.page, 1, "{change:?}");
    }
}

#[test]
fn fp5_fp6_tags_and_search_count_what_matches_and_the_last_page_holds_the_rest() {
    let view = catalog(1000);
    let mut f = Filters::default();
    f.apply(Change::Tag("rare".into()));
    let rows = f.rows(&view);
    assert_eq!(rows.len(), 100);
    assert_eq!(tracker::pages(rows.len(), 15), 7);
    assert_eq!(tracker::page_range(rows.len(), 7, 15), 90..100, "the last page holds the rest");
    f.apply(Change::Tag("rare".into()));
    assert_eq!(f.tag, None, "pressing the tag again clears it");
    f.apply(Change::Query("FILE 00099".into()));
    assert_eq!(f.rows(&view).len(), 1, "search ignores case");
    f.apply(Change::Query("#rar".into()));
    assert_eq!(f.rows(&view).len(), 100, "a #word searches tags");
}

#[test]
fn fp7_a_header_flips_its_own_order_and_another_sorts_largest_first() {
    let mut f = Filters::default();
    f.apply(Change::Sort(SortKey::Seeders));
    assert!(!f.desc);
    f.apply(Change::Sort(SortKey::Name));
    assert!(f.desc && f.sort == SortKey::Name);
    f.apply(Change::Sort(SortKey::Name));
    let view = catalog(30);
    let names: Vec<&str> = f.rows(&view).iter().map(|l| l.name.as_str()).collect();
    assert!(names.windows(2).all(|w| w[0] <= w[1]), "ascending by name");
}

#[test]
fn fp8_an_emptied_page_moves_to_the_last_valid_page_and_stays() {
    let mut f = Filters { page: 10, ..Filters::default() };
    f.clamp_page(60);
    assert_eq!(f.page, 3);
    f.clamp_page(1000);
    assert_eq!(f.page, 3, "it stays there when the list grows back");
    f.clamp_page(0);
    assert_eq!(f.page, 1);
}

#[test]
fn filters_by_tab_category_type_and_health() {
    let view = catalog(100);
    let count = |f: &Filters| f.rows(&view).len();
    let mut f = Filters::default();
    f.apply(Change::Tab(Tab::Seeding));
    assert_eq!(count(&f), 25);
    f.apply(Change::Tab(Tab::Uploads));
    assert_eq!(count(&f), 20);
    let mut f = Filters::default();
    f.apply(Change::Category(Some("odd".into())));
    assert_eq!(count(&f), 50);
    f.apply(Change::ToggleType("Video".into()));
    assert!(f.rows(&view).iter().all(|l| l.kind != "Video" && l.category == "odd"));
    let mut f = Filters::default();
    f.apply(Change::Health(Health::Dead));
    assert!(f.rows(&view).iter().all(|l| l.seeders == 0));
    f.apply(Change::Health(Health::Well));
    assert!(f.rows(&view).iter().all(|l| l.seeders >= 5));
}

#[test]
fn page_numbers_keep_the_ends_and_the_neighbours() {
    assert_eq!(tracker::page_numbers(1, 1), vec![Some(1)]);
    assert_eq!(tracker::page_numbers(5, 10), vec![Some(1), None, Some(4), Some(5), Some(6), None, Some(10)]);
    assert_eq!(tracker::page_numbers(2, 4), vec![Some(1), Some(2), Some(3), Some(4)]);
}

#[test]
fn fp10_five_thousand_listings_filter_and_page_quickly() {
    let view = catalog(5000);
    let mut f = Filters::default();
    let start = std::time::Instant::now();
    f.apply(Change::Query("file 04".into()));
    let rows = f.rows(&view);
    let range = tracker::page_range(rows.len(), 2, f.page_size);
    assert_eq!(range.len(), 25);
    assert!(start.elapsed() < Duration::from_millis(500), "{:?}", start.elapsed());
}

#[test]
fn transfers_split_into_tabs_with_the_actions_of_their_state() {
    let all = vec![transfer("a", "active"), transfer("p", "paused"), transfer("w", "waiting"), transfer("d", "done"), transfer("f", "failed")];
    assert_eq!(transfers::of_tab(&all, transfers::Tab::Active).len(), 3);
    assert_eq!(transfers::of_tab(&all, transfers::Tab::Done).len(), 1);
    assert_eq!(transfers::of_tab(&all, transfers::Tab::Failed).len(), 1);
    assert_eq!(transfers::actions(&all[0]), [Action::Pause, Action::Cancel]);
    assert_eq!(transfers::actions(&all[1]), [Action::Resume, Action::Cancel]);
    assert_eq!(transfers::actions(&all[3]), [Action::Reveal, Action::Remove]);
    assert_eq!(transfers::actions(&all[4]), [Action::Retry, Action::Remove]);
    let none = dissent_ui_model::transfer::Live::default();
    assert_eq!(transfers::line_of(&all[4], 0.5, none).0.detail, "No source answered");
    assert!(!transfers::line_of(&all[4], 0.5, none).1, "a failed transfer has no bar");
    let fast = TransferView { rate_bps: 3 * 1024 * 1024, ..transfer("x", "active") };
    let (line, bar) = transfers::line_of(&fast, 0.5, none);
    assert!(bar);
    assert_eq!(line.percent, "50%");
    assert!(line.detail.contains("3.0 MB/s"), "{}", line.detail);
    let stalled = dissent_ui_model::transfer::Live { rate_bps: None, stalled_ms: Some(30_000) };
    let (line, _) = transfers::line_of(&fast, 0.5, stalled);
    assert!(line.detail.starts_with("Stalled: no data for 30 s"), "{}", line.detail);
    assert!(!line.detail.contains("MB/s"), "a stalled transfer shows no stale speed");
    assert_eq!(transfers::line_of(&all[3], 1.0, none).0.tone, dissent_ui_model::transfer::LineTone::Success);
    assert_eq!(transfers::ext_label("archive.tar.gz"), "GZ");
    assert_eq!(transfers::ext_label("README"), "FILE");
}

#[test]
fn the_route_hint_says_relay_only_when_the_ip_is_hidden() {
    let mut s = State::with_os(fake::opener(), fake::cancel);
    assert_eq!(s.route().hint(), "Peer to peer, end-to-end encrypted");
    s.set_relayed(true);
    assert_eq!(s.route().hint(), "Through a relay, still end-to-end encrypted");
}

fn ui_with(page: Page) -> State {
    let mut s = State::with_os(fake::opener(), fake::cancel);
    s.page = Some(page);
    s
}

fn land_query<V>(q: &mut crate::store::query::Query<V>, v: V) {
    let (task, handle) = Task::<()>::none().abortable();
    drop(task);
    let g = q.begin(handle);
    q.finish(g, v);
}

#[test]
fn the_transfers_page_shows_tabs_rows_and_the_storage_panel() {
    let mut s = ui_with(Page::Transfers);
    land_query(&mut s.transfers, Arc::new(vec![transfer("a", "active"), transfer("d", "done")]));
    let mut ui = iced_test::simulator(view::view(&s, &KIT, None));
    assert!(ui.find("Active").is_ok() && ui.find("Completed").is_ok() && ui.find("Failed").is_ok());
    assert!(ui.find("a.zip").is_ok(), "the active one shows on the Active tab");
    assert!(ui.find("d.zip").is_err(), "the done one is on its own tab");
    assert!(ui.find("Storage").is_ok());
    // The row's actions are round icon buttons (their names are tooltips): a running one offers Pause first.
    assert_eq!(transfers::actions(&transfer("a", "active")).first(), Some(&Action::Pause));
    drop(ui);

    s.transfer_tab = transfers::Tab::Failed;
    let mut ui = iced_test::simulator(view::view(&s, &KIT, None));
    assert!(ui.find("No failed transfers.").is_ok());
}

#[test]
fn the_tracker_page_lists_filters_and_pages() {
    let mut s = ui_with(Page::Tracker { community: "c".into() });
    s.catalogs.touch("c".into(), Default::default);
    land_query(s.catalogs.get_mut(&"c".to_string()).unwrap(), Arc::new(catalog(60)));
    let mut ui = iced_test::simulator(view::view(&s, &KIT, None));
    assert!(ui.find("Browse").is_ok() && ui.find("My seeding").is_ok() && ui.find("Uploads").is_ok());
    assert!(ui.find("Showing 1–25 of 60").is_ok());
    assert!(ui.find("YOUR STANDING").is_ok());
    ui.click("Next").expect("a next page");
    let msgs: Vec<Msg> = ui.into_messages().collect();
    assert!(matches!(msgs.as_slice(), [Msg::Filter(Change::Page(2))]));
}

#[test]
fn the_saved_page_says_when_nothing_is_saved() {
    let mut s = ui_with(Page::Saved);
    land_query(&mut s.saved, Arc::new(super::saved::Saved::default()));
    let mut ui = iced_test::simulator(view::view(&s, &KIT, None));
    assert!(ui.find("No saved messages").is_ok());
}

#[test]
fn progress_events_move_the_bar_until_the_next_read() {
    let mut s = ui_with(Page::Transfers);
    land_query(&mut s.transfers, Arc::new(vec![transfer("a", "active")]));
    let wants = s.on_event(&EngineEvent::AttachmentProgress { message_id: "m-a".into(), attachment_id: "a".into(), progress: 0.9 });
    assert!(!wants, "a progress event needs no read");
    assert_eq!(s.progress_of(&s.transfers()[0]), 0.9);
    s.land(Loaded::Transfers(99, Ok(Arc::new(vec![transfer("a", "active")]))));
    assert!(s.progress.is_empty(), "a read clears the local progress");
}

#[test]
fn a_file_being_sent_moves_its_bar_and_offers_no_pause() {
    let mut s = ui_with(Page::Transfers);
    let sending = TransferView { direction: "upload".into(), ..transfer("u", "active") };
    land_query(&mut s.transfers, Arc::new(vec![sending.clone()]));
    let upload = dissent_core::UploadView { sending_to: 1, progress: 0.7, rate_bps: 0, delivered: 0 };
    assert!(!s.on_event(&EngineEvent::UploadProgress { attachment_id: "u".into(), upload }));
    assert_eq!(s.progress_of(&s.transfers()[0]), 0.7);
    assert!(transfers::actions(&sending).is_empty(), "others' downloads are not this device's to pause");
    let sent = TransferView { direction: "upload".into(), ..transfer("u", "done") };
    assert_eq!(transfers::actions(&sent), [Action::Reveal, Action::Remove]);
}

// ---- Engine-backed ----

const ROUTE: Route = Route::Home;

fn cx(engine: &Engine) -> Cx<'_> {
    Cx { engine, services: None, route: &ROUTE }
}

async fn settle(state: &mut State, engine: &Engine, task: Task<Msg>) -> Vec<Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([task]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let RtAction::Output(msg) = action {
                if let Msg::Out(out) = &msg {
                    outs.push(out.clone());
                }
                queue.push_back(state.update(msg, &cx(engine)));
            }
        }
    }
    outs
}

async fn act(state: &mut State, engine: &Engine, msg: Msg) -> Vec<Out> {
    let task = state.update(msg, &cx(engine));
    settle(state, engine, task).await
}

async fn pump(state: &mut State, engine: &Engine, rx: &mut broadcast::Receiver<EngineEvent>) {
    while let Ok(event) = rx.try_recv() {
        if state.on_event(&event) {
            let task = state.flush(&cx(engine));
            settle(state, engine, task).await;
        }
    }
}

fn message_ref(text: &str) -> MessageRef {
    MessageRef { community: None, channel: None, peer: Some("a".repeat(52)), message_id: "m1".into(), text: text.into(), author_name: "Ada".into(), ms: 1 }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn files_transfers_page_reads_settings_and_changes_the_download_folder() {
    let (engine, mut rx, dir) = testing::engine("files-transfers").await;
    let mut s = State::with_os(fake::opener(), fake::next);
    act(&mut s, &engine, Msg::Show(Some(Page::Transfers))).await;
    let settings = s.settings().expect("the settings load with the page").clone();
    assert!(settings.download_dir_is_default, "DL1 the default folder, with no reset");
    assert!(s.stats().is_some(), "the store meter loads");

    act(&mut s, &engine, Msg::AutoAccept(Some(25 * 1024 * 1024))).await;
    assert_eq!(s.settings().unwrap().auto_accept_bytes, Some(25 * 1024 * 1024));

    let folder = dir.join("chosen-downloads");
    std::fs::create_dir_all(&folder).unwrap();
    *fake::NEXT_PICK.lock().unwrap() = Some(vec![folder.clone()]);
    act(&mut s, &engine, Msg::ChangeDownloadDir).await;
    let now = s.settings().unwrap();
    assert!(!now.download_dir_is_default && now.download_dir.contains("chosen-downloads"), "DL3 Change saves the folder: {}", now.download_dir);

    *fake::NEXT_PICK.lock().unwrap() = Some(vec![dir.join("does-not-exist")]);
    act(&mut s, &engine, Msg::ChangeDownloadDir).await;
    assert!(s.dir_error().is_some(), "DL6 a missing folder is reported");

    act(&mut s, &engine, Msg::ResetDownloadDir).await;
    assert!(s.settings().unwrap().download_dir_is_default && s.dir_error().is_none(), "DL4 reset");
    pump(&mut s, &engine, &mut rx).await;
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn files_saved_page_lists_jumps_and_removes_bookmarks_and_reminders() {
    let (engine, _rx, _dir) = testing::engine("files-saved").await;
    engine.add_bookmark(message_ref("keep this")).expect("bookmark");
    engine.add_reminder(message_ref("remind me"), u64::MAX / 2).expect("reminder");
    let mut s = State::with_os(fake::opener(), fake::cancel);
    act(&mut s, &engine, Msg::Show(Some(Page::Saved))).await;
    let saved = s.saved().expect("loaded").clone();
    assert_eq!(saved.bookmarks.len(), 1);
    assert_eq!(saved.bookmarks[0].text, "keep this");
    assert_eq!(saved.reminders.len(), 1);

    let place = saved.bookmarks[0].place.clone().expect("a place");
    let outs = act(&mut s, &engine, Msg::Jump(dissent_ui_model::links::MessageLink { place, message_id: "m1".into() })).await;
    assert!(matches!(outs.as_slice(), [Out::JumpTo(l)] if l.message_id == "m1"));

    act(&mut s, &engine, Msg::Unsave(saved.bookmarks[0].id.clone())).await;
    assert!(engine.list_bookmarks().is_empty(), "Remove removes it");
    assert!(s.saved().unwrap().bookmarks.is_empty());
    act(&mut s, &engine, Msg::CancelReminder(saved.reminders[0].id.clone())).await;
    assert!(engine.list_reminders().is_empty());
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn files_tracker_reads_a_servers_catalog_and_keeps_few_in_memory() {
    let (engine, _rx, _dir) = testing::engine("files-tracker").await;
    let mut s = State::with_os(fake::opener(), fake::cancel);
    let mut ids = Vec::new();
    for i in 0..5 {
        ids.push(engine.create_community(format!("Server {i}")).await.expect("community").id);
    }
    for id in &ids {
        act(&mut s, &engine, Msg::Show(Some(Page::Tracker { community: id.clone() }))).await;
        let view = s.catalog().expect("the catalog loads");
        assert!(view.can_manage && view.listings.is_empty());
        assert!(s.catalogs_len() <= super::CATALOGS);
    }
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn files_saved_rows_carry_the_authors_picture() {
    let (engine, _rx, _dir) = testing::engine("files-saved-avatar").await;
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([30, 120, 200, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    engine.set_avatar(png).await.expect("avatar");
    let mine = engine.me().avatar.expect("an avatar path");
    let community = engine.create_community("Book Club".into()).await.expect("community");
    let id = community.id.parse().expect("community id");
    let channel = engine.create_channel(id, "general".into()).await.expect("channel");
    let sent = engine.send_message(id, channel.id.parse().expect("channel id"), "with a face".into()).await.expect("send");
    let message = MessageRef { community: Some(community.id.clone()), channel: Some(channel.id.clone()), peer: None, message_id: sent.id.clone(), text: sent.text.clone(), author_name: sent.author_name.clone(), ms: sent.ms };
    engine.add_bookmark(message).expect("bookmark");
    let mut s = State::with_os(fake::opener(), fake::cancel);
    act(&mut s, &engine, Msg::Show(Some(Page::Saved))).await;
    let saved = s.saved().expect("loaded");
    assert_eq!(saved.bookmarks[0].item.id, sent.id, "the live message is shown");
    assert_eq!(saved.bookmarks[0].avatar.as_deref(), Some(mine.as_str()), "the author's picture, not initials");
    assert_eq!(s.wanted_avatars(), vec![mine], "the shell is asked to load it");
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn files_sf6_only_saved_files_open_and_checked_paths_reach_the_opener() {
    let (engine, _rx, dir) = testing::engine("files-open").await;
    let mut s = State::with_os(fake::opener(), fake::cancel);
    let stranger = dir.join("not-saved-by-dissent.txt");
    std::fs::write(&stranger, b"x").unwrap();
    act(&mut s, &engine, Msg::OpenFile(stranger.clone())).await;
    assert!(s.error().is_some_and(|e| e.contains("not saved by Dissent")), "{:?}", s.error());
    assert!(!fake::opened(|o| matches!(o, Open::Path(p) if p == &stranger)), "nothing opened");
    act(&mut s, &engine, Msg::RevealFile(stranger.clone())).await;
    assert!(!fake::opened(|o| matches!(o, Open::Reveal(p) if p == &stranger)));

    let checked = dir.join("checked.txt");
    act(&mut s, &engine, Msg::OpenChecked(Open::Reveal(checked.clone()))).await;
    assert!(fake::opened(|o| o == &Open::Reveal(checked.clone())), "an already checked path goes to the OS");
    engine.shutdown().await.expect("shutdown");
}

// ---- Adding from the Files page ----

#[test]
fn a_new_category_form_becomes_the_engines_input() {
    use super::adding::{tags_of, CategoryDraft, WHO};
    assert_eq!(tags_of("#stable #win, linux"), vec!["stable", "win", "linux"]);
    let mut d = CategoryDraft::default();
    assert!(d.input().is_err(), "a category needs a name");
    d.name = "  Releases ".into();
    d.types.insert("Archive".into());
    d.who = WHO[0];
    d.ratio_on = true;
    d.ratio = "0.8".into();
    d.after_gb = "2".into();
    d.seed_on = true;
    d.hours = "0".into();
    let input = d.input().expect("ready");
    assert_eq!(input.name, "Releases");
    assert_eq!(input.types, vec!["Archive"]);
    assert_eq!(input.add.min_rank, "member");
    assert_eq!(input.rules.min_ratio_milli, Some(800));
    assert_eq!(input.rules.ratio_after_bytes, 2_000_000_000);
    assert_eq!(input.rules.seed_hours, Some(1), "at least an hour");
    d.ratio = "lots".into();
    assert!(d.input().is_err());
    d.ratio = "0.5".into();
    assert!(d.input().unwrap().visible.is_none(), "every member by default");
    d.restricted = true;
    d.picked.insert("maya".into());
    let v = d.input().unwrap().visible.expect("only some members");
    assert_eq!((v.min_rank.as_str(), v.members), ("admin", vec!["maya".to_string()]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn files_adds_a_category_files_and_a_folder_from_the_files_page() {
    use super::adding::{Form, Msg as Add};
    let (engine, _rx, dir) = testing::engine("files-adds").await;
    let mut s = State::with_os(fake::opener(), fake::next);
    let id = engine.create_community("Riverside".into()).await.expect("community").id;
    act(&mut s, &engine, Msg::Show(Some(Page::Tracker { community: id.clone() }))).await;
    {
        let mut ui = iced_test::simulator(view::view(&s, &KIT, None));
        assert!(ui.find("Create the first category").is_ok(), "a manager with no categories is offered one");
    }

    // The first category, from the empty page.
    act(&mut s, &engine, Msg::Add(Add::NewCategory)).await;
    act(&mut s, &engine, Msg::Add(Add::Name("Releases".into()))).await;
    let outs = act(&mut s, &engine, Msg::Add(Add::SaveCategory)).await;
    assert!(outs.contains(&Out::Toast("Category saved".into())), "{outs:?}");
    assert!(s.adding.is_none(), "the dialog closes");
    let view = s.catalog().expect("catalog");
    let releases = view.categories.iter().find(|c| c.name == "Releases").expect("the category is made").id.clone();
    assert_eq!(s.filters.category.as_deref(), Some(releases.as_str()), "the new category becomes the filter");

    // A members-only category: the owner is listed among the members to pick, and the category is made restricted.
    act(&mut s, &engine, Msg::Add(Add::NewCategory)).await;
    let Some(Form::Category(d)) = s.adding.as_ref().map(|a| &a.form) else { panic!("the dialog opens") };
    assert_eq!(d.members.len(), 1, "the owner is the only member");
    let me = d.members[0].0.clone();
    act(&mut s, &engine, Msg::Add(Add::Name("Staff".into()))).await;
    act(&mut s, &engine, Msg::Add(Add::Restricted(true))).await;
    act(&mut s, &engine, Msg::Add(Add::ToggleMember(me))).await;
    act(&mut s, &engine, Msg::Add(Add::SaveCategory)).await;
    assert!(s.adding.is_none(), "saved: {:?}", s.adding.as_ref().and_then(|a| a.error.clone()));
    let staff = s.catalog().unwrap().categories.iter().find(|c| c.name == "Staff").expect("made").clone();
    assert!(staff.restricted, "only some members see it");
    s.filters.apply(Change::Category(Some(releases.clone())));

    // Add files: the picked files are checked, then listed.
    let (a, b) = (dir.join("notes.txt"), dir.join("plan.txt"));
    std::fs::write(&a, b"first file").unwrap();
    std::fs::write(&b, b"second file").unwrap();
    *fake::NEXT_PICK.lock().unwrap() = Some(vec![a.clone(), b.clone()]);
    act(&mut s, &engine, Msg::Add(Add::AddFiles)).await;
    let Some(Form::Files(f)) = s.adding.as_ref().map(|a| &a.form) else { panic!("the Add files dialog opens") };
    assert_eq!(s.adding.as_ref().unwrap().title, "Add files to Releases");
    assert_eq!(f.cta(), "Add 2 files", "both checked and ready");
    {
        let mut ui = iced_test::simulator(view::view(&s, &KIT, None));
        assert!(ui.find("notes.txt").is_ok() && ui.find("Add 2 files").is_ok());
    }
    act(&mut s, &engine, Msg::Add(Add::Tags("#docs".into()))).await;
    let outs = act(&mut s, &engine, Msg::Add(Add::Submit)).await;
    assert!(outs.contains(&Out::Toast("2 files added".into())), "{outs:?}");
    let view = s.catalog().expect("catalog");
    assert_eq!(view.listings.len(), 2);
    assert!(view.listings.iter().all(|l| l.tags == vec!["docs".to_string()]));

    // Add folder: listed whole, seeded where it is.
    let photos = dir.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::write(photos.join("x.txt"), b"x").unwrap();
    std::fs::write(photos.join("y.txt"), b"y").unwrap();
    *fake::NEXT_PICK.lock().unwrap() = Some(vec![photos.clone()]);
    act(&mut s, &engine, Msg::Add(Add::AddFolder)).await;
    let Some(Form::Folder(f)) = s.adding.as_ref().map(|a| &a.form) else { panic!("the Add folder dialog opens") };
    assert!(f.scan.is_some(), "the folder was read: {:?}", s.adding.as_ref().unwrap().error);
    assert_eq!(f.cta(), "List folder \u{b7} 2 files");
    let outs = act(&mut s, &engine, Msg::Add(Add::Submit)).await;
    assert!(outs.iter().any(|o| matches!(o, Out::Toast(t) if t.starts_with("Folder listed"))), "{outs:?}");
    assert_eq!(s.catalog().expect("catalog").listings.len(), 3, "the folder is one listing");
    engine.shutdown().await.expect("shutdown");
}
