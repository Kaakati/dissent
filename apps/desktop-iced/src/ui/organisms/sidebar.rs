//! Organisms: the sidebar column's frame and the floating user panel's place (`sidebar.tsx`, `user-bar.tsx`).

use iced::widget::{column, container, row, Space};
use iced::{Element, Length};

use crate::ui::style;
use crate::ui::tokens::{S2, SIDEBAR_W};

/// The user panel's width (`w-[306px]`): it floats over the rail and the sidebar.
pub const PANEL_W: f32 = 306.0;

/// The sidebar column (`<aside>`): a 1 px edge, its body, then room for the floating user panel (`panel_h` px), which
/// the shell draws over the rail and the sidebar (see [`floating_panel`]). The list ends a gap above the panel.
pub fn sidebar_frame<'a, M: 'a>(body: Element<'a, M>, panel_h: f32) -> Element<'a, M> {
    let col = column![container(body).height(Length::Fill), Space::new().height(panel_h + S2 * 2.0)];
    let edge = container(Space::new()).width(1).height(Length::Fill).style(style::container::fill_of(|p| p.divider));
    container(row![edge, col.width(Length::Fill)]).width(SIDEBAR_W).height(Length::Fill).style(style::container::fill_of(|p| p.sidebar)).into()
}

/// The user panel floating over the bottom of the rail and the sidebar (`absolute bottom-s-2 left-s-2 w-[306px]`).
pub fn floating_panel<'a, M: 'a>(panel: Element<'a, M>) -> Element<'a, M> {
    column![Space::new().height(Length::Fill), row![Space::new().width(S2), container(panel).width(PANEL_W)], Space::new().height(S2)].into()
}
