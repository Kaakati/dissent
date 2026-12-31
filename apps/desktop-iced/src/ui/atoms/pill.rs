//! Atom: a count or label pill (`Badge`).

use iced::widget::{container, row, text};
use iced::{Alignment, Element};

use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_META, FS_TINY, R1, R3, S1, S2};

/// The pill kinds: count, accent, neutral and the tinted status labels.
pub use crate::ui::style::container::Pill;

/// A pill 16 px high (`h-4 min-w-4 rounded-full px-1 text-tiny font-bold`): one character sits in a 16 px circle,
/// longer labels get 4 px sides.
pub fn pill<'a, M: 'a>(label: impl text::IntoFragment<'a>, kind: Pill) -> Element<'a, M> {
    let label = label.into_fragment();
    let short = label.chars().count() <= 1;
    let c = container(text(label).size(FS_TINY).font(fonts::BOLD).line_height(text::LineHeight::Absolute(16.into())).center())
        .height(16)
        .center_y(16)
        .style(style::container::pill_of(kind));
    if short { c.center_x(16) } else { c.padding([0.0, 4.0]) }.into()
}

/// The heights of a [`tag`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagSize {
    /// As tall as its text, 2 by 10 px padding (a guardian's answer).
    Sm,
    /// 22 px, 8 px sides (`.pill`: "End-to-end encrypted" in a call header).
    Md,
    /// 26 px, 10 px sides, a 6 px gap after the mark (the ringing dialog's facts).
    Lg,
}

/// A status pill: an optional mark (an icon or a dot) and an 11 px semibold label in the `kind`'s colours, fully
/// rounded. The label takes the kind's text colour; give the mark the same.
pub fn tag<'a, M: 'a>(mark: Option<Element<'a, M>>, label: impl text::IntoFragment<'a>, kind: Pill, size: TagSize) -> Element<'a, M> {
    let gap = if size == TagSize::Lg { 6.0 } else { S1 };
    let mut r = row![].spacing(gap).align_y(Alignment::Center);
    if let Some(m) = mark {
        r = r.push(m);
    }
    r = r.push(text(label).size(FS_META).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None));
    let c = container(r).style(style::container::pill_of(kind));
    match size {
        TagSize::Sm => c.padding([2.0, 10.0]),
        TagSize::Md => c.padding([0.0, S2]).height(22).center_y(22),
        TagSize::Lg => c.height(26).center_y(26).padding([0.0, 10.0]),
    }
    .into()
}

/// The looks of a [`badge`] over a video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// A name or state over a tile (`bg-black/55`, 4 by 10 px, 6 px corners).
    Overlay,
    /// The caption over a camera preview (`bg-black/60`, 4 by 8 px, 4 px corners).
    Caption,
}

/// `content` (text and white glyphs) on a dark label over a video; its text is white.
pub fn badge<'a, M: 'a>(content: impl Into<Element<'a, M>>, look: Badge) -> Element<'a, M> {
    match look {
        Badge::Overlay => container(content).padding([4.0, 10.0]).style(style::container::overlay(false, R3)),
        Badge::Caption => container(content).padding([4.0, S2]).style(style::container::overlay(true, R1)),
    }
    .into()
}

/// The red "LIVE" label of someone streaming their screen: 11 px bold white on danger, 4 px corners.
pub fn live_badge<'a, M: 'a>() -> Element<'a, M> {
    container(text("LIVE").size(FS_META).font(fonts::BOLD)).padding([2.0, 6.0]).style(style::container::live).into()
}

/// A pill 18 px high (`ActiveBadge`, "2 active"): 6 px sides, a 10 px semibold label.
pub fn pill_tall<'a, M: 'a>(label: impl text::IntoFragment<'a>, kind: Pill) -> Element<'a, M> {
    container(text(label).size(FS_TINY).font(fonts::SEMIBOLD)).height(18).padding([0.0, 6.0]).align_y(iced::Alignment::Center).style(style::container::pill_of(kind)).into()
}
