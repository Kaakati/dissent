//! Atom: a selectable tile (the avatar decorations, the banner's Upload Image): `content` centred on the elevated
//! fill, a 2 px accent ring when chosen.

use iced::widget::{button, container, Button};
use iced::{Element, Length};

use crate::ui::style;

/// The caller sets the size and handler (`.width(80).height(80).on_press_maybe(..)`).
pub fn tile<'a, M: Clone + 'a>(content: impl Into<Element<'a, M>>, selected: bool) -> Button<'a, M> {
    button(container(content).center(Length::Fill)).padding(0).style(style::button::tile(selected))
}
