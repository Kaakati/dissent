//! Template: the app shell's skeleton: rail | sidebar | main pane | optional right column, with the floating user
//! panel over the bottom left. The pane's header spans the main pane and the right column, and the right column
//! starts under the header's line (`ref-rm.png`). No content of its own: `views::shell` fills it.

use iced::widget::{column, container, row, stack, Id};
use iced::{Element, Length};

use crate::ui::style;

/// The id of the shell's header row (the open pane's header across the pane and the right column), for layout checks.
pub const HEADER_ID: &str = "shell-header";
/// The id of the shell's right column, for layout checks.
pub const RIGHT_ID: &str = "shell-right";

/// The open place's pane: its `header` (56 px with its line), when it draws one, over its `body`.
pub struct Pane<'a, M> {
    pub header: Option<Element<'a, M>>,
    pub body: Element<'a, M>,
}

impl<'a, M: 'a> Pane<'a, M> {
    /// A pane with no header of the shell's: a files page or a full-window call stage. A page with a right column
    /// gives its header with [`Pane::headed`] instead, so the header spans the column.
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
    let header = pane.header.map(|h| container(h).id(Id::new(HEADER_ID)).width(Length::Fill).style(style::container::fill_of(|p| p.chat)));
    let below: Element<'a, M> = match right {
        Some(r) => row![body, container(r).id(Id::new(RIGHT_ID)).height(Length::Fill)].height(Length::Fill).into(),
        None => body.into(),
    };
    let main: Element<'a, M> = match header {
        Some(header) => column![header, below].width(Length::Fill).height(Length::Fill).into(),
        None => below,
    };
    stack![row![rail, sidebar, main].height(Length::Fill), floating].into()
}

#[cfg(test)]
mod tests {
    use iced::widget::{text, Id, Space};
    use iced::{Element, Rectangle};

    use super::{app_shell, Pane, HEADER_ID, RIGHT_ID};

    const W: f32 = 1600.0;
    const H: f32 = 900.0;

    fn bounds(ui: &mut iced_test::Simulator<'_, ()>, id: &'static str) -> Rectangle {
        ui.find(Id::new(id)).unwrap_or_else(|e| panic!("no {id}: {e:?}")).bounds()
    }

    fn shell<'a>(pane: Pane<'a, ()>, right: bool) -> Element<'a, ()> {
        let side = |w: f32| -> Element<'a, ()> { Space::new().width(w).into() };
        let right = right.then(|| Space::new().width(300.0).into());
        app_shell(side(72.0), side(240.0), pane, right, Space::new().into())
    }

    #[test]
    fn the_header_spans_the_right_column_and_the_column_starts_under_it() {
        let header = Space::new().width(iced::Length::Fill).height(crate::ui::tokens::HEADER_H);
        let mut ui = iced_test::Simulator::with_size(Default::default(), (W, H), shell(Pane::headed(header, text("body")), true));
        let (head, right) = (bounds(&mut ui, HEADER_ID), bounds(&mut ui, RIGHT_ID));
        assert_eq!(head.x + head.width, W, "the header reaches the window's right edge");
        assert_eq!(head.x, 72.0 + 240.0, "the header starts after the rail and the sidebar");
        assert_eq!(right.y, head.y + head.height, "the right column starts under the header");
        assert_eq!(right.x + right.width, W);
    }

    #[test]
    fn a_pane_without_a_header_has_no_header_row() {
        let mut ui = iced_test::Simulator::with_size(Default::default(), (W, H), shell(Pane::whole(text("body")), false));
        assert!(ui.find(Id::new(HEADER_ID)).is_err());
    }
}
