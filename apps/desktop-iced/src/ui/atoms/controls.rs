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

/// A slider with the 4 px accent rail, over any number type iced's slider takes (`f32`, `u32`, ...).
pub fn slider<'a, T: Copy + From<u8> + PartialOrd + 'a, M: Clone + 'a>(range: RangeInclusive<T>, value: T, on: impl Fn(T) -> M + 'a) -> Slider<'a, T, M> {
    iced_slider(range, value, on).style(style::slider::default)
}

/// [`slider`] with no rail of its own, its knob over a level meter drawn under it (Input Sensitivity).
pub fn slider_over_meter<'a, T: Copy + From<u8> + PartialOrd + 'a, M: Clone + 'a>(range: RangeInclusive<T>, value: T, on: impl Fn(T) -> M + 'a) -> Slider<'a, T, M> {
    iced_slider(range, value, on).style(style::slider::over_meter)
}

/// The web UI's native look (the settings pages) for the kit's checkbox and radio: 20 px, a grey filled box or disc,
/// accent when on. `checkbox(on).native()`; `radio("", ..).native()` draws no gap for a label the caller sets beside it.
pub trait Native {
    fn native(self) -> Self;
}

impl<'a, M: 'a> Native for Checkbox<'a, M> {
    fn native(self) -> Self {
        self.size(20).style(style::checkbox::native)
    }
}

impl<'a, M: Clone + 'a> Native for Radio<'a, M> {
    fn native(self) -> Self {
        self.size(20).spacing(0).style(style::radio::native)
    }
}

/// The size of a checkbox's or radio's label, as a step of the type scale: `checkbox(on).label(t).label_scale(Scale::Ui)`.
pub trait LabelScale {
    fn label_scale(self, scale: super::Scale) -> Self;
}

impl<'a, M: 'a> LabelScale for Checkbox<'a, M> {
    fn label_scale(self, scale: super::Scale) -> Self {
        self.text_size(scale.px())
    }
}

impl<'a, M: Clone + 'a> LabelScale for Radio<'a, M> {
    fn label_scale(self, scale: super::Scale) -> Self {
        self.text_size(scale.px())
    }
}
