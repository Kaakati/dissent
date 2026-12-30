//! Molecule: a list row (a server member, a friend, a contact to pick, a quick-switcher result): a leading avatar or
//! mark, a body that takes the room left (a name, or a name over a line), then trailing items, 12 px apart, the whole
//! row pressable in a [`ButtonKind`] look.

use iced::widget::{button, column, container, Row};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::atoms::{button_with, ButtonKind};
use crate::ui::tokens::{S2, S3};

pub struct ListRow<'a, M> {
    lead: Element<'a, M>,
    body: Element<'a, M>,
    trail: Vec<Element<'a, M>>,
    kind: ButtonKind,
    msg: Option<M>,
    height: Option<f32>,
    padding: Padding,
    gap: f32,
}

impl<'a, M: Clone + 'a> ListRow<'a, M> {
    /// A row of `lead` and `body` in the `kind` look (usually [`ButtonKind::Item`] or [`ButtonKind::Row`]), 8 px in
    /// at the sides, as tall as its content.
    pub fn new(lead: impl Into<Element<'a, M>>, body: impl Into<Element<'a, M>>, kind: ButtonKind) -> Self {
        Self { lead: lead.into(), body: body.into(), trail: Vec::new(), kind, msg: None, height: None, padding: Padding::from([0.0, S2]), gap: S3 }
    }

    /// A body of two lines: `title` over `line`, `gap` px apart.
    pub fn two_line(title: impl Into<Element<'a, M>>, line: impl Into<Element<'a, M>>, gap: f32) -> Element<'a, M> {
        column![title.into(), line.into()].spacing(gap).into()
    }

    /// An item after the body (a mark, a count, an action).
    pub fn trail(mut self, item: impl Into<Element<'a, M>>) -> Self {
        self.trail.push(item.into());
        self
    }

    /// What a press sends; without one the row is not pressable (it keeps its look).
    pub fn on_press_maybe(mut self, msg: Option<M>) -> Self {
        self.msg = msg;
        self
    }

    pub fn on_press(self, msg: M) -> Self {
        self.on_press_maybe(Some(msg))
    }

    /// The content centred in `px` (the padding adds to it).
    pub fn height(mut self, px: f32) -> Self {
        self.height = Some(px);
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// The space between the lead, the body and the trailing items (12 px; 8 for a sidebar's icon rows).
    pub fn gap(mut self, px: f32) -> Self {
        self.gap = px;
        self
    }

    pub fn into_button(self) -> button::Button<'a, M> {
        let mut line = Row::new().push(self.lead).push(container(self.body).width(Length::Fill)).spacing(self.gap).align_y(Alignment::Center);
        for item in self.trail {
            line = line.push(item);
        }
        let mut content = container(line);
        if let Some(h) = self.height {
            content = content.center_y(h);
        }
        button_with(content.clip(true), self.kind).padding(self.padding).width(Length::Fill).on_press_maybe(self.msg)
    }
}

impl<'a, M: Clone + 'a> From<ListRow<'a, M>> for Element<'a, M> {
    fn from(r: ListRow<'a, M>) -> Self {
        r.into_button().into()
    }
}
