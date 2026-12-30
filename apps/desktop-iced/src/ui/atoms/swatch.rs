//! Atom: a colour swatch: a patch of colour (or a gradient) inside its edge, pressable to pick it or shown beside the
//! field that types it.

use iced::widget::{button, container, Button, Container, Space};
use iced::{Background, Color};

use crate::ui::palette::Palette;
use crate::ui::style;

/// The swatch's edge ([`style::button::SwatchEdge`]).
pub use crate::ui::style::button::SwatchEdge;

/// A pressable swatch of `fill`, `radius` corners. The caller sets its size (`.width`, `.height`) and handler.
pub fn swatch<'a, M: Clone + 'a>(fill: impl Into<Background>, edge: SwatchEdge, radius: f32) -> Button<'a, M> {
    button(Space::new()).padding(0).style(style::button::swatch(Some(fill.into()), edge, radius))
}

/// A top-to-bottom gradient from `top` to `bottom` (the banner presets).
pub fn gradient(top: Color, bottom: Color) -> Background {
    Background::Gradient(iced::gradient::Linear::new(std::f32::consts::PI).add_stop(0.0, top).add_stop(1.0, bottom).into())
}

/// A swatch that only shows a colour (none: what is behind it). The caller sets its size.
pub fn swatch_box<'a, M: 'a>(fill: Option<Color>, edge: SwatchEdge, radius: f32) -> Container<'a, M> {
    container(Space::new()).style(move |t| style::button::swatch_style(Palette::of(t), fill.map(Background::Color), edge, radius))
}
