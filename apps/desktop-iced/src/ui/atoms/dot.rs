//! Atom: a filled circle in a palette colour (a status count's dot, a list marker).

use iced::widget::{container, Space};
use iced::{border, Background, Color, Element};

use crate::ui::palette::Palette;

/// A `px` circle filled with `color`'s role.
pub fn dot<'a, M: 'a>(px: f32, color: fn(&Palette) -> Color) -> Element<'a, M> {
    container(Space::new())
        .width(px)
        .height(px)
        .style(move |t| container::Style { background: Some(Background::Color(color(Palette::of(t)))), border: border::rounded(px / 2.0), ..Default::default() })
        .into()
}
