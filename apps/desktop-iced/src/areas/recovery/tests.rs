//! Tests of guardian recovery (the RC checks of the web UI's driver). The screens render in the simulator from a fixed
//! status; the flow runs on loopback engines, only through `scripts/fwtest.sh dissent-desktop-iced lib --ignored recovery::`.

use std::collections::VecDeque;
use std::sync::Arc;

use dissent_core::{Engine, RecoveryGuardian, RecoveryRequestView, RecoveryView};
use iced::futures::StreamExt;
use iced_runtime::Action;

use super::{Approve, Dialog, Msg, Out, Recover, State};
use crate::areas::Cx;
use crate::store::Route;
use crate::testing;
use crate::ui::{templates, Kit, Mode};

const ROUTE: Route = Route::Home;

fn cx(engine: &Engine) -> Cx<'_> {
    Cx { engine, services: None, route: &ROUTE }
}

/// Runs `msg` and everything the area does in response; returns what it asked of the app.
async fn act(state: &mut State, engine: &Engine, msg: Msg) -> Vec<Out> {
    let mut outs = Vec::new();
    let mut queue = VecDeque::from([state.update(msg, &cx(engine))]);
    while let Some(task) = queue.pop_front() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { continue };
        while let Some(action) = stream.next().await {
            if let Action::Output(msg) = action {
                if let Msg::Out(out) = &msg {
                    outs.push(out.clone());
                }
                queue.push_back(state.update(msg, &cx(engine)));
            }
        }
    }
    outs
}

/// The open dialog's messages after clicking `label` in it.
fn click(state: &State, kit: &Kit, label: &str) -> Vec<Msg> {
    let mut ui = iced_test::simulator(templates::host(iced::widget::Space::new(), state.layers(kit)));
    ui.click(label).unwrap_or_else(|e| panic!("{label:?}: {e:?}"));
    ui.into_messages().collect()
}

fn shows(state: &State, kit: &Kit, text: &str) -> bool {
    let mut ui = iced_test::simulator(templates::host(iced::widget::Space::new(), state.layers(kit)));
    ui.find(text).is_ok()
}

fn view(approvals: usize, threshold: Option<u8>, ready: bool, guardians: Vec<RecoveryGuardian>) -> RecoveryView {
    RecoveryView {
        old_root: "a".repeat(52),
        old_suffix: "aaaaaaaa".into(),
        request_link: "dissent://recover/abc?via=xyz".into(),
        code: "481 205 736".into(),
        threshold,
        set_known: threshold.is_some(),
        guardians,
        approvals,
        invites: 2,
        ready,
        requested_ms: 1,
    }
}

fn guardian(name: Option<&str>, state: &str) -> RecoveryGuardian {
    RecoveryGuardian { root_id: "g".repeat(52), suffix: "gggggggg".into(), display_name: name.map(Into::into), state: state.into() }
}

fn showing(r: Recover) -> State {
    let mut s = State::default();
    s.open(Dialog::Recover(r));
    s
}

#[test]
fn rc_the_progress_view_shows_the_link_the_code_and_each_answer() {
    let kit = Kit::new(Mode::Light);
    let v = view(1, Some(2), false, vec![guardian(Some("Gina"), "approved"), guardian(None, "declined")]);
    let s = showing(Recover { status: Some(Some(v)), ..Recover::default() });
    for line in [
        "Recover your account",
        "1. Send this link to each guardian",
        "2. Call them, and read out this code",
        "481 205 736",
        "Say the code out loud, on a call or face to face. Never send it with the link: hearing it from you is how a guardian knows it is really you.",
        "1 of 2 guardian approvals needed",
        "Gina",
        "Approved",
        "Guardian ·gggggggg",
        "Declined",
        "2 server invites came with the answers, to rejoin when you finish.",
    ] {
        assert!(shows(&s, &kit, line), "{line:?}");
    }
    assert!(click(&s, &kit, "Finish recovery").is_empty(), "Finish waits until enough guardians approved");
    assert!(matches!(&click(&s, &kit, "Copy")[..], [Msg::Copy { text, .. }] if text == "dissent://recover/abc?via=xyz"));
    assert!(matches!(&click(&s, &kit, "Cancel recovery")[..], [Msg::AskCancel]));

    let ready = showing(Recover { status: Some(Some(view(2, Some(2), true, Vec::new()))), ..Recover::default() });
    assert!(matches!(&click(&ready, &kit, "Finish recovery")[..], [Msg::Finish]));
    let unknown = showing(Recover { status: Some(Some(view(0, None, false, Vec::new()))), ..Recover::default() });
    assert!(shows(&unknown, &kit, "0 approvals so far. The guardian list arrives with the first approval."));
    assert!(shows(&unknown, &kit, "No answers yet. Each one shows up here as soon as a guardian approves or declines."));
}

