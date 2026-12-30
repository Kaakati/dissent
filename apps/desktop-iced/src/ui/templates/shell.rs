//! Template: the app shell's skeleton: rail | sidebar | main pane | optional right column, with the floating user
//! panel over the bottom left. The pane's header spans the main pane and the right column, and the right column
//! starts under the header's line (`ref-rm.png`). No content of its own: `views::shell` fills it.

use iced::widget::{column, container, row, stack, Space};
use iced::{Element, Length};

use crate::ui::atoms::separator;
use crate::ui::style;
use crate::ui::tokens::HEADER_H;

/// The open place's pane: its `header` (56 px with its line), when it draws one, over its `body`.
pub struct Pane<'a, M> {
    pub header: Option<Element<'a, M>>,
    pub body: Element<'a, M>,
}

impl<'a, M: 'a> Pane<'a, M> {
    /// A pane whose header (if any) is part of `body`, so a right column beside it keeps a blank top of its own.
    pub fn whole(body: impl Into<Element<'a, M>>) -> Self {
        Self { header: None, body: body.into() }
    }

    /// A pane with a header that spans it and the right column.
    pub fn headed(header: impl Into<Element<'a, M>>, body: impl Into<Element<'a, M>>) -> Self {
        Self { header: Some(header.into()), body: body.into() }
    }

    pub fn map<N: 'a>(self, f: impl Fn(M) -> N + Clone + 'a) -> Pane<'a, N>
    where
        M: 'a,
    {
        Pane { header: self.header.map(|h| h.map(f.clone())), body: self.body.map(f) }
    }

    /// The pane alone, its header over its body.
    pub fn into_element(self) -> Element<'a, M> {
        match self.header {
            Some(h) => column![h, self.body].width(Length::Fill).height(Length::Fill).into(),
            None => self.body,
        }
    }
}

pub fn app_shell<'a, M: 'a>(rail: Element<'a, M>, sidebar: Element<'a, M>, pane: Pane<'a, M>, right: Option<Element<'a, M>>, floating: Element<'a, M>) -> Element<'a, M> {
    let body = container(pane.body).width(Length::Fill).height(Length::Fill);
    // The header lies on the chat's colour across the pane and the right column.
    let header = pane.header.map(|h| container(h).width(Length::Fill).style(style::container::fill_of(|p| p.chat)));
    let main: Element<'a, M> = match (header, right) {
        (Some(header), Some(r)) => column![header, row![body, r].height(Length::Fill)].width(Length::Fill).height(Length::Fill).into(),
        (Some(header), None) => column![header, body].width(Length::Fill).height(Length::Fill).into(),
        // A pane that draws its header itself: the right column's blank top lines up with it.
        (None, Some(r)) => {
            let top = column![Space::new().height(HEADER_H - 1.0), separator(), r];
            row![body, container(top).height(Length::Fill).style(style::container::fill_of(|p| p.chat))].height(Length::Fill).into()
        }
        (None, None) => body.into(),
    };
    stack![row![rail, sidebar, main].height(Length::Fill), floating].into()
}
