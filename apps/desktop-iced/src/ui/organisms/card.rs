//! Organism: the bordered panel lists and notes sit on (`rounded-lg border border-border bg-panel`).

use iced::widget::{container, Container};
use iced::{Element, Length};

use crate::ui::style;
use crate::ui::tokens::S4;

/// `content` on the panel surface with a 1 px border, 8 px corners and 16 px padding, as wide as its column. Returns
/// the container so a caller can change the padding.
pub fn card<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Container<'a, M> {
    container(content).padding(S4).width(Length::Fill).style(style::container::card)
}
