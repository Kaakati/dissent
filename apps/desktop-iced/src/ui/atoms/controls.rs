//! Atoms: the switch, checkboxes, radio and slider, each at the kit's size and style. They return iced's widget so
//! the caller adds its handler (`.on_toggle`, `.label`).

use std::ops::RangeInclusive;

use iced::widget::{checkbox as iced_checkbox, radio as iced_radio, slider as iced_slider, toggler, Checkbox, Radio, Slider, Toggler};

use crate::ui::style;

/// The switch (`PrivateSwitch`): a 40 x 20 track.
pub fn toggle<'a, M: 'a>(on: bool) -> Toggler<'a, M> {
    toggler(on).size(20.0).style(style::toggle::default)
}

/// A 16 px checkbox with a 2 px edge (the menu's look).
pub fn checkbox<'a, M: 'a>(on: bool) -> Checkbox<'a, M> {
    iced_checkbox(on).size(16).style(style::checkbox::default)
}

/// A 20 px form checkbox (`CHECK_CLASS`) on the input fill.
pub fn field_checkbox<'a, M: 'a>(on: bool) -> Checkbox<'a, M> {
    iced_checkbox(on).size(20).style(style::checkbox::field)
}

/// A 16 px radio.
pub fn radio<'a, M: Clone + 'a, V: Copy + Eq>(label: impl Into<String>, value: V, selected: Option<V>, on: impl FnOnce(V) -> M) -> Radio<'a, M> {
    iced_radio(label, value, selected, on).size(16).style(style::radio::default)
}

/// A slider with the 4 px accent rail.
pub fn slider<'a, M: Clone + 'a>(range: RangeInclusive<f32>, value: f32, on: impl Fn(f32) -> M + 'a) -> Slider<'a, f32, M> {
    iced_slider(range, value, on).style(style::slider::default)
}
