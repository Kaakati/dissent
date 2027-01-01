//! Screenshots and simulator tests of polls, with no engine: the Create a Poll dialog over the chat, and a poll card
//! open, voted and closed. PNGs go to `target/ui-shots/chat/`. Run the shots with
//! `cargo test -p dissent-desktop-iced --lib chat::poll_shots -- --ignored`.

use dissent_core::{PollAnswerView, PollView};

use super::item::Item;
use super::poll::{Form, PollMsg};
use super::shots::{channel, msg, out, shot, state, today, JONAS, MAYA, ME, OMAR};
use super::{Msg, State};
use crate::ui::{templates, Kit};

const HOUR_MS: u64 = 60 * 60 * 1000;

fn now() -> u64 {
    super::now_ms()
}

fn answer(text: &str, votes: usize, mine: bool, names: &[&str]) -> PollAnswerView {
    PollAnswerView { text: text.into(), votes, mine, names: names.iter().map(|n| n.to_string()).collect() }
}

fn lunch(mine: Option<usize>, ended: bool) -> PollView {
    let mut answers = vec![
        answer("Pizza", 1, false, &["Jonas"]),
        answer("Sushi", 2, false, &["Maya", "Omar"]),
        answer("Tacos", 0, false, &[]),
    ];
    if let Some(at) = mine {
        answers[at].votes += 1;
        answers[at].mine = true;
        answers[at].names.push("Sami".into());
    }
    let voters = answers.iter().map(|a| a.votes).sum();
    PollView {
        question: "Where should we get lunch on Friday?".into(),
        answers,
        multi: false,
        ends_ms: now() + 23 * HOUR_MS + 30 * 60_000,
        ended_ms: ended.then(|| now() - 60_000),
        voters,
    }
}

fn poll_msg(author: &str, name: &str, poll: PollView) -> Item {
    let mut m = msg("p", author, name, today(12, 4), &poll.question.clone());
    m.poll = Some(poll);
    m
}

fn chat(items: Vec<Item>) -> State {
    let before = msg("a", JONAS, "Jonas", today(12, 1), "Team lunch this Friday, let's pick a place.");
    let mut all = vec![before];
    all.extend(items);
    state(channel(), "general", all, true)
}

/// The pane with its layers over it, as the app hosts them, written to `target/ui-shots/chat/<name>.png`.
fn shot_with_layers(s: &State, name: &str) {
    let kit = Kit::default();
    let images = super::shots::avatar_cache();
    let chrome = super::Chrome { members_open: Some(true), calls: true, images: Some(&images), ..Default::default() };
    let settings = iced_test::core::Settings {
        fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: crate::ui::fonts::SANS,
        ..Default::default()
    };
    let base = super::view::pane(s, &kit, chrome);
    let mut ui = iced_test::Simulator::with_size(settings, (978.0, 870.0), templates::host(base, s.layers(&kit)));
    let snap = ui.snapshot(&kit.theme).expect("snapshot");
    let path = out(name);
    let stem = path.with_extension("");
    for renderer in ["", "-wgpu", "-tiny-skia"] {
        let _ = std::fs::remove_file(format!("{}{renderer}.png", stem.display()));
    }
    snap.matches_image(&path).expect("write");
}

#[test]
#[ignore = "writes screenshots"]
fn poll_create() {
    let mut s = chat(Vec::new());
    s.poll_form = Some(Form {
        question: "Where should we get lunch on Friday?".into(),
        answers: vec!["Pizza".into(), "Sushi".into(), String::new()],
        ..Form::default()
    });
    shot_with_layers(&s, "iced-poll-create");
}

#[test]
#[ignore = "writes screenshots"]
fn poll_open() {
    let mut s = chat(vec![poll_msg(MAYA, "Maya", lunch(None, false))]);
    s.poll_cards.pick("p", 1, false);
    shot(&s, "iced-poll-open");
}

#[test]
#[ignore = "writes screenshots"]
fn poll_voted() {
    let s = chat(vec![poll_msg(ME, "Sami", lunch(Some(1), false))]);
    shot(&s, "iced-poll-voted");
}

#[test]
#[ignore = "writes screenshots"]
fn poll_closed() {
    let s = chat(vec![poll_msg(OMAR, "Omar", lunch(None, true))]);
    shot(&s, "iced-poll-closed");
}

/// The messages a click on `label` sends, in a view of `s`.
fn clicks(s: &State, label: &str) -> Vec<Msg> {
    let kit = Kit::default();
    let mut ui = iced_test::simulator(templates::host(super::view::pane(s, &kit, Default::default()), s.layers(&kit)));
    ui.click(label).unwrap_or_else(|e| panic!("{label}: {e:?}"));
    ui.into_messages().collect()
}

fn polls_of(msgs: Vec<Msg>) -> Vec<PollMsg> {
    msgs.into_iter().filter_map(|m| if let Msg::Poll(p) = m { Some(p) } else { None }).collect()
}

