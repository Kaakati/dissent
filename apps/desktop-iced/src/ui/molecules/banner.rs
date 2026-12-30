//! Molecule: a banner along a page's foot (Server Settings' unsaved changes): a note on the left, actions on the right,
//! on the menu surface.

use iced::widget::{container, Row, Space};
use iced::{Alignment, Element, Length};

use crate::ui::style;
use crate::ui::tokens::{S2, S3, S4};

pub fn banner<'a, M: 'a>(note: impl Into<Element<'a, M>>, actions: Vec<Element<'a, M>>) -> Element<'a, M> {
    let line = Row::new().push(note).push(Space::new().width(Length::Fill)).extend(actions).spacing(S3).align_y(Alignment::Center);
    container(line).padding([S2, S4]).style(style::container::menu).into()
}
