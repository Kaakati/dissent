//! Atom: the white mark on a list's left edge (`UnreadDot`, the rail's pill): 4 px wide, square on the left and round
//! on the right, in the strong text colour.

use iced::widget::{container, Space};
use iced::{border, Background, Border, Element};

use crate::ui::palette::Palette;

/// The mark's right-hand corners.
const RIGHT_ROUND: border::Radius = border::Radius { top_left: 0.0, top_right: 4.0, bottom_right: 4.0, bottom_left: 0.0 };

/// A mark `height` px tall: 8 for unread, 40 for the open place on the rail.
pub fn unread_mark<'a, M: 'a>(height: f32) -> Element<'a, M> {
    container(Space::new())
        .width(4)
        .height(height)
        .style(|t| container::Style { background: Some(Background::Color(Palette::of(t).text_strong)), border: Border { radius: RIGHT_ROUND, ..Border::default() }, ..container::Style::default() })
        .into()
}
