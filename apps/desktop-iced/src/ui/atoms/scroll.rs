//! Atom: the scroll area with the kit's thin bar.

use iced::widget::{scrollable, Scrollable};
use iced::Element;

use crate::ui::style;

/// A vertical scrollable with the thin rail-coloured bar.
pub fn scroll<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Scrollable<'a, M> {
    scrollable(content).direction(style::scroll::thin()).style(style::scroll::default)
}

/// A horizontal scrollable with a `bar` px bar in the kit's look (the composer's row of staged files).
pub fn scroll_x<'a, M: 'a>(content: impl Into<Element<'a, M>>, bar: f32) -> Scrollable<'a, M> {
    use iced::widget::scrollable::{Direction, Scrollbar};
    scrollable(content).direction(Direction::Horizontal(Scrollbar::new().width(bar).scroller_width(bar))).style(style::scroll::default)
}
