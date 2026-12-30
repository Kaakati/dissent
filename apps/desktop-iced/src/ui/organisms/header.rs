//! Organism: the 56 px bar over a page (`.chat-header`): a title at the left, tools at the right, a 1 px line under it.

use iced::widget::{column, container, row};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::atoms::separator;
use crate::ui::tokens::{HEADER_H, S2, S4};

pub fn header_bar<'a, M: 'a>(title: Element<'a, M>, tools: Option<Element<'a, M>>) -> Element<'a, M> {
    header_bar_padded(title, tools, Padding { top: 0.0, right: S2, bottom: 0.0, left: S4 })
}

/// [`header_bar`] with other side padding: the sidebar's top (`HomeTop`, `ServerTop`) is 8 px in on both sides.
pub fn header_bar_padded<'a, M: 'a>(title: Element<'a, M>, tools: Option<Element<'a, M>>, padding: impl Into<Padding>) -> Element<'a, M> {
    let mut r = row![container(title).width(Length::Fill)].spacing(S2).align_y(Alignment::Center);
    if let Some(t) = tools {
        r = r.push(t);
    }
    let bar = container(r).padding(padding).height(HEADER_H - 1.0).center_y(HEADER_H - 1.0).width(Length::Fill);
    column![bar, separator()].into()
}
