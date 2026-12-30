//! Template: the overlay skeleton: the app with a stack of dialog [`Layer`]s over it.
//!
//! Only the top layer takes input: the app and the layers below it are [`inert`]. Each layer dims what is under it; a
//! press on the dim area or Escape sends the layer's `on_close`, and Tab cycles focus among the layer's own fields. A
//! layer with no `on_close` (the disclaimer) can only be left through its own buttons.

use iced::widget::{container, mouse_area, opaque, stack, Space};
use iced::{Element, Length};

use crate::ui::layer::{inert, trap};
use crate::ui::organisms::Layer;
use crate::ui::style;
use crate::ui::tokens::S4;

/// `base` with `layers` over it, the last on top.
pub fn host<'a, M: Clone + 'a>(base: impl Into<Element<'a, M>>, layers: Vec<Layer<'a, M>>) -> Element<'a, M> {
    let top = layers.len();
    let mut children = Vec::with_capacity(top + 1);
    children.push(inert(base, top > 0));
    for (i, layer) in layers.into_iter().enumerate() {
        let dim = container(Space::new()).width(Length::Fill).height(Length::Fill).style(style::container::scrim);
        let dim: Element<'a, M> = match &layer.on_close {
            Some(close) => mouse_area(dim).on_press(close.clone()).into(),
            None => opaque(dim),
        };
        let centered = container(opaque(layer.content)).center(Length::Fill).padding(S4);
        children.push(inert(trap(stack![dim, centered], layer.on_close), i + 1 != top));
    }
    stack(children).width(Length::Fill).height(Length::Fill).into()
}