#[test]
fn rc_the_start_form_needs_the_lost_account() {
    let kit = Kit::new(Mode::Dark);
    let empty = showing(Recover { status: Some(None), ..Recover::default() });
    assert!(shows(&empty, &kit, "The account you lost"));
    assert!(click(&empty, &kit, "Start recovery").is_empty());
    let filled = showing(Recover { status: Some(None), lost: "dissent://guardians/x".into(), ..Recover::default() });
    assert!(matches!(&click(&filled, &kit, "Start recovery")[..], [Msg::Start]));
}

fn request(listed: Option<bool>, moved: bool, changed: Option<u64>) -> Arc<RecoveryRequestView> {
    Arc::new(RecoveryRequestView {
        old_root: "a".repeat(52),
        old_suffix: "aaaaaaaa".into(),
        old_name: Some("Alice".into()),
        new_suffix: "nnnnnnnn".into(),
        listed,
        shared_servers: vec!["Rustaceans".into()],
        reachable: true,
        requested_ms: 1,
        key_changed_ms: changed,
        already_moved: moved,
    })
}

fn asking(r: Arc<RecoveryRequestView>, code: &str, heard: bool) -> State {
    let mut s = State::default();
    s.open(Dialog::Approve(Approve {
        link: "dissent://recover/abc".into(),
        request: Some(Ok(r)),
        code: code.into(),
        heard,
        invites: true,
        busy: false,
        error: None,
        result: None,
    }));
    s
}

