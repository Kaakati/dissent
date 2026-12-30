//! Two wrappers that make a modal modal.
//!
//! - [`Inert`]: content that is drawn but takes no input. Under an open dialog the app is inert: it gets no events, it
//!   is skipped by every operation but scrolling (so Tab never lands behind the dialog, while a list there still
//!   scrolls when told to), it shows no overlays, and any text field that had focus loses it. The wrapper stays in the
//!   tree whether inert or not, so the content's widget state (scroll positions, drafts' cursors) survives a dialog
//!   opening and closing; the app's overlay host keeps it there with no dialog open too.
//! - [`Trap`]: a dialog layer. Escape asks to close it; Tab and Shift+Tab move focus among its own fields only.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::{self, focusable, Operation, Outcome};
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard::{self, key::Named, Key};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

/// Runs `op` (and whatever it chains) over `content`, as the runtime does for a `Task` operation.
pub(crate) fn run<M, T: Send + 'static>(
    content: &mut Element<'_, M>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
    op: impl Operation<T> + 'static,
) -> Option<T> {
    let mut op: Box<dyn Operation<T>> = Box::new(op);
    loop {
        content.as_widget_mut().operate(tree, layout, renderer, &mut operation::black_box(&mut op));
        match op.finish() {
            Outcome::Chain(next) => op = next,
            Outcome::Some(value) => return Some(value),
            Outcome::None => return None,
        }
    }
}

/// An operation run over inert content: only scrolling reaches it, so a list under a dialog still scrolls when told
/// to. Every other kind skips it: focus and text input (Tab never lands behind a dialog, no field there gains focus),
/// and text, ids and custom state (the app below stays out of reach of selectors).
struct ScrollOnly<'o>(&'o mut dyn Operation);

impl Operation for ScrollOnly<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        self.0.traverse(&mut |op| operate(&mut ScrollOnly(op)));
    }

    fn scrollable(&mut self, id: Option<&iced::widget::Id>, bounds: Rectangle, content: Rectangle, translation: Vector, state: &mut dyn operation::Scrollable) {
        self.0.scrollable(id, bounds, content, translation, state);
    }
}

pub struct Inert<'a, M> {
    content: Element<'a, M>,
    inert: bool,
}

/// `content`, taking no input while `inert`.
pub fn inert<'a, M: 'a>(content: impl Into<Element<'a, M>>, inert: bool) -> Element<'a, M> {
    Element::new(Inert { content: content.into(), inert })
}

#[derive(Default)]
struct InertState {
    unfocused: bool,
}

impl<M> Widget<M, Theme, Renderer> for Inert<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<InertState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(InertState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let cursor = if self.inert { mouse::Cursor::Unavailable } else { cursor };
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if self.inert {
            self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, &mut ScrollOnly(operation));
        } else {
            self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<InertState>();
        if self.inert {
            if !state.unfocused {
                state.unfocused = true;
                run(&mut self.content, &mut tree.children[0], layout, renderer, focusable::unfocus::<()>());
                shell.request_redraw();
            }
            return;
        }
        state.unfocused = false;
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.inert {
            return mouse::Interaction::None;
        }
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        if self.inert {
            return None;
        }
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

pub struct Trap<'a, M> {
    content: Element<'a, M>,
    on_close: Option<M>,
}

/// A dialog layer: Escape publishes `on_close` (when given); Tab and Shift+Tab cycle focus among the layer's fields.
pub fn trap<'a, M: Clone + 'a>(content: impl Into<Element<'a, M>>, on_close: Option<M>) -> Element<'a, M> {
    Element::new(Trap { content: content.into(), on_close })
}

impl<M: Clone> Widget<M, Theme, Renderer> for Trap<'_, M> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            match key {
                Key::Named(Named::Escape) => {
                    if let Some(close) = &self.on_close {
                        shell.publish(close.clone());
                        shell.capture_event();
                        return;
                    }
                }
                Key::Named(Named::Tab) => {
                    let child = &mut tree.children[0];
                    let back = modifiers.shift();
                    let step = |content: &mut Element<'_, M>, child: &mut Tree| {
                        if back {
                            run(content, child, layout, renderer, focusable::focus_previous::<()>());
                        } else {
                            run(content, child, layout, renderer, focusable::focus_next::<()>());
                        }
                    };
                    step(&mut self.content, child);
                    // Past the last field nothing has focus: go round to the first (or, backwards, the last).
                    let count = run(&mut self.content, child, layout, renderer, focusable::count());
                    if count.is_some_and(|c| c.focused.is_none() && c.total > 0) {
                        step(&mut self.content, child);
                    }
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                _ => {}
            }
        }
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}
