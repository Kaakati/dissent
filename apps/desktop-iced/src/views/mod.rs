pub mod menus;
pub mod parts;
pub mod shell;
pub mod snapshot;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod shots;

use iced::widget::{container, text};
use iced::{Element, Length, Theme};

use crate::app::Message;
use crate::ui::{style, Palette};

/// One line of text in the middle of the window: the boot and failure screens.
pub fn centered<'a>(line: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    container(text(line).style(style::text::muted))
        .center(Length::Fill)
        .style(|t: &Theme| style::container::surface(Palette::of(t), Palette::of(t).chat))
        .into()
}
