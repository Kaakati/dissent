//! Polls in the chat, as Discord has them: the composer's "+" menu opens Create a Poll (a question, two to ten answers,
//! a duration and "Allow Multiple Answers"), and a poll message shows as a card in the timeline. On the card the user
//! picks answers and presses Vote; after voting, when the poll has closed, or when the author asks for "Show results",
//! the rows show their shares. While it is open a voter can "Remove vote" and the author can "End Poll". The rules and
//! the wording are in `dissent_ui_model::polls`; the engine checks and tallies the votes (`dissent_core::polls`).

use std::collections::{HashMap, HashSet};

use dissent_core::{PollDraft, PollView};
use dissent_ui_model::polls::{self, Duration};
use iced::widget::{column, container, row};
use iced::{Alignment, Element, Length, Task};

use super::item::Item;
use super::target::Target;
use super::{Msg, State};
use crate::ui::atoms::{btn, btn_icon, btn_sm, field_checkbox, icon_button, input, label, select, ButtonKind, Scale, Tone, Typeset, Weight};
use crate::ui::organisms::{self, poll_card, Layer, PollCard, PollRow};
use crate::ui::{Icon, Kit};

/// What the Create a Poll dialog holds while it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub question: String,
    pub answers: Vec<String>,
    pub duration: Duration,
    pub multi: bool,
    /// Post was pressed and the engine has not answered yet.
    pub busy: bool,
    pub error: Option<String>,
}

impl Default for Form {
    fn default() -> Self {
        Self { question: String::new(), answers: vec![String::new(); polls::MIN_ANSWERS], duration: Duration::default(), multi: false, busy: false, error: None }
    }
}

impl Form {
    /// True when Post is enabled.
    pub fn can_post(&self) -> bool {
        !self.busy && polls::can_post(&self.question, &self.answers)
    }

    /// What the engine is asked to send.
    pub fn draft(&self) -> PollDraft {
        PollDraft {
            question: self.question.trim().to_string(),
            answers: polls::filled_answers(&self.answers),
            multi: self.multi,
            duration_ms: self.duration.ms(),
        }
    }
}

/// The card state of the polls in view: answers picked before Vote, whose results the author opened, votes in flight.
#[derive(Debug, Default)]
pub struct Cards {
    picks: HashMap<String, Vec<u8>>,
    results: HashSet<String>,
    busy: HashSet<String>,
}

impl Cards {
    /// The answers picked on poll `id` and not sent yet.
    pub fn picks(&self, id: &str) -> &[u8] {
        self.picks.get(id).map_or(&[], Vec::as_slice)
    }

    /// Picks or unpicks the answer at `at` of poll `id`: a single-answer poll keeps only the newest pick.
    pub fn pick(&mut self, id: &str, at: u8, multi: bool) {
        let next = polls::toggle(self.picks(id), at, multi);
        self.picks.insert(id.to_string(), next);
    }
}

#[derive(Clone, Debug)]
pub enum PollMsg {
    /// The "+" menu's Create Poll.
    Open,
    Cancel,
    Question(String),
    Answer(usize, String),
    AddAnswer,
    RemoveAnswer(usize),
    Duration(Duration),
    Multi(bool),
    Post,
    Posted(Target, Result<String, String>),
    /// A row of poll `id` pressed while choosing: the answer at the position.
    Pick(String, u8),
    Vote(String),
    RemoveVote(String),
    End(String),
    /// The author's "Show results" (`true`) or "Back to voting".
    ShowResults(String, bool),
    Voted(String, Result<(), String>),
}

impl From<PollMsg> for Msg {
    fn from(m: PollMsg) -> Self {
        Msg::Poll(m)
    }
}

