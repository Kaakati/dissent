//! Tests of the dialogs area: link routing as unit tests, the dialogs in `iced_test`'s simulator, and the engine-backed
//! flows `#[ignore]`d, run only through `scripts/fwtest.sh dissent-desktop-iced lib --ignored dialogs::`.

use std::collections::VecDeque;

use dissent_core::Engine;
use iced::futures::StreamExt;
use iced::Task;
use iced_runtime::Action as RtAction;

use super::route::{self, Route};
use super::{Kind, Msg, Nav, Out, Picture, State};
use crate::areas::files::os::{fake, Open};
use crate::areas::Cx;
use crate::store::Route as AppRoute;
use crate::testing;

const ADDRESS_LEN_USER: &str = "dsu1";

fn fresh() -> State {
    State::with_os(fake::opener(), fake::cancel)
}

/// Runs the engine-free messages a task produces, collecting the app actions.
async fn settle_free(state: &mut State, task: Task<Msg>) -> Vec<Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([task]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let RtAction::Output(msg) = action {
                if let Msg::Out(out) = &msg {
                    outs.push(out.clone());
                }
                if let Some(next) = state.update_free(msg, false) {
                    queue.push_back(next);
                }
            }
        }
    }
    outs
}

async fn free(state: &mut State, msg: Msg) -> Vec<Out> {
    let task = state.update_free(msg, false).expect("an engine-free message");
    settle_free(state, task).await
}

fn top(state: &State) -> &Kind {
    &state.top().expect("a dialog").kind
}

fn sim(state: &State) -> iced_test::Simulator<'_, Msg> {
    iced_test::simulator(super::view::dialog(state, state.top().expect("a dialog")))
}

// ---- Routing ----

#[test]
fn xl_only_web_and_mail_links_open_outside_and_the_rest_are_refused() {
    assert!(matches!(route::route("https://example.com/a", ""), Route::External { claimed: None, .. }));
    assert!(matches!(route::route("mailto:a@example.com", ""), Route::External { .. }));
    for bad in ["javascript:alert(1)", "file:///C:/Windows", "https://exa mple.com", " https://example.com", "https:\\\\evil.com", "https:/evil.com"] {
        assert!(matches!(route::route(bad, ""), Route::Refused(_)), "{bad}");
    }
}

#[test]
fn xl_a_link_whose_text_names_another_site_is_claimed() {
    match route::route("https://evil.example/login", "https://bank.example") {
        Route::External { claimed, .. } => assert_eq!(claimed.as_deref(), Some("bank.example")),
        other => panic!("{other:?}"),
    }
    assert!(matches!(route::route("https://bank.example/x", "https://bank.example"), Route::External { claimed: None, .. }));
}

#[test]
fn dl_deep_links_route_by_their_start_and_unknown_ones_are_refused() {
    assert!(matches!(route::deep("dissent://invite/abc"), Route::Invite(_)));
    assert!(matches!(route::deep("DISSENT://recover/abc"), Route::Recovery(_)));
    assert!(matches!(route::deep("dissent://approve/abc"), Route::Recovery(_)));
    assert!(matches!(route::deep("dissent://guardians/abc"), Route::Recovery(_)));
    assert!(matches!(route::deep("dissent://link/abc"), Route::DeviceLink(_)));
    assert_eq!(route::deep("dissent://settings/x"), Route::Refused(dissent_ui_model::links::NOT_OPENABLE.into()));
    assert_eq!(route::deep("dissent://message/garbage"), Route::Refused(dissent_ui_model::links::NOT_OPENABLE.into()));
    assert!(matches!(route::deep("https://example.com"), Route::Refused(_)), "only dissent links come from the OS");
    assert!(matches!(route::deep("dissent://invite/a\u{7}b"), Route::Refused(_)), "control characters are refused");
}

