//! Molecule: a bullet list (`<ul>` in the release notes, the disclaimer's summary): each item after a 5 px dot in a
//! 20 px gutter.

use iced::widget::{container, row, Column};
use iced::{Color, Element, Length, Padding};

use crate::ui::atoms::dot;
use crate::ui::palette::Palette;

/// How a [`bullet_list_with`] looks: the dot's colour, how far it sits from the gutter's left edge, and the gap
/// between items.
#[derive(Clone, Copy)]
pub struct Bullets {
    pub color: fn(&Palette) -> Color,
    pub inset: f32,
    pub gap: f32,
}

impl Default for Bullets {
    /// The release notes: a strong dot 7 px in, items 2 px apart.
    fn default() -> Self {
        Self { color: |p| p.text_strong, inset: 7.0, gap: 2.0 }
    }
}

/// `items` one under another, 2 px apart; each dot (strong text colour) is centred on the item's first line,
/// `line_px` tall.
pub fn bullet_list<'a, M: 'a>(items: Vec<Element<'a, M>>, line_px: f32) -> Element<'a, M> {
    bullet_list_with(items, line_px, Bullets::default())
}

/// [`bullet_list`] in another look (the disclaimer: body-coloured dots 6 px in, 4 px apart).
pub fn bullet_list_with<'a, M: 'a>(items: Vec<Element<'a, M>>, line_px: f32, look: Bullets) -> Element<'a, M> {
    Column::with_children(items.into_iter().map(|item| {
        let mark = container(dot(5.0, look.color)).center_y(line_px).width(20).padding(Padding { left: look.inset, ..Padding::ZERO });
        row![mark, container(item).width(Length::Fill)].into()
    }))
    .spacing(look.gap)
    .into()
}