impl State {
    pub(super) fn update_poll(&mut self, msg: PollMsg, cx: &super::Cx) -> Task<Msg> {
        match msg {
            PollMsg::Open => {
                self.menu = None;
                self.poll_form = Some(Form::default());
                Task::none()
            }
            PollMsg::Cancel => {
                self.poll_form = None;
                Task::none()
            }
            PollMsg::Question(q) => {
                if let Some(f) = &mut self.poll_form {
                    f.question = polls::clip(&q, polls::QUESTION_MAX);
                }
                Task::none()
            }
            PollMsg::Answer(i, a) => {
                if let Some(slot) = self.poll_form.as_mut().and_then(|f| f.answers.get_mut(i)) {
                    *slot = polls::clip(&a, polls::ANSWER_MAX);
                }
                Task::none()
            }
            PollMsg::AddAnswer => {
                if let Some(f) = self.poll_form.as_mut().filter(|f| polls::can_add_answer(f.answers.len())) {
                    f.answers.push(String::new());
                }
                Task::none()
            }
            PollMsg::RemoveAnswer(i) => {
                if let Some(f) = self.poll_form.as_mut().filter(|f| polls::can_remove_answer(f.answers.len()) && i < f.answers.len()) {
                    f.answers.remove(i);
                }
                Task::none()
            }
            PollMsg::Duration(d) => {
                if let Some(f) = &mut self.poll_form {
                    f.duration = d;
                }
                Task::none()
            }
            PollMsg::Multi(on) => {
                if let Some(f) = &mut self.poll_form {
                    f.multi = on;
                }
                Task::none()
            }
            PollMsg::Post => {
                let (Some(target), Some(f)) = (self.open.clone(), self.poll_form.as_mut()) else { return Task::none() };
                if !f.can_post() {
                    return Task::none();
                }
                f.busy = true;
                f.error = None;
                let draft = f.draft();
                let engine = cx.engine.clone();
                let t = target.clone();
                Task::perform(async move { t.send_poll(engine, draft).await }, move |r| Msg::Poll(PollMsg::Posted(target.clone(), r)))
            }
            PollMsg::Posted(_, Ok(_)) => {
                self.poll_form = None;
                self.reread(cx)
            }
            PollMsg::Posted(_, Err(e)) => {
                if let Some(f) = &mut self.poll_form {
                    f.busy = false;
                    f.error = Some(e);
                }
                Task::none()
            }
            PollMsg::Pick(id, at) => {
                let multi = self.find(&id).and_then(|m| m.poll.as_ref()).is_some_and(|p| p.multi);
                self.poll_cards.pick(&id, at, multi);
                Task::none()
            }
            PollMsg::Vote(id) => {
                let choices = self.poll_cards.picks(&id).to_vec();
                if choices.is_empty() {
                    return Task::none();
                }
                self.send_vote(id, choices, cx)
            }
            PollMsg::RemoveVote(id) => self.send_vote(id, Vec::new(), cx),
            PollMsg::End(id) => {
                let Some(target) = self.open.clone() else { return Task::none() };
                self.poll_cards.busy.insert(id.clone());
                let engine = cx.engine.clone();
                Task::perform(async move { target.end_poll(engine, id.clone()).await.map(|()| id) }, |r| match r {
                    Ok(id) => Msg::Poll(PollMsg::Voted(id, Ok(()))),
                    Err(e) => Msg::Done(Err(e)),
                })
            }
            PollMsg::ShowResults(id, on) => {
                if on {
                    self.poll_cards.results.insert(id);
                } else {
                    self.poll_cards.results.remove(&id);
                }
                Task::none()
            }
            PollMsg::Voted(id, result) => {
                self.poll_cards.busy.remove(&id);
                match result {
                    Ok(()) => {
                        self.poll_cards.picks.remove(&id);
                    }
                    Err(e) => self.error = Some(e),
                }
                self.reread(cx)
            }
        }
    }

    fn send_vote(&mut self, id: String, choices: Vec<u8>, cx: &super::Cx) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        self.poll_cards.busy.insert(id.clone());
        let engine = cx.engine.clone();
        let mid = id.clone();
        Task::perform(async move { target.vote_poll(engine, mid, choices).await }, move |r| Msg::Poll(PollMsg::Voted(id.clone(), r)))
    }

    /// The Create a Poll dialog, while it is open.
    pub(super) fn poll_layer(&self, kit: &Kit) -> Option<Layer<'_, Msg>> {
        let f = self.poll_form.as_ref()?;
        Some(Layer::new(form_view(f, kit), Some(Msg::Poll(PollMsg::Cancel))))
    }
}

/// `QUESTION` and `ANSWERS`: the dialog's small section titles.
fn overline<'a>(text: &'a str) -> Element<'a, Msg> {
    label(text, Scale::Sm).weight(Weight::Semibold).tone(Tone::Muted).into()
}

