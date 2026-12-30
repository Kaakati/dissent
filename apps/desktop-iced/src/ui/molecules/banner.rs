//! Molecule: a one-line banner: a note on the left, actions on the right. [`BannerKind`] picks the look: Server
//! Settings' unsaved-changes bar on the menu surface (strong, or danger after a tried close), or the error strip over a
//! page (a small danger line, no surface, usually with a Dismiss button).

use iced::widget::{container, text, Row};
use iced::{Alignment, Element, Length};

use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_SM, FS_UI, S2, S3, S4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerKind {
    /// On the menu surface, the note strong (unsaved changes).
    Notice,
    /// On the menu surface, the note in the danger colour (unsaved changes after a tried close).
    Alert,
    /// No surface, a small note in the danger colour (an error over a page).
    Error,
}

pub fn banner<'a, M: 'a>(kind: BannerKind, note: impl text::IntoFragment<'a>, actions: Vec<Element<'a, M>>) -> Element<'a, M> {
    let note = match kind {
        BannerKind::Notice => text(note).size(FS_UI).font(fonts::MEDIUM).style(style::text::strong),
        BannerKind::Alert => text(note).size(FS_UI).font(fonts::MEDIUM).style(style::text::danger),
        BannerKind::Error => text(note).size(FS_SM).style(style::text::danger),
    };
    let line = Row::new().push(note.width(Length::Fill)).extend(actions).spacing(S3).align_y(Alignment::Center);
    let strip = container(line).padding([S2, S4]);
    match kind {
        BannerKind::Notice | BannerKind::Alert => strip.style(style::container::menu).into(),
        BannerKind::Error => strip.into(),
    }
}
