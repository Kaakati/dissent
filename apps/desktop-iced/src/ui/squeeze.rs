//! A column whose one flexible part gets the height the others leave. iced's `column` lays its children out in order,
//! each taking what it needs from the space still free, so a tall scrolling body placed before a footer takes the
//! window's whole height and pushes the footer out of sight. [`Squeeze`] lays out the fixed parts first (a dialog's
//! header and footer) and gives the flexible one (its scrolling body) only what is left, so the whole stays within the
//! space it was given, and is no taller than its parts when they fit.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{overlay, Clipboard, Shell};
use iced::{mouse, Element, Event, Length, Rectangle, Size, Vector};

pub struct Squeeze<'a, M, T, R> {
    parts: Vec<Element<'a, M, T, R>>,
    /// The index of the part that takes the leftover height.
    flex: usize,
}

impl<'a, M, T, R> Squeeze<'a, M, T, R> {
    /// `parts` top to bottom; `flex` is the one that shrinks (it should scroll).
    pub fn new(parts: Vec<Element<'a, M, T, R>>, flex: usize) -> Self {
        Self { parts, flex }
    }
}

/// The vertical slices of `max_height`: each fixed part at its own height, the flexible one at most what remains.
fn heights(fixed: &[f32], flex: usize, max_height: f32) -> f32 {
    let used: f32 = fixed.iter().enumerate().filter(|(i, _)| *i != flex).map(|(_, h)| h).sum();
    (max_height - used).max(0.0)
}

impl<M, T, R: iced::advanced::Renderer> Widget<M, T, R> for Squeeze<'_, M, T, R> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        let max = limits.max();
        let loose = layout::Limits::new(Size::ZERO, max);
        let mut nodes: Vec<layout::Node> = vec![layout::Node::default(); self.parts.len()];
        for (i, (part, tree)) in self.parts.iter_mut().zip(&mut tree.children).enumerate() {
            if i != self.flex {
                nodes[i] = part.as_widget_mut().layout(tree, renderer, &loose);
            }
        }
        let fixed: Vec<f32> = nodes.iter().map(|n| n.size().height).collect();
        let left = heights(&fixed, self.flex, max.height);
        if let (Some(part), Some(tree)) = (self.parts.get_mut(self.flex), tree.children.get_mut(self.flex)) {
            nodes[self.flex] = part.as_widget_mut().layout(tree, renderer, &layout::Limits::new(Size::ZERO, Size::new(max.width, left)));
        }
        let mut y = 0.0;
        let mut width: f32 = 0.0;
        let nodes: Vec<layout::Node> = nodes
            .into_iter()
            .map(|n| {
                let s = n.size();
                let n = n.move_to((0.0, y));
                y += s.height;
                width = width.max(s.width);
                n
            })
            .collect();
        layout::Node::with_children(limits.resolve(Length::Shrink, Length::Shrink, Size::new(width, y)), nodes)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &R, operation: &mut dyn widget::Operation) {
        for ((part, tree), layout) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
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
        for ((part, tree), layout) in self.parts.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            part.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
        }
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &R) -> mouse::Interaction {
        self.parts
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((part, tree), layout)| part.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer))
            .max()
            .unwrap_or_default()
    }

    fn draw(&self, tree: &Tree, renderer: &mut R, theme: &T, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        for ((part, tree), layout) in self.parts.iter().zip(&tree.children).zip(layout.children()) {
            part.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &R, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, M, T, R>> {
        overlay::from_children(&mut self.parts, tree, layout, renderer, viewport, translation)
    }
}

impl<'a, M: 'a, T: 'a, R: iced::advanced::Renderer + 'a> From<Squeeze<'a, M, T, R>> for Element<'a, M, T, R> {
    fn from(s: Squeeze<'a, M, T, R>) -> Self {
        Element::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::heights;

    #[test]
    fn the_flexible_part_gets_what_the_others_leave() {
        assert_eq!(heights(&[60.0, 0.0, 70.0], 1, 400.0), 270.0);
        assert_eq!(heights(&[300.0, 0.0, 200.0], 1, 400.0), 0.0, "never negative");
    }
}
