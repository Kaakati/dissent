pub mod menus;
pub mod parts;
pub mod shell;
pub mod snapshot;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod shots;

use iced::widget::text::IntoFragment;
use iced::{Element, Length};

use crate::app::Message;
use crate::ui::atoms::{label, surface, Scale, Surface, Tone, Typeset};

/// One line of text in the middle of the window: the boot and failure screens.
pub fn centered<'a>(line: impl IntoFragment<'a>) -> Element<'a, Message> {
    surface(label(line, Scale::Body).tone(Tone::Muted), Surface::Fill(|p| p.chat)).center(Length::Fill).into()
}