#[test]
fn dl_a_contact_link_names_a_user_and_other_addresses_are_refused() {
    let me = dissent_core::Identity::create(1).root_id();
    let link = format!("dissent://contact/{}", me.address());
    assert!(me.address().starts_with(ADDRESS_LEN_USER));
    assert_eq!(route::deep(&link), Route::Contact { link: link.clone(), id: me.to_string() });
    let server = dissent_identity::CommunityKey::generate().id().address();
    match route::deep(&format!("dissent://contact/{server}")) {
        Route::Refused(e) => assert!(e.contains("server address"), "{e}"),
        other => panic!("{other:?}"),
    }
    let mut typo = me.address();
    // Swap the last character for a different one: putting back the same one would be no typo at all.
    let last = typo.pop();
    typo.push(if last == Some('q') { 'p' } else { 'q' });
    assert!(matches!(route::deep(&format!("dissent://contact/{typo}")), Route::Refused(_)), "a typo is refused");
    assert_eq!(route::contact_id("dissent://contact/payloadwithoutaddress"), Ok(None));
}

// ---- External link ----

#[tokio::test]
async fn xl_the_confirm_shows_the_host_and_open_hands_only_the_checked_url_to_the_browser() {
    let mut s = fresh();
    free(&mut s, Msg::OpenLink { href: "https://example.com/some/path?q=1".into(), label: String::new() }).await;
    assert!(matches!(top(&s), Kind::External { claimed: None, .. }));
    let mut ui = sim(&s);
    assert!(ui.find("You’re about to open an external link").is_ok());
    assert!(ui.find("Opens in your browser, outside Dissent’s IP protection: the site sees your IP address unless your browser hides it.").is_err(), "no IP note unless hidden");
    ui.click("Open").expect("Open");
    let msgs: Vec<Msg> = ui.into_messages().collect();
    assert!(matches!(msgs.as_slice(), [Msg::OpenExternal]));
    free(&mut s, Msg::OpenExternal).await;
    assert!(fake::opened(|o| o == &Open::Url("https://example.com/some/path?q=1".into())));
    assert!(!s.is_open(), "the dialog closes once it opened");
}

#[tokio::test]
async fn xl_a_claimed_link_warns_and_cancel_opens_nothing() {
    let mut s = fresh();
    free(&mut s, Msg::OpenLink { href: "https://evil.example/never-opened".into(), label: "https://bank.example".into() }).await;
    let mut ui = sim(&s);
    assert!(ui.find("This link goes somewhere else").is_ok());
    ui.click("Cancel").expect("Cancel");
    for m in ui.into_messages() {
        free(&mut s, m).await;
    }
    assert!(!s.is_open());
    assert!(!fake::opened(|o| matches!(o, Open::Url(u) if u.contains("never-opened"))));
}

#[tokio::test]
async fn xl_the_ip_note_shows_while_the_ip_is_hidden_and_copy_toasts() {
    let mut s = fresh();
    let task = s.update_free(Msg::OpenLink { href: "https://example.org".into(), label: String::new() }, true).unwrap();
    settle_free(&mut s, task).await;
    let mut ui = sim(&s);
    assert!(ui.find("Opens in your browser, outside Dissent’s IP protection: the site sees your IP address unless your browser hides it.").is_ok());
    drop(ui);
    let outs = free(&mut s, Msg::CopyLink).await;
    assert_eq!(outs, vec![Out::Toast("Link copied".into())]);
}

#[tokio::test]
async fn xl_a_refused_link_toasts_and_opens_no_dialog() {
    let mut s = fresh();
    let outs = free(&mut s, Msg::OpenLink { href: "javascript:alert(1)".into(), label: String::new() }).await;
    assert!(matches!(outs.as_slice(), [Out::Toast(t)] if t.contains("javascript")));
    assert!(!s.is_open());
}

