//! Molecule: a label between two 1 px lines (`.date-divider`, `.new-divider` in `chat.css`).

use iced::widget::{container, row, text, Space};
use iced::{Alignment, Color, Element, Length};

use crate::ui::atoms::lh;
use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_META, S2};

/// An 11 px semibold `label` in `ink`, centred between two rules in `line`, 8 px from each.
pub fn labelled_rule<'a, M: 'a>(label: impl text::IntoFragment<'a>, ink: Color, line: Color) -> Element<'a, M> {
    let rule = move || container(Space::new()).height(1).width(Length::Fill).style(style::container::block(line, 0.0));
    row![rule(), text(label).size(FS_META).line_height(lh(16.0)).font(fonts::SEMIBOLD).color(ink), rule()].spacing(S2).align_y(Alignment::Center).into()
}