/// The Create a Poll dialog.
pub fn form_view<'a>(f: &'a Form, kit: &Kit) -> Element<'a, Msg> {
    let question = column![
        overline("QUESTION"),
        input("What question do you want to ask?", &f.question).on_input(|s| PollMsg::Question(s).into()).padding([10.0, 12.0]),
        container(label(polls::counter(&f.question, polls::QUESTION_MAX), Scale::Meta).tone(Tone::Faint)).align_right(Length::Fill),
    ]
    .spacing(6);
    let removable = polls::can_remove_answer(f.answers.len());
    let mut answers = column![overline("ANSWERS")].spacing(8);
    for (i, a) in f.answers.iter().enumerate() {
        let trash = icon_button(&kit.icons, Icon::Trash2, removable.then_some(Msg::Poll(PollMsg::RemoveAnswer(i))), ButtonKind::Icon);
        answers = answers.push(
            row![input("Type your answer", a).on_input(move |s| PollMsg::Answer(i, s).into()).padding([10.0, 12.0]).width(Length::Fill), trash]
                .spacing(8)
                .align_y(Alignment::Center),
        );
    }
    if polls::can_add_answer(f.answers.len()) {
        answers = answers.push(btn_icon(&kit.icons, Icon::Plus, "Add another answer", Some(Msg::Poll(PollMsg::AddAnswer)), ButtonKind::Ghost));
    }
    let duration = column![overline("DURATION"), select(&Duration::ALL[..], Some(f.duration), |d| PollMsg::Duration(d).into()).width(Length::Fixed(200.0))].spacing(6);
    let multi = field_checkbox(f.multi).label("Allow Multiple Answers").on_toggle(|on| PollMsg::Multi(on).into());
    let mut d = organisms::dialog("Create a Poll").close(&kit.icons, Msg::Poll(PollMsg::Cancel)).wide().push(question).push(answers).push(duration).push(multi);
    if let Some(e) = &f.error {
        d = d.push(label(e.as_str(), Scale::Sm).tone(Tone::Danger));
    }
    d.action(btn("Cancel", Some(Msg::Poll(PollMsg::Cancel)), ButtonKind::Outline))
        .action(btn(if f.busy { "Posting…" } else { "Post" }, f.can_post().then_some(Msg::Poll(PollMsg::Post)), ButtonKind::Primary))
        .into()
}

/// What a card shows now: results or choices.
fn shows_results(poll: &PollView, cards: &Cards, id: &str, now_ms: u64) -> bool {
    poll.voted() || poll.closed(now_ms) || cards.results.contains(id)
}

/// The poll card of message `m`, for the user `me`, at `now_ms`.
pub fn card<'a>(m: &'a Item, poll: &'a PollView, cards: &'a Cards, me: &str, now_ms: u64, kit: &Kit) -> Element<'a, Msg> {
    let id = m.id.as_str();
    let closed = poll.closed(now_ms);
    let results = shows_results(poll, cards, id, now_ms);
    let picks = cards.picks(id);
    let busy = cards.busy.contains(id) || m.id.starts_with("local-");
    let rows = poll
        .answers
        .iter()
        .enumerate()
        .map(|(at, a)| PollRow {
            text: a.text.as_str(),
            picked: if results { a.mine } else { picks.contains(&(at as u8)) },
            votes: a.votes,
            percent: polls::percent(a.votes, poll.voters),
            voters: polls::voters_line(&a.names, a.votes),
            on_press: (!results && !busy).then(|| Msg::Poll(PollMsg::Pick(m.id.clone(), at as u8))),
        })
        .collect();
    let mut actions: Vec<Element<'a, Msg>> = Vec::new();
    let author = m.author == me;
    if !closed {
        if author {
            actions.push(btn_sm("End Poll", (!busy).then(|| Msg::Poll(PollMsg::End(m.id.clone()))), ButtonKind::Ghost).into());
        }
        if poll.voted() {
            actions.push(btn_sm("Remove vote", (!busy).then(|| Msg::Poll(PollMsg::RemoveVote(m.id.clone()))), ButtonKind::Ghost).into());
        } else if results {
            actions.push(btn_sm("Back to voting", Some(Msg::Poll(PollMsg::ShowResults(m.id.clone(), false))), ButtonKind::Ghost).into());
        } else {
            actions.push(btn_sm("Show results", Some(Msg::Poll(PollMsg::ShowResults(m.id.clone(), true))), ButtonKind::Ghost).into());
            actions.push(btn_sm("Vote", (!picks.is_empty() && !busy).then(|| Msg::Poll(PollMsg::Vote(m.id.clone()))), ButtonKind::Primary).into());
        }
    }
    let card = PollCard {
        question: poll.question.as_str(),
        prompt: polls::prompt(poll.multi),
        multi: poll.multi,
        results,
        rows,
        footer: polls::footer(poll.voters, poll.closes_ms(), now_ms),
        actions,
    };
    poll_card(card, &kit.icons)
}
