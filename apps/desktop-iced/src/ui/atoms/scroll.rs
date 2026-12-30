//! Atom: the scroll area with the kit's thin bar.

use iced::widget::{scrollable, Scrollable};
use iced::Element;

use crate::ui::style;

/// A vertical scrollable with the thin rail-coloured bar.
pub fn scroll<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Scrollable<'a, M> {
    scrollable(content).direction(style::scroll::thin()).style(style::scroll::default)
}
