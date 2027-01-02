//! Tests of onboarding: the passphrase rules, the gate's screens in the simulator, a real portable unlock in a temp
//! folder (no engine), and the engine-backed first-run flows `#[ignore]`d, run only through
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored onboarding::`.

use std::collections::VecDeque;

use dissent_app::profile::{ChooserInfo, Choice};
use dissent_core::Engine;
use iced::futures::StreamExt;
use iced_runtime::Action as RtAction;

use super::first_run;
use super::gate::{self, Gate, Screen};
use super::Strength;
use crate::areas::files::os::fake;
use crate::areas::Cx;
use crate::boot::NotStarted;
use crate::store::Route;
use crate::testing;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("dissent-iced-tests").join(format!("{name}-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn run_gate(g: &mut Gate, msg: gate::Msg) -> Vec<gate::Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([g.update(msg)]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let RtAction::Output(msg) = action {
                if let gate::Msg::Out(out) = &msg {
                    outs.push(out.clone());
                }
                queue.push_back(g.update(msg));
            }
        }
    }
    outs
}

#[test]
fn e_the_strength_hint_follows_the_web_rules() {
    assert_eq!(Strength::of("short"), Strength::Short);
    assert_eq!(Strength::of("abcdefgh"), Strength::Weak);
    assert_eq!(Strength::of("abcdEFG1"), Strength::Fair, "three kinds");
    assert_eq!(Strength::of("abcdefghijkl"), Strength::Fair, "twelve characters");
    assert_eq!(Strength::of("abcdEFGH1234"), Strength::Strong);
    assert_eq!(Strength::of("abcdefghijklmnop"), Strength::Strong, "sixteen characters");
    assert_eq!(Strength::Short.text(), "Use at least 8 characters.");
    assert_eq!(Strength::of("ééééééé"), Strength::Short, "length counts characters, not bytes");
}

#[test]
fn the_chooser_greys_out_what_needs_an_installed_profile() {
    let g = Gate::chooser(ChooserInfo { choice: None, installed_profile: false });
    let mut ui = iced_test::simulator(g.view());
    assert!(ui.find("How do you want to use Dissent here?").is_ok());
    assert!(ui.find(gate::NO_INSTALLED).is_ok());
    ui.click("Link as a new device (recommended for a USB stick)").expect("Link is offered");
    let msgs: Vec<gate::Msg> = ui.into_messages().collect();
    assert!(matches!(msgs.as_slice(), [gate::Msg::Pick(Choice::Link)]));
    let mut ui = iced_test::simulator(g.view());
    ui.click("Use this computer's Dissent profile").ok();
    assert!(ui.into_messages().next().is_none(), "the installed option does nothing without a profile");
}

#[tokio::test]
async fn e_a_new_passphrase_must_be_long_enough_and_typed_twice_the_same() {
    let dir = temp_dir("gate-rules");
    let mut g = Gate::unlock(dir.clone());
    assert_eq!(g.screen(), &Screen::Unlock { creating: true, copying: false });
    let mut ui = iced_test::simulator(g.view());
    assert!(ui.find("Create a passphrase").is_ok() && ui.find("Create profile").is_ok());
    drop(ui);
    run_gate(&mut g, gate::Msg::Pass("short".into())).await;
    run_gate(&mut g, gate::Msg::Submit).await;
    assert_eq!(g.error(), Some("Use at least 8 characters."));
    run_gate(&mut g, gate::Msg::Pass("long enough pass".into())).await;
    run_gate(&mut g, gate::Msg::Again("long enough pas".into())).await;
    run_gate(&mut g, gate::Msg::Submit).await;
    assert_eq!(g.error(), Some(gate::MISMATCH));
    assert!(dissent_app::profile::is_new_profile(&dir), "nothing was written");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_second_instance_and_failure_screens_offer_quit() {
    for g in [Gate::from_not_started(&NotStarted::SecondInstance), Gate::failed("The disk is full.".into())] {
        let mut ui = iced_test::simulator(g.view());
        ui.click("Quit").expect("Quit");
        let msgs: Vec<gate::Msg> = ui.into_messages().collect();
        assert!(matches!(msgs.as_slice(), [gate::Msg::Quit]));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn onboarding_a_portable_profile_is_created_refuses_a_wrong_passphrase_and_unlocks() {
    // The engine the unlock starts binds loopback only.
    std::env::set_var("DISSENT_LOOPBACK", "1");
    let dir = temp_dir("gate-unlock");
    let mut g = Gate::unlock(dir.clone());
    run_gate(&mut g, gate::Msg::Pass("correct horse battery".into())).await;
    run_gate(&mut g, gate::Msg::Again("correct horse battery".into())).await;
    let outs = run_gate(&mut g, gate::Msg::Submit).await;
    let booted = match outs.as_slice() {
        [gate::Out::Booted(b)] => b.clone(),
        other => panic!("{other:?} {:?}", g.error()),
    };
    assert!(!dissent_app::profile::is_new_profile(&dir), "the identity was saved");
    let root = booted.engine.me().root_id;

    // First run with real services: the phrase shows, and restoring it replaces the engine with the same identity.
    let services = booted.services.clone().unwrap();
    let real = |engine| Cx { engine, services: Some(&services), route: &ROUTE };
    let mut first = first_run::State::with_picker(fake::cancel);
    let mut queue = VecDeque::from([first.update(first_run::Msg::Check, &real(&booted.engine))]);
    let mut outs = Vec::new();
    let step = |first: &mut first_run::State, msg: first_run::Msg, outs: &mut Vec<first_run::Out>, queue: &mut VecDeque<_>| {
        if let first_run::Msg::Out(out) = &msg {
            outs.push(out.clone());
        }
        queue.push_back(first.update(msg, &real(&booted.engine)));
    };
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(RtAction::Output(msg)) = stream.next().await {
            step(&mut first, msg, &mut outs, &mut queue);
        }
    }
    assert!(first.is_open(), "a new portable identity is a first run");
    let words = first.words().expect("the phrase").to_vec();
    assert_eq!(words.len(), 24);
    step(&mut first, first_run::Msg::OpenRestore, &mut outs, &mut queue);
    let paste = iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(words.join(" ").into()));
    step(&mut first, first_run::Msg::RestoreEdit(paste), &mut outs, &mut queue);
    step(&mut first, first_run::Msg::Restore, &mut outs, &mut queue);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(RtAction::Output(msg)) = stream.next().await {
            step(&mut first, msg, &mut outs, &mut queue);
        }
    }
    let restarted = outs.iter().find_map(|o| match o {
        first_run::Out::EngineRestarted(b) => Some(b.clone()),
        _ => None,
    });
    let restarted = restarted.unwrap_or_else(|| panic!("{outs:?} {:?}", first.dialog_error()));
    assert_eq!(restarted.engine.me().root_id, root, "restoring the phrase keeps the identity");
    assert!(restarted.generation > booted.generation, "a new engine");
    assert!(!first.is_open());
    // The app checks for first run again on the new engine; a restored identity must not reopen the screen.
    let mut queue = VecDeque::from([first.update(first_run::Msg::Check, &real(&restarted.engine))]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(RtAction::Output(msg)) = stream.next().await {
            step(&mut first, msg, &mut outs, &mut queue);
        }
    }
    assert!(!first.is_open(), "the first-run screen stays closed after a restore");
    services.shutdown().await;

    let mut g = Gate::unlock(dir.clone());
    assert_eq!(g.screen(), &Screen::Unlock { creating: false, copying: false });
    run_gate(&mut g, gate::Msg::Pass("wrong passphrase".into())).await;
    let outs = run_gate(&mut g, gate::Msg::Submit).await;
    assert!(outs.is_empty());
    assert_eq!(g.error(), Some("That passphrase is wrong."));
    assert!(!g.busy());

    run_gate(&mut g, gate::Msg::Pass("correct horse battery".into())).await;
    let outs = run_gate(&mut g, gate::Msg::Submit).await;
    match outs.as_slice() {
        [gate::Out::Booted(b)] => {
            assert_eq!(b.engine.me().root_id, root, "the same identity opens");
            b.services.as_ref().unwrap().shutdown().await;
        }
        other => panic!("{other:?} {:?}", g.error()),
    }
    std::fs::remove_dir_all(&dir).ok();
}

// ---- First run ----

const ROUTE: Route = Route::Home;

fn cx(engine: &Engine) -> Cx<'_> {
    Cx { engine, services: None, route: &ROUTE }
}

async fn act(s: &mut first_run::State, engine: &Engine, msg: first_run::Msg) -> Vec<first_run::Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([s.update(msg, &cx(engine))]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let RtAction::Output(msg) = action {
                if let first_run::Msg::Out(out) = &msg {
                    outs.push(out.clone());
                }
                queue.push_back(s.update(msg, &cx(engine)));
            }
        }
    }
    outs
}

#[test]
fn a_chosen_picture_is_cropped_square_and_small_enough() {
    let mut png = Vec::new();
    image::RgbaImage::from_fn(900, 300, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let out = first_run::avatar_bytes(&png).expect("an avatar");
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!((img.width(), img.height()), (256, 256));
    assert!(out.len() <= dissent_ui_model::crop::AVATAR_MAX_BYTES);
    assert!(first_run::avatar_bytes(b"not a picture").is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn onboarding_first_run_opens_for_a_new_identity_and_continue_saves_the_name_and_closes() {
    let (engine, _rx, dir) = testing::engine("first-run").await;
    assert!(engine.me().first_run);
    let mut s = first_run::State::with_picker(fake::cancel);
    act(&mut s, &engine, first_run::Msg::Check).await;
    assert!(s.is_open(), "E26 the first-run screen opens");
    assert!(s.error().is_some(), "no services in this test, so no phrase: said, not hidden");

    let mut ui = iced_test::simulator(s.view(&cx(&engine)));
    assert!(ui.find("You are your key, not an account.").is_ok());
    // The name has room to type in, even at the simulator's 1024 px: not squeezed beside the avatar and the button.
    let input = ui.find(iced::widget::Id::new(first_run::NAME_ID)).expect("the name input").bounds();
    let help = ui.find("Names can repeat. The tag after the dot comes from your key, so people can tell you apart.").expect("help").bounds();
    assert!(input.width >= 300.0, "the name input is {} px wide", input.width);
    assert!(help.y > input.y + input.height, "the help text sits under the name, not beside it");
    ui.click("Continue").ok();
    assert!(ui.into_messages().next().is_none(), "Continue waits for the checkbox");

    act(&mut s, &engine, first_run::Msg::Name("Grace".into())).await;
    act(&mut s, &engine, first_run::Msg::Saved(true)).await;
    act(&mut s, &engine, first_run::Msg::Continue { guardians: false }).await;
    assert!(!s.is_open(), "the screen closes");
    let me = engine.me();
    assert!(!me.first_run, "the engine cleared the flag");
    assert_eq!(me.display_name, "Grace");

    let mut again = first_run::State::with_picker(fake::cancel);
    act(&mut again, &engine, first_run::Msg::Check).await;
    assert!(!again.is_open(), "it does not show again");

    // The picture: a fake pick of a real file reaches set_avatar.
    let file = dir.join("me.png");
    image::RgbaImage::from_pixel(40, 40, image::Rgba([1, 2, 3, 255])).save(&file).unwrap();
    act(&mut again, &engine, first_run::Msg::PicturePicked(Some(vec![file]))).await;
    assert!(engine.me().avatar.is_some(), "the picture was set");
    engine.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn onboarding_restore_without_services_reports_and_keeps_the_dialog() {
    let (engine, _rx, _dir) = testing::engine("first-run-restore").await;
    let mut s = first_run::State::with_picker(fake::cancel);
    act(&mut s, &engine, first_run::Msg::Check).await;
    act(&mut s, &engine, first_run::Msg::OpenRestore).await;
    act(&mut s, &engine, first_run::Msg::RestoreEdit(iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste("abandon ".repeat(24).into())))).await;
    let outs = act(&mut s, &engine, first_run::Msg::Restore).await;
    assert!(outs.is_empty());
    assert!(s.dialog_error().is_some(), "the failure shows in the dialog");
    assert!(s.is_open());
    engine.shutdown().await.expect("shutdown");
}
