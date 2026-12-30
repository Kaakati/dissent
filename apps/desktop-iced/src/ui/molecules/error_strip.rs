//! Molecule: a one-line error strip over a page: the message in the danger colour and a Dismiss button.

use iced::widget::{container, row, text};
use iced::{Alignment, Element, Length};

use crate::ui::atoms::{btn_sm, ButtonKind};
use crate::ui::style;
use crate::ui::tokens::{FS_SM, S2, S4};

pub fn error_strip<'a, M: Clone + 'a>(message: impl text::IntoFragment<'a>, on_dismiss: M) -> Element<'a, M> {
    container(row![text(message).size(FS_SM).style(style::text::danger).width(Length::Fill), btn_sm("Dismiss", Some(on_dismiss), ButtonKind::Ghost)].align_y(Alignment::Center))
        .padding([S2, S4])
        .into()
}
