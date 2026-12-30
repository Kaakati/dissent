//! Molecules: the settings pages' rows (`settings-ui.tsx`): a native checkbox with its label, and a radio whose words
//! are pressable like its circle (so the row reads, and is found, by its words), with an optional muted second line.

use iced::widget::{column, container, mouse_area, row, text};
use iced::{Alignment, Element, Length};

use crate::ui::atoms::{checkbox, muted, radio, Native};
use crate::ui::style;
use crate::ui::tokens::{FS_BODY, S3};

/// A row's height.
const ROW_H: f32 = 32.0;

/// A checkbox and its label in one 32 px row; `toggle` `None` disables it.
pub fn check_row<'a, M: 'a>(label: impl text::IntoFragment<'a>, on: bool, toggle: Option<impl Fn(bool) -> M + 'a>) -> Element<'a, M> {
    container(checkbox(on).native().label(label).spacing(S3).text_size(FS_BODY).on_toggle_maybe(toggle)).height(ROW_H).align_y(Alignment::Center).into()
}

/// A radio and its words in one 32 px row.
pub fn radio_row<'a, V: Copy + Eq + 'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, value: V, selected: Option<V>, pick: impl FnOnce(V) -> M) -> Element<'a, M> {
    let msg = pick(value);
    let circle = radio("", value, selected, {
        let msg = msg.clone();
        move |_| msg
    })
    .native();
    let words = mouse_area(text(label).size(FS_BODY)).on_press(msg).interaction(iced::mouse::Interaction::Pointer);
    container(row![circle, words].spacing(S3).align_y(Alignment::Center)).height(ROW_H).align_y(Alignment::Center).into()
}

/// A radio with a muted second line under its strong label (the input profiles, Hide my IP), top-aligned.
pub fn radio_row_with<'a, V: Copy + Eq + 'a, M: Clone + 'a>(label: &'a str, sub: &'a str, value: V, selected: Option<V>, pick: impl FnOnce(V) -> M) -> Element<'a, M> {
    let msg = pick(value);
    let circle = radio("", value, selected, {
        let msg = msg.clone();
        move |_| msg
    })
    .native();
    let words = mouse_area(column![text(label).size(FS_BODY).style(style::text::strong), muted(sub)].spacing(2).width(Length::Fill))
        .on_press(msg)
        .interaction(iced::mouse::Interaction::Pointer);
    row![circle, words].spacing(S3).align_y(Alignment::Start).into()
}