#[test]
fn rc_a_guardian_approves_only_with_the_code_and_the_heard_it_tick() {
    let kit = Kit::new(Mode::Light);
    let s = asking(request(Some(true), false, None), "", false);
    for line in [
        "A friend asks you to approve a recovery",
        "·aaaaaaaa → new key ·nnnnnnnn",
        "You are one of their guardians.",
        "The code on their screen, as they read it to you",
        "I heard this code from Alice directly, by voice or in person",
        "Also send invites to the servers you share: Rustaceans",
        "If anything feels off, or you cannot reach them, decline. They can ask again.",
    ] {
        assert!(shows(&s, &kit, line), "{line:?}");
    }
    assert!(click(&s, &kit, "Approve").is_empty(), "no code yet");
    assert!(matches!(&click(&s, &kit, "Decline")[..], [Msg::Answer(false)]), "declining needs nothing");
    assert!(click(&asking(request(Some(true), false, None), "481 205 736", false), &kit, "Approve").is_empty(), "not heard yet");
    assert!(click(&asking(request(Some(true), false, None), "481 205", true), &kit, "Approve").is_empty(), "a short code");
    assert!(matches!(&click(&asking(request(Some(true), false, None), "481205736", true), &kit, "Approve")[..], [Msg::Answer(true)]));

    let moved = asking(request(Some(false), true, Some(1)), "", false);
    assert!(shows(&moved, &kit, "Alice's account already moved to another key. Someone may have recovered it already, maybe not them. Decline unless they tell you on a call that this new request is theirs."));
    assert!(shows(&moved, &kit, "You are not on their guardian list, so your approval will not count toward their recovery."));
    let unknown = asking(request(None, false, None), "", false);
    assert!(shows(&unknown, &kit, "This device does not hold their guardian list. Your approval counts only if they named you."));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn recovery_a_pasted_approval_readies_the_recovery_and_cancel_asks_first() {
    let kit = Kit::new(Mode::Dark);
    let (alice, _ra, _da) = testing::engine("rec-alice").await;
    let (gina, _rg, _dg) = testing::engine("rec-gina").await;
    let (fresh, _rf, _df) = testing::engine("rec-fresh").await;
    let gina_root = gina.me().root_id.parse().expect("root");
    alice.set_guardians(vec![gina_root], 1).await.expect("guardians");
    let share = alice.guardians().expect("view").share_link.expect("share link");

    // Not a recovery link: said, and nothing opens.
    let mut s = State::default();
    let outs = act(&mut s, &fresh, Msg::OpenLink("https://example.com".into())).await;
    assert_eq!(outs, vec![Out::Error(dissent_ui_model::recovery::NOT_A_RECOVERY_LINK.into())]);
    assert!(!s.is_open());

    // A guardians link with no recovery running: the start form, filled in.
    act(&mut s, &fresh, Msg::OpenLink(share.clone())).await;
    let Some(Dialog::Recover(r)) = s.dialog() else { panic!("the recovery dialog opens") };
    assert!(matches!(r.status, Some(None)) && r.lost == share, "{r:?}");
    act(&mut s, &fresh, Msg::Start).await;
    let Some(Dialog::Recover(Recover { status: Some(Some(v)), .. })) = s.dialog() else { panic!("the recovery started") };
    let (code, request_link) = (v.code.clone(), v.request_link.clone());
    assert!(shows(&s, &kit, "0 of 1 guardian approvals needed"));

    // Gina answers a link without the new device's address: a wrong code is refused, then the right one approves, and
    // the approval goes back by hand.
    let bare = request_link.split("?via=").next().unwrap().to_string();
    let mut g = State::default();
    act(&mut g, &gina, Msg::OpenLink(bare)).await;
    assert!(matches!(g.dialog(), Some(Dialog::Approve(Approve { request: Some(Ok(_)), .. }))), "the request was read");
    act(&mut g, &gina, Msg::Code("000 000 000".into())).await;
    act(&mut g, &gina, Msg::Heard(true)).await;
    act(&mut g, &gina, Msg::Answer(true)).await;
    let Some(Dialog::Approve(a)) = g.dialog() else { panic!("still asking") };
    assert!(a.error.as_deref().is_some_and(|e| e.contains("does not match")), "{:?}", a.error);
    act(&mut g, &gina, Msg::Code(code.clone())).await;
    act(&mut g, &gina, Msg::Answer(true)).await;
    let Some(Dialog::Approve(Approve { result: Some((true, answer)), .. })) = g.dialog() else { panic!("answered") };
    assert!(!answer.delivered);
    let approval = answer.approval_link.clone().expect("approval link");
    assert!(shows(&g, &kit, "Approval link"), "the link to send by hand shows");
    act(&mut g, &gina, Msg::Close).await;
    assert!(!g.is_open());

    // The new device pastes it: one of one, so Finish is open.
    act(&mut s, &fresh, Msg::Pasted(approval)).await;
    act(&mut s, &fresh, Msg::Add).await;
    let Some(Dialog::Recover(Recover { status: Some(Some(v)), .. })) = s.dialog() else { panic!("still recovering") };
    assert!(v.ready, "{v:?}");
    assert!(matches!(&click(&s, &kit, "Finish recovery")[..], [Msg::Finish]));

    // Cancel asks first; keeping it changes nothing, confirming goes back to the start form.
    act(&mut s, &fresh, Msg::AskCancel).await;
    assert!(shows(&s, &kit, "Approvals you collected stop counting. You can start again, but your guardians must approve the new request."));
    act(&mut s, &fresh, Msg::KeepRecovering).await;
    assert!(fresh.recovery().expect("status").is_some());
    act(&mut s, &fresh, Msg::AskCancel).await;
    act(&mut s, &fresh, Msg::CancelRecovery).await;
    assert!(fresh.recovery().expect("status").is_none(), "the recovery was cancelled");
    assert!(matches!(s.dialog(), Some(Dialog::Recover(Recover { status: Some(None), .. }))));

    for e in [alice, gina, fresh] {
        e.shutdown().await.expect("shutdown");
    }
}

/// Screenshots of the recovery dialogs for comparing with the web UI, in `target/ui-shots/dialogs/`:
/// `cargo test -p dissent-desktop-iced --lib recovery::tests::shots -- --ignored`.
#[test]
#[ignore = "writes screenshots"]
fn shots() {
    let kit = Kit::new(Mode::Dark);
    let shot = |s: &State, name: &str| {
        let settings = iced_test::core::Settings {
            fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
            default_font: crate::ui::fonts::SANS,
            ..Default::default()
        };
        let base = iced::widget::container(iced::widget::Space::new())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(|t: &iced::Theme| iced::widget::container::Style { background: Some(crate::ui::Palette::of(t).chat.into()), ..Default::default() });
        let mut ui = iced_test::Simulator::with_size(settings, (1600.0, 900.0), templates::host(base, s.layers(&kit)));
        let snap = ui.snapshot(&crate::ui::palette::theme(Mode::Dark)).expect("snapshot");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/dialogs");
        std::fs::create_dir_all(&dir).expect("shot dir");
        let _ = std::fs::remove_file(dir.join(format!("iced-{name}-wgpu.png")));
        snap.matches_image(dir.join(format!("iced-{name}.png"))).expect("write the snapshot");
    };
    shot(&showing(Recover { status: Some(None), ..Recover::default() }), "recover-start");
    let v = view(1, Some(2), false, vec![guardian(Some("Gina"), "approved"), guardian(None, "waiting")]);
    shot(&showing(Recover { status: Some(Some(v)), ..Recover::default() }), "recover-progress");
    shot(&asking(request(Some(true), false, None), "", false), "approve");
}
