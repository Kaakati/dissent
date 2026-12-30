//! Organism: the right column's frame.

use iced::widget::container;
use iced::{Element, Length, Padding};

use crate::ui::palette::Palette;
use crate::ui::style;
use crate::ui::tokens::{R2, S2};

/// A right column under the header that spans it and the pane (the member list, the DM profile, the call details,
/// Friends' Active Now, the transfers' storage): `card` in a [`right_card`] on the chat's colour. `width` is the column's.
pub fn right_column<'a, M: 'a>(card: Element<'a, M>, width: f32) -> Element<'a, M> {
    container(right_card(card, width)).width(width).height(Length::Fill).style(style::container::fill_of(|p| p.chat)).into()
}

/// The right column's card alone (`RightPanel`), for a column whose frame is drawn elsewhere (the gallery):
/// `content` on the panel colour with a 1 px edge and 8 px corners, 8 px in from the top, right and bottom. `width` is
/// the column's, margins included.
pub fn right_card<'a, M: 'a>(content: Element<'a, M>, width: f32) -> Element<'a, M> {
    container(container(content).width(Length::Fill).height(Length::Fill).clip(true).style(|t: &iced::Theme| {
        // The card's panel and edge, keeping the column's text colour (not `style::container::card`, which sets one).
        let p = Palette::of(t);
        container::Style { background: Some(iced::Background::Color(p.panel)), border: iced::Border { color: p.border, width: 1.0, radius: R2.into() }, ..Default::default() }
    }))
    .width(width)
    .height(Length::Fill)
    .padding(Padding { top: S2, right: S2, bottom: S2, left: 0.0 })
    .into()
}
