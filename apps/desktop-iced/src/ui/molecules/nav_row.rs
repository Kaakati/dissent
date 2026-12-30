//! Molecule: a section list's row (Settings, Server Settings): an optional leading glyph and a 14 px medium label on
//! the sidebar row look ([`ButtonKind::Row`]), selected tint when open; a danger row (Leave Server) in the danger colour.

use iced::widget::{button, container, row, text};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::atoms::{button_with, ButtonKind};
use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_UI, S2, S3};

pub struct NavRow<'a, M> {
    label: text::Text<'a>,
    lead: Option<Element<'a, M>>,
    trail: Option<Element<'a, M>>,
    selected: bool,
    height: Option<f32>,
    padding: Padding,
    msg: M,
}

impl<'a, M: Clone + 'a> NavRow<'a, M> {
    /// A row as tall as its label, 6 by 12 px padding.
    pub fn new(label: impl text::IntoFragment<'a>, msg: M) -> Self {
        Self { label: text(label).size(FS_UI).font(fonts::MEDIUM), lead: None, trail: None, selected: false, height: None, padding: Padding::from([6.0, S3]), msg }
    }

    /// A glyph before the label, 8 px from it (the caller picks its size and colour).
    pub fn lead(mut self, glyph: impl Into<Element<'a, M>>) -> Self {
        self.lead = Some(glyph.into());
        self
    }

    /// An item after the label, which then takes the room between (a count).
    pub fn trail(mut self, item: impl Into<Element<'a, M>>) -> Self {
        self.trail = Some(item.into());
        self
    }

    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }

    /// The label in the danger colour (Leave Server, Delete Channel).
    pub fn danger(mut self) -> Self {
        self.label = self.label.style(style::text::danger);
        self
    }

    /// A fixed height, the content centred in it.
    pub fn height(mut self, px: f32) -> Self {
        self.height = Some(px);
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn into_button(self) -> button::Button<'a, M> {
        let label = if self.trail.is_some() { self.label.width(Length::Fill) } else { self.label };
        let content: Element<'a, M> = match (self.lead, self.trail) {
            (None, None) => label.into(),
            (lead, trail) => {
                let mut r = row![].spacing(S2).align_y(Alignment::Center);
                if let Some(l) = lead {
                    r = r.push(l);
                }
                r = r.push(label);
                if let Some(t) = trail {
                    r = r.push(t);
                }
                r.into()
            }
        };
        let b = match self.height {
            Some(h) => button_with(container(content).height(Length::Fill).align_y(Alignment::Center), ButtonKind::Row { selected: self.selected }).height(h),
            None => button_with(content, ButtonKind::Row { selected: self.selected }),
        };
        b.padding(self.padding).width(Length::Fill).on_press(self.msg)
    }
}

impl<'a, M: Clone + 'a> From<NavRow<'a, M>> for Element<'a, M> {
    fn from(r: NavRow<'a, M>) -> Self {
        r.into_button().into()
    }
}
