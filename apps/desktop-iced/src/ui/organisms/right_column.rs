//! Organism: the right column's frame.

use iced::widget::{column, container, Space};
use iced::{Element, Length, Padding};

use crate::ui::atoms::separator;
use crate::ui::palette::Palette;
use crate::ui::style;
use crate::ui::tokens::{HEADER_H, R2, S2};

/// A right column under the header (as `people::members::right_column` draws one): the header's height on the chat's
/// colour, a line, then `card` in a panel-coloured card 8 px in from the top, right and bottom. `width` is the
/// column's. For areas whose right column is not the member list (the call details, the transfers' storage).
pub fn right_column<'a, M: 'a>(card: Element<'a, M>, width: f32) -> Element<'a, M> {
    let top = container(Space::new()).width(Length::Fill).height(HEADER_H - 1.0);
    let framed = container(container(card).width(Length::Fill).height(Length::Fill).clip(true).style(|t: &iced::Theme| {
        // The card's panel and edge, keeping the column's text colour (not `style::container::card`, which sets one).
        let p = Palette::of(t);
        container::Style { background: Some(iced::Background::Color(p.panel)), border: iced::Border { color: p.border, width: 1.0, radius: R2.into() }, ..Default::default() }
    }))
        .width(width)
        .height(Length::Fill)
        .padding(Padding { top: S2, right: S2, bottom: S2, left: 0.0 });
    container(column![top, separator(), framed]).width(width).height(Length::Fill).style(|t: &iced::Theme| style::container::surface(Palette::of(t), Palette::of(t).chat)).into()
}