// ---- Disclaimer ----

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("dissent-iced-tests").join(format!("{name}-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn d_the_gate_shows_on_first_run_holds_until_accepted_and_then_stays_away() {
    let dir = temp_dir("disclaimer");
    let mut s = fresh();
    let outs = free(&mut s, Msg::RequireDisclaimer { data_dir: dir.clone() }).await;
    assert!(outs.is_empty());
    assert!(s.gating(), "D1 the gate is up on first run");

    let mut ui = sim(&s);
    assert!(ui.find("Disclaimer and Limitation of Liability").is_ok());
    assert!(ui.find("Before you start, please read how Dissent works and what you agree to.").is_ok());
    ui.click("Continue").ok();
    assert!(ui.into_messages().next().is_none(), "D3 Continue does nothing until the box is checked");

    free(&mut s, Msg::Close).await;
    assert!(s.gating(), "D4 Esc does not close the gate");

    let mut ui = sim(&s);
    ui.click("I have read and accept the Disclaimer and Limitation of Liability").expect("the checkbox");
    let msgs: Vec<Msg> = ui.into_messages().collect();
    assert!(matches!(msgs.as_slice(), [Msg::DisclaimerChecked(true)]));
    free(&mut s, Msg::DisclaimerChecked(true)).await;
    let outs = free(&mut s, Msg::AcceptDisclaimer).await;
    assert_eq!(outs, vec![Out::DisclaimerAccepted]);
    assert!(!s.is_open());

    let mut again = fresh();
    let outs = free(&mut again, Msg::RequireDisclaimer { data_dir: dir.clone() }).await;
    assert_eq!(outs, vec![Out::DisclaimerAccepted], "D6 accepted once, it does not ask again");
    assert!(!again.is_open());
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn d_quit_asks_the_app_to_quit_and_the_read_only_notice_closes() {
    let mut s = fresh();
    free(&mut s, Msg::RequireDisclaimer { data_dir: temp_dir("disclaimer-quit") }).await;
    assert_eq!(free(&mut s, Msg::Quit).await, vec![Out::Quit]);

    let mut s = fresh();
    free(&mut s, Msg::ShowDisclaimer).await;
    let mut ui = sim(&s);
    assert!(ui.find("Close").is_ok());
    assert!(ui.find("I have read and accept the Disclaimer and Limitation of Liability").is_err(), "no checkbox when read only");
    drop(ui);
    free(&mut s, Msg::Close).await;
    assert!(!s.is_open());
}

// ---- Error, About, lightbox nav ----

#[tokio::test]
async fn an_error_and_about_dialog_show_and_close() {
    let mut s = fresh();
    free(&mut s, Msg::ShowError { title: "Could not start".into(), text: "The disk is full.".into() }).await;
    let mut ui = sim(&s);
    assert!(ui.find("The disk is full.").is_ok());
    drop(ui);
    free(&mut s, Msg::ShowAbout).await;
    let mut ui = sim(&s);
    assert!(ui.find(format!("Version {}", dissent_app::updates::current_version()).as_str()).is_ok());
    drop(ui);
    free(&mut s, Msg::Close).await;
    free(&mut s, Msg::Close).await;
    assert!(!s.is_open());
}

fn lightbox_of(n: usize) -> State {
    let mut s = fresh();
    let pictures = (0..n).map(|i| Picture { path: format!("p{i}.png").into(), name: format!("p{i}.png") }).collect();
    s.next_id += 1;
    s.stack.push(super::Dialog { id: s.next_id, kind: Kind::Lightbox { pictures, index: 0, zoom: 2 } });
    s
}

#[test]
fn the_lightbox_wraps_round_and_zooms_within_its_steps() {
    let mut s = lightbox_of(3);
    let at = |s: &State| match top(s) {
        Kind::Lightbox { index, zoom, .. } => (*index, *zoom),
        _ => unreachable!(),
    };
    s.update_free(Msg::Nav(Nav::Prev), false);
    assert_eq!(at(&s).0, 2);
    s.update_free(Msg::Nav(Nav::Next), false);
    assert_eq!(at(&s).0, 0);
    for _ in 0..10 {
        s.update_free(Msg::Nav(Nav::ZoomIn), false);
    }
    assert_eq!(at(&s).1, super::ZOOMS.len() - 1);
    s.update_free(Msg::Nav(Nav::ZoomReset), false);
    assert_eq!(at(&s).1, 2);
    let mut ui = sim(&s);
    assert!(ui.find("1 of 3").is_ok() && ui.find("Loading…").is_ok());
}

// ---- Engine-backed ----

const ROUTE: AppRoute = AppRoute::Home;

fn cx(engine: &Engine) -> Cx<'_> {
    Cx { engine, services: None, route: &ROUTE }
}

async fn act(state: &mut State, engine: &Engine, msg: Msg) -> Vec<Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([state.update(msg, &cx(engine))]);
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn dialogs_an_invite_to_a_server_you_are_in_offers_open_server() {
    let (engine, _rx, _dir) = testing::engine("dialogs-invite").await;
    let community = engine.create_community("Book club".into()).await.expect("community");
    let link = engine.create_invite(community.id.parse().unwrap()).await.expect("invite");
    let mut s = fresh();
    act(&mut s, &engine, Msg::DeepLink(link)).await;
    match top(&s) {
        Kind::Invite { preview: Some(Ok(p)), .. } => assert!(p.already_member && p.name == "Book club"),
        other => panic!("{other:?}"),
    }
    let mut ui = sim(&s);
    assert!(ui.find("You're already a member of Book club.").is_ok());
    assert!(ui.find("Open server").is_ok(), "Open server replaces Join");
    drop(ui);
    let outs = act(&mut s, &engine, Msg::OpenServer).await;
    assert_eq!(outs, vec![Out::OpenServer(community.id)]);
    assert!(!s.is_open());
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn dialogs_a_contact_link_shows_the_person_and_refuses_your_own() {
    let (engine, _rx, _dir) = testing::engine("dialogs-contact").await;
    engine.set_display_name("Ada".into()).await.expect("name");
    let me = engine.me().root_id;
    let link = format!("dissent://contact/{}", me.parse::<dissent_core::RootId>().unwrap().address());
    let mut s = fresh();
    act(&mut s, &engine, Msg::DeepLink(link)).await;
    match top(&s) {
        Kind::Contact { name, is_contact, .. } => assert_eq!((name.as_deref(), *is_contact), (Some("Ada"), false)),
        other => panic!("{other:?}"),
    }
    act(&mut s, &engine, Msg::SendRequest).await;
    match top(&s) {
        Kind::Contact { error: Some(e), busy: false, .. } => assert!(e.contains("your own"), "{e}"),
        other => panic!("{other:?}"),
    }
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn dialogs_message_device_and_recovery_links_leave_as_actions() {
    let (engine, _rx, _dir) = testing::engine("dialogs-links").await;
    let mut s = fresh();
    assert_eq!(act(&mut s, &engine, Msg::DeepLink("dissent://link/abc".into())).await, vec![Out::OpenDevices("dissent://link/abc".into())]);
    assert_eq!(act(&mut s, &engine, Msg::DeepLink("dissent://recover/abc".into())).await, vec![Out::Recovery("dissent://recover/abc".into())]);
    let outs = act(&mut s, &engine, Msg::OpenLink { href: "dissent://bogus/x".into(), label: String::new() }).await;
    assert_eq!(outs, vec![Out::Toast(dissent_ui_model::links::NOT_OPENABLE.into())]);
    assert!(!s.is_open(), "no dialog for a link that only moves the view");
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn dialogs_the_lightbox_decodes_a_sealed_picture() {
    let (engine, _rx, _dir) = testing::engine("dialogs-lightbox").await;
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 30, 30, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    engine.set_avatar(png).await.expect("avatar");
    let path: std::path::PathBuf = engine.me().avatar.expect("an avatar path").into();
    let mut s = fresh();
    act(&mut s, &engine, Msg::Lightbox { pictures: vec![Picture { path: path.clone(), name: "avatar.png".into() }], index: 0 }).await;
    assert!(s.picture(&path).is_some(), "the picture decoded");
    let mut ui = sim(&s);
    assert!(ui.find("Loading…").is_err());
    assert!(ui.find("avatar.png").is_ok());
    engine.shutdown().await.expect("shutdown");
}
