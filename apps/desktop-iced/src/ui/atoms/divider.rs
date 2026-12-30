//! Atom: the 1 px separator.

use iced::widget::rule;
use iced::Element;

use crate::ui::style;

/// A 1 px horizontal separator in the border colour.
pub fn separator<'a, M: 'a>() -> Element<'a, M> {
    rule::horizontal(1).style(style::rule::default).into()
}
