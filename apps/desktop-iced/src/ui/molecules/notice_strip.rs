//! Molecule: a one-line state strip with a mark, a strong title, a muted detail and actions at the right (a call's
//! "Ana left the call · ends in 2:41", the "Call ended · Lasted 12:04" strip over a conversation). Calmer than a
//! [`super::callout`]: it reports where something stands, it does not warn about a choice.

use iced::widget::text::Wrapping;
use iced::widget::{column, container, Row};
use iced::{Alignment, Element, Length};

use crate::ui::atoms::{label, surface, Scale, Surface, Tone, Typeset, Weight};
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::tokens::{ICON, S2, S3, S4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    /// A plain state: the accent mark.
    Info,
    /// Something went wrong on its own (a dropped call): the warning mark.
    Warn,
    /// A quiet end: a muted mark.
    Quiet,
}

/// The strip on the band surface. `detail` goes after the title on the same line when there is room.
pub fn notice_strip<'a, M: 'a>(icons: &Icons, icon: Icon, tone: NoticeTone, title: &str, detail: Option<&str>, actions: Vec<Element<'a, M>>) -> Element<'a, M> {
    let mark = move |p: &Palette| match tone {
        NoticeTone::Info => p.accent_text,
        NoticeTone::Warn => p.warn,
        NoticeTone::Quiet => p.muted,
    };
    let mut words = column![label(title.to_owned(), Scale::Ui).weight(Weight::Semibold).tone(Tone::Strong).wrapping(Wrapping::WordOrGlyph)].spacing(2).width(Length::Fill);
    if let Some(d) = detail.filter(|d| !d.is_empty()) {
        words = words.push(label(d.to_owned(), Scale::Caption).tone(Tone::Muted));
    }
    let line = Row::new()
        .push(container(icons.themed(icon, ICON, mark)).center_y(Length::Shrink))
        .push(words)
        .extend(actions)
        .spacing(S3)
        .align_y(Alignment::Center);
    surface(line, Surface::Band).padding([S2 + 2.0, S4]).width(Length::Fill).into()
}
