//! Molecule: an empty list or page (`.empty`): a centred faint icon, a title and a line.

use iced::widget::{column, container, text, Space};
use iced::{Alignment, Element, Length};

use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style;
use crate::ui::tokens::{FS_BODY, FS_SM, ICON_XL, S1, S2, S6};

pub fn empty_state<'a, M: 'a>(icons: &Icons, icon: Icon, title: &str, line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    container(
        column![
            icons.themed(icon, ICON_XL, |p| p.faint),
            Space::new().height(S2),
            text(title.to_string()).size(FS_BODY).font(fonts::SEMIBOLD).style(style::text::body),
            text(line).size(FS_SM).style(style::text::muted),
        ]
        .spacing(S1)
        .align_x(Alignment::Center),
    )
    .padding(S6)
    .center_x(Length::Fill)
    .into()
}
