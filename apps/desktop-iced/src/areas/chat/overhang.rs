//! A row with a floating bar that hangs over its top edge (`.msg-actions { position: absolute; right: 16px; top: -16px }`).
//! The bar is laid out at its own size, whatever the row's height, and drawn after the row, so it covers the bottom of
//! the row above; the row's own size is the base's. iced's `stack` gives its layers the base's size as a limit, which
//! squeezes a 34 px bar on a 26 px row, and `float` moves the bar into an overlay, which hides the cursor from the rows
//! and flickers their hover state.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{overlay, Clipboard, Shell};
use iced::{mouse, Element, Event, Length, Rectangle, Size, Vector};

pub struct Overhang<'a, M, T, R> {
    base: Element<'a, M, T, R>,
    bar: Option<Element<'a, M, T, R>>,
    /// The bar's right edge, from the row's right edge.
    right: f32,
    /// The bar's top, from the row's top (negative: above it).
    top: f32,
}

impl<'a, M, T, R> Overhang<'a, M, T, R> {
    pub fn new(base: impl Into<Element<'a, M, T, R>>, bar: Option<Element<'a, M, T, R>>, right: f32, top: f32) -> Self {
        Self { base: base.into(), bar, right, top }
    }

    fn parts(&self) -> impl Iterator<Item = &Element<'a, M, T, R>> {
        std::iter::once(&self.base).chain(self.bar.as_ref())
    }
}

impl<M, T, R: iced::advanced::Renderer> Widget<M, T, R> for Overhang<'_, M, T, R> {
    fn children(&self) -> Vec<Tree> {
        self.parts().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let parts: Vec<&Element<'_, M, T, R>> = self.parts().collect();
        tree.diff_children(&parts);
    }

    fn size(&self) -> Size<Length> {
        self.base.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        let base = self.base.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        let size = base.size();
        let mut nodes = vec![base];
        if let Some(bar) = &mut self.bar {
            let node = bar.as_widget_mut().layout(&mut tree.children[1], renderer, &layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, f32::INFINITY)));
            let x = (size.width - self.right - node.size().width).max(0.0);
            nodes.push(node.move_to((x, self.top)));
        }
        layout::Node::with_children(size, nodes)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &R, operation: &mut dyn widget::Operation) {
        let mut parts = std::iter::once(&mut self.base).chain(self.bar.as_mut());
        for ((part, tree), layout) in parts.by_ref().zip(&mut tree.children).zip(layout.children()) {
            part.as_widget_mut().operate(tree, layout, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &R,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let mut layouts = layout.children();
        let base_layout = layouts.next().expect("base");
        // The bar first: it is on top.
        if let (Some(bar), Some(bar_layout)) = (&mut self.bar, layouts.next()) {
            bar.as_widget_mut().update(&mut tree.children[1], event, bar_layout, cursor, renderer, clipboard, shell, viewport);
            if shell.is_event_captured() {
                return;
            }
        }
        self.base.as_widget_mut().update(&mut tree.children[0], event, base_layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &R) -> mouse::Interaction {
        let mut layouts = layout.children();
        let base_layout = layouts.next().expect("base");
        if let (Some(bar), Some(bar_layout)) = (&self.bar, layouts.next()) {
            if cursor.is_over(bar_layout.bounds()) {
                return bar.as_widget().mouse_interaction(&tree.children[1], bar_layout, cursor, viewport, renderer);
            }
        }
        self.base.as_widget().mouse_interaction(&tree.children[0], base_layout, cursor, viewport, renderer)
    }

    fn draw(&self, tree: &Tree, renderer: &mut R, theme: &T, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        for ((part, tree), layout) in self.parts().zip(&tree.children).zip(layout.children()) {
            part.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &R, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, M, T, R>> {
        let (base_tree, rest) = tree.children.split_first_mut().expect("base");
        let mut layouts = layout.children();
        let base_layout = layouts.next().expect("base");
        if let (Some(bar), Some(bar_tree), Some(bar_layout)) = (&mut self.bar, rest.first_mut(), layouts.next()) {
            if let Some(o) = bar.as_widget_mut().overlay(bar_tree, bar_layout, renderer, viewport, translation) {
                return Some(o);
            }
        }
        self.base.as_widget_mut().overlay(base_tree, base_layout, renderer, viewport, translation)
    }
}

impl<'a, M: 'a, T: 'a, R: iced::advanced::Renderer + 'a> From<Overhang<'a, M, T, R>> for Element<'a, M, T, R> {
    fn from(o: Overhang<'a, M, T, R>) -> Self {
        Element::new(o)
    }
}
