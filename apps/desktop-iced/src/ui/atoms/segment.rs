//! Atom: one segment of a segmented choice ("2 of 3"): a 112 by 44 px box, a 16 px semibold label centred; the chosen
//! one on the accent tint with an accent edge.

use iced::widget::{button, container, text, Button};
use iced::Length;

use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_BODY, S4};

/// A segment's size (the recovery threshold's choices).
const W: f32 = 112.0;
const H: f32 = 44.0;

pub fn segment<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, selected: bool, msg: M) -> Button<'a, M> {
    button(container(text(label).size(FS_BODY).font(fonts::SEMIBOLD)).center(Length::Fill))
        .height(H)
        .width(W)
        .padding([0.0, S4])
        .style(style::button::choice(selected))
        .on_press(msg)
}