#[test]
fn post_stays_off_until_a_question_and_two_answers() {
    let mut s = chat(Vec::new());
    s.poll_form = Some(Form::default());
    assert!(polls_of(clicks(&s, "Post")).is_empty(), "an empty form does not post");
    s.poll_form = Some(Form { question: "Lunch?".into(), answers: vec!["Pizza".into(), " ".into()], ..Form::default() });
    assert!(polls_of(clicks(&s, "Post")).is_empty(), "one answer is not enough");
    s.poll_form = Some(Form { question: "Lunch?".into(), answers: vec!["Pizza".into(), "Sushi".into()], ..Form::default() });
    assert!(matches!(polls_of(clicks(&s, "Post")).as_slice(), [PollMsg::Post]));
    let draft = s.poll_form.as_ref().unwrap().draft();
    assert_eq!((draft.answers.len(), draft.multi, draft.duration_ms), (2, false, 24 * HOUR_MS), "24 hours by default");
}

#[test]
fn the_dialog_adds_answers_up_to_ten_and_keeps_two_rows() {
    let mut s = chat(Vec::new());
    s.poll_form = Some(Form::default());
    assert!(matches!(polls_of(clicks(&s, "Add another answer")).as_slice(), [PollMsg::AddAnswer]));
    s.poll_form = Some(Form { answers: vec![String::new(); dissent_ui_model::polls::MAX_ANSWERS], ..Form::default() });
    let kit = Kit::default();
    let mut ui = iced_test::simulator(templates::host(super::view::pane(&s, &kit, Default::default()), s.layers(&kit)));
    assert!(ui.find("Add another answer").is_err(), "no row past ten");
    assert!(ui.find("Allow Multiple Answers").is_ok());
    assert!(ui.find("0 / 300").is_ok(), "the question's counter");
}

#[test]
fn the_plus_menu_offers_upload_and_create_poll() {
    let mut s = chat(Vec::new());
    let entries_have = |s: &State| {
        let kit = Kit::default();
        let mut ui = iced_test::simulator(super::view::pane(s, &kit, Default::default()));
        (ui.find("Upload a File").is_ok(), ui.find("Create Poll").is_ok())
    };
    assert_eq!(entries_have(&s), (false, false), "closed until pressed");
    s.open_composer_menu();
    assert_eq!(entries_have(&s), (true, true));
    // The row is picked through the menu, which hands back Create Poll's message.
    let picked: Vec<Msg> = clicks(&s, "Create Poll");
    let open = picked.into_iter().find_map(|m| match m {
        Msg::MenuNav(nav) => match s.menu.as_mut().expect("open").menu.update(nav) {
            crate::ui::Outcome::Pick(msg) => Some(msg),
            _ => None,
        },
        _ => None,
    });
    assert!(matches!(open, Some(Msg::Poll(PollMsg::Open))));
}

#[test]
fn a_row_picks_its_answer_and_vote_sends_the_picks() {
    let mut s = chat(vec![poll_msg(MAYA, "Maya", lunch(None, false))]);
    assert!(matches!(polls_of(clicks(&s, "Sushi")).as_slice(), [PollMsg::Pick(id, 1)] if id == "p"));
    assert!(polls_of(clicks(&s, "Vote")).is_empty(), "Vote is off until an answer is picked");
    s.poll_cards.pick("p", 1, false);
    assert!(matches!(polls_of(clicks(&s, "Vote")).as_slice(), [PollMsg::Vote(id)] if id == "p"));
    assert!(matches!(polls_of(clicks(&s, "Show results")).as_slice(), [PollMsg::ShowResults(id, true)] if id == "p"));
}

#[test]
fn a_voter_can_remove_the_vote_and_only_the_author_ends_the_poll() {
    let voted = chat(vec![poll_msg(MAYA, "Maya", lunch(Some(0), false))]);
    assert!(matches!(polls_of(clicks(&voted, "Remove vote")).as_slice(), [PollMsg::RemoveVote(_)]));
    let kit = Kit::default();
    let mut ui = iced_test::simulator(super::view::pane(&voted, &kit, Default::default()));
    assert!(ui.find("End Poll").is_err(), "not the author's");
    assert!(ui.find("4 votes \u{b7} 23h left").is_ok());
    let own = chat(vec![poll_msg(ME, "Sami", lunch(None, false))]);
    assert!(matches!(polls_of(clicks(&own, "End Poll")).as_slice(), [PollMsg::End(id)] if id == "p"));
}

#[test]
fn a_closed_poll_shows_results_and_no_actions() {
    let s = chat(vec![poll_msg(ME, "Sami", lunch(None, true))]);
    let kit = Kit::default();
    let mut ui = iced_test::simulator(super::view::pane(&s, &kit, Default::default()));
    assert!(ui.find("3 votes \u{b7} Poll closed").is_ok());
    assert!(ui.find("67%").is_ok(), "two of three chose Sushi");
    for gone in ["Vote", "End Poll", "Remove vote", "Show results"] {
        assert!(ui.find(gone).is_err(), "{gone} is gone once closed");
    }
}

#[test]
fn the_ui_limits_match_the_engine() {
    use dissent_core::polls as core;
    use dissent_ui_model::polls as ui;
    assert_eq!(ui::QUESTION_MAX, core::MAX_POLL_QUESTION_CHARS);
    assert_eq!(ui::ANSWER_MAX, core::MAX_POLL_ANSWER_CHARS);
    assert_eq!((ui::MIN_ANSWERS, ui::MAX_ANSWERS), (core::MIN_POLL_ANSWERS, core::MAX_POLL_ANSWERS));
    let all = ui::Duration::ALL;
    assert_eq!((all[0].ms(), all[all.len() - 1].ms()), (core::MIN_POLL_DURATION_MS, core::MAX_POLL_DURATION_MS));
}
