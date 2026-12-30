//! Organism: the bordered panel lists and notes sit on (`rounded-lg border border-border bg-panel`).

use iced::widget::{column, container, text, Container};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::atoms::separator;
use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_SM, S2, S4};

/// `content` on the panel surface with a 1 px border, 8 px corners and 16 px padding, as wide as its column. Returns
/// the container so a caller can change the padding.
pub fn card<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Container<'a, M> {
    container(content).padding(S4).width(Length::Fill).style(style::container::card)
}

/// A card with a header row (`Card` in the right column: "Members — 4"): `title` in 13 px semibold on a 48 px row with
/// a line under it, then `body` taking the height left, then `foot` when there is one.
pub fn titled_card<'a, M: 'a>(title: String, body: Element<'a, M>, foot: Option<Element<'a, M>>) -> Element<'a, M> {
    let head = container(text(title).size(FS_SM).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None).style(style::text::strong))
        .height(47)
        .width(Length::Fill)
        .padding(Padding { left: S4, right: S2, ..Padding::ZERO })
        .align_y(Alignment::Center);
    let mut col = column![head, separator(), container(body).height(Length::Fill)];
    if let Some(f) = foot {
        col = col.push(f);
    }
    col.into()
}
