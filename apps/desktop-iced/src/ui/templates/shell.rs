//! Template: the app shell's skeleton: rail | sidebar | main pane | optional right column, with the floating user
//! panel over the bottom left. No content of its own: `views::shell` fills it.

use iced::widget::{container, row, stack};
use iced::{Element, Length};

pub fn app_shell<'a, M: 'a>(rail: Element<'a, M>, sidebar: Element<'a, M>, pane: Element<'a, M>, right: Option<Element<'a, M>>, floating: Element<'a, M>) -> Element<'a, M> {
    let mut frame = row![rail, sidebar, container(pane).width(Length::Fill).height(Length::Fill)];
    if let Some(r) = right {
        frame = frame.push(r);
    }
    stack![frame.height(Length::Fill), floating].into()
}
