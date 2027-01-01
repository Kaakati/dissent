//! Organism: a poll in the timeline, laid out like Discord's: the question, what kind of choice it asks, one row per
//! answer, and a footer with the vote count, the time left and the actions. While choosing, a row is a pressable box
//! with a radio (one answer) or a checkbox (several) on its right. With results, each row fills to its share, names
//! its votes and percentage, and marks the user's own choice. The caller says what each row and action sends.

use iced::widget::{column, container, row, stack, Space};
use iced::{border, Alignment, Element, Length, Padding};

use crate::ui::atoms::{button_with, label, tip, ButtonKind, Scale, TipPosition, Tone, Typeset, Weight};
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;

/// The card's widest, as Discord keeps a poll narrower than the message column.
pub const POLL_W: f32 = 480.0;
const ROW_H: f32 = 44.0;
const MARK: f32 = 20.0;

/// One answer as the card shows it.
pub struct PollRow<'a, M> {
    pub text: &'a str,
    /// Chosen in the card now (before Vote), or the user's standing vote.
    pub picked: bool,
    pub votes: usize,
    /// Share of the voters, in whole percent.
    pub percent: u32,
    /// Who chose it, for the tooltip over a result.
    pub voters: String,
    /// What pressing the row sends while choosing. `None` leaves it inert.
    pub on_press: Option<M>,
}

/// A whole poll card.
pub struct PollCard<'a, M> {
    pub question: &'a str,
    /// "Select one answer" or "Select one or more answers".
    pub prompt: &'a str,
    pub multi: bool,
    /// Show the bars and counts instead of the choices.
    pub results: bool,
    pub rows: Vec<PollRow<'a, M>>,
    /// "3 votes · 23h left".
    pub footer: String,
    /// The footer's buttons, in order (the main one last).
    pub actions: Vec<Element<'a, M>>,
}

/// The radio (round) or checkbox (square) at the end of a row while choosing: an empty ring, or filled with a tick.
fn mark<'a, M: 'a>(icons: &Icons, multi: bool, on: bool) -> Element<'a, M> {
    let radius = if multi { 4.0 } else { MARK / 2.0 };
    let inner: Element<'a, M> = if on {
        icons.themed(Icon::Check, 14.0, |p| p.on_accent).into()
    } else {
        Space::new().into()
    };
    container(inner)
        .center_x(MARK)
        .center_y(MARK)
        .style(move |t: &iced::Theme| {
            let p = Palette::of(t);
            iced::widget::container::Style {
                background: on.then_some(iced::Background::Color(p.accent)),
                border: border::rounded(radius).width(2).color(if on { p.accent } else { p.muted }),
                ..Default::default()
            }
        })
        .into()
}

/// The box a row sits in: the input fill with an edge, the accent edge and tint when picked.
fn row_box(picked: bool) -> impl Fn(&iced::Theme) -> iced::widget::container::Style {
    move |t: &iced::Theme| {
        let p = Palette::of(t);
        iced::widget::container::Style {
            background: Some(iced::Background::Color(if picked { p.accent_tint_soft } else { p.input })),
            border: border::rounded(8).width(1).color(if picked { p.accent } else { p.input_border }),
            ..Default::default()
        }
    }
}

fn choice<'a, M: Clone + 'a>(r: PollRow<'a, M>, multi: bool, icons: &Icons) -> Element<'a, M> {
    let line = row![
        label(r.text, Scale::Body).weight(Weight::Medium).tone(Tone::Strong).width(Length::Fill),
        mark(icons, multi, r.picked),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let boxed = container(line).padding(Padding { top: 0.0, right: 12.0, bottom: 0.0, left: 14.0 }).center_y(ROW_H).width(Length::Fill).style(row_box(r.picked));
    button_with(boxed, ButtonKind::Bare).padding(0).width(Length::Fill).on_press_maybe(r.on_press).into()
}

fn result<'a, M: Clone + 'a>(r: PollRow<'a, M>, icons: &Icons) -> Element<'a, M> {
    let mine = r.picked;
    let pct = r.percent.min(100) as u16;
    // The share fills the row from the left; the rest stays the row's own fill. The first layer of a stack sets its
    // size, so even an empty share fills the row.
    let fill: Element<'a, M> = if pct == 0 {
        Space::new().width(Length::Fill).height(Length::Fill).into()
    } else {
        row![
            container(Space::new()).width(Length::FillPortion(pct)).height(Length::Fill).style(move |t: &iced::Theme| {
                let p = Palette::of(t);
                iced::widget::container::Style {
                    background: Some(iced::Background::Color(if mine { p.accent_tint } else { p.selected })),
                    border: border::rounded(8),
                    ..Default::default()
                }
            }),
            Space::new().width(Length::FillPortion(100 - pct)),
        ]
        .height(Length::Fill)
        .into()
    };
    let mut text_row = row![].spacing(8).align_y(Alignment::Center);
    if mine {
        text_row = text_row.push(icons.themed(Icon::CircleCheck, 16.0, |p| p.accent));
    }
    text_row = text_row
        .push(label(r.text, Scale::Body).weight(Weight::Medium).tone(Tone::Strong).width(Length::Fill))
        .push(label(if r.votes == 1 { "1 vote".to_string() } else { format!("{} votes", r.votes) }, Scale::Sm).tone(Tone::Muted))
        .push(label(format!("{}%", r.percent), Scale::Ui).weight(Weight::Semibold).tone(Tone::Strong));
    let over = container(text_row).padding(Padding { top: 0.0, right: 14.0, bottom: 0.0, left: 14.0 }).center_y(ROW_H).width(Length::Fill);
    let body = container(stack![fill, over]).height(ROW_H).width(Length::Fill).clip(true).style(row_box(mine));
    tip(body, r.voters, TipPosition::Top)
}

/// The card, on the sidebar surface with an edge and 8 px corners, at most [`POLL_W`] wide.
pub fn poll_card<'a, M: Clone + 'a>(card: PollCard<'a, M>, icons: &Icons) -> Element<'a, M> {
    let mut col = column![
        label(card.question, Scale::Head).weight(Weight::Semibold).tone(Tone::Strong),
        label(card.prompt, Scale::Sm).tone(Tone::Muted),
    ]
    .spacing(4);
    let mut answers = column![].spacing(8);
    for r in card.rows {
        answers = answers.push(if card.results { result(r, icons) } else { choice(r, card.multi, icons) });
    }
    col = col.push(container(answers).padding(Padding { top: 8.0, ..Padding::ZERO }));
    let mut foot = row![label(card.footer, Scale::Sm).tone(Tone::Muted).width(Length::Fill)].spacing(8).align_y(Alignment::Center);
    for a in card.actions {
        foot = foot.push(a);
    }
    col = col.push(container(foot).padding(Padding { top: 8.0, ..Padding::ZERO }));
    container(col)
        .padding(16)
        .width(Length::Fill)
        .max_width(POLL_W)
        .style(|t: &iced::Theme| {
            let p = Palette::of(t);
            iced::widget::container::Style {
                background: Some(iced::Background::Color(p.sidebar)),
                border: border::rounded(8).width(1).color(p.border),
                ..Default::default()
            }
        })
        .into()
}
