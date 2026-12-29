//! Floating panels anchored to a widget or to the point of a right-click: popovers, dropdowns and context menus.
//!
//! [`Anchored`] wraps the widget the panels belong to and shows them through iced's overlay layer, so they draw above
//! everything, are not clipped by scrollables, and get events first. Panel 0 is placed by [`Placement`]; each further
//! panel (a submenu) opens beside the row of the panel before it that it belongs to. Every panel is kept inside the
//! window, flipping to the other side when it does not fit.
//!
//! While panels show, a press outside them or Escape publishes `on_dismiss`, and `on_key` sees every key press first
//! (menus use it for arrow-key navigation). Events a panel does not use never reach the app below.

use iced::advanced::layout::{self, Layout, Node};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

use super::tokens::MENU_PAD;

/// Which side of the anchor a panel opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
    Right,
    Left,
}

/// How a panel lines up with the anchor along that side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// Where panel 0 opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// At the point of the right-click that opened it (a context menu), its top-left corner there. The point is the
    /// widget's memory of its last right-click; prefer [`Placement::Offset`] with the offset `on_context` sent.
    Cursor,
    /// Its top-left corner this far from the anchor's top-left corner: the offset of the right-click, as sent to
    /// `on_context` and kept in app state, so it survives any rebuild of the widget tree.
    Offset(Vector),
    /// Beside the anchor widget.
    Side { side: Side, align: Align, gap: f32 },
}

impl Placement {
    /// A dropdown: below, left edges lined up, 4 px apart.
    pub const BELOW: Placement = Placement::Side { side: Side::Below, align: Align::Start, gap: 4.0 };
}

type KeyFn<'a, M> = dyn Fn(&Key, Modifiers) -> Option<M> + 'a;
type OnKey<'a, M> = Box<KeyFn<'a, M>>;

pub struct Anchored<'a, M> {
    content: Element<'a, M>,
    panels: Vec<Element<'a, M>>,
    links: Vec<Option<usize>>,
    placement: Placement,
    on_dismiss: Option<M>,
    on_context: Option<Box<dyn Fn(Vector) -> M + 'a>>,
    on_key: Option<OnKey<'a, M>>,
}

impl<'a, M: Clone + 'a> Anchored<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>) -> Self {
        Self {
            content: content.into(),
            panels: Vec::new(),
            links: Vec::new(),
            placement: Placement::BELOW,
            on_dismiss: None,
            on_context: None,
            on_key: None,
        }
    }

    /// One panel (a popover). Nothing shows while `panel` is `None`.
    pub fn panel(mut self, panel: Option<impl Into<Element<'a, M>>>) -> Self {
        self.panels = panel.map(Into::into).into_iter().collect();
        self.links = vec![None; self.panels.len()];
        self
    }

    /// Several panels: each after the first opens beside row `link` of the one before (its index among that panel's
    /// rows: the children of the column inside the panel's container).
    pub fn panels(mut self, panels: Vec<(Element<'a, M>, Option<usize>)>) -> Self {
        (self.panels, self.links) = panels.into_iter().unzip();
        self
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// Published on a press outside the panels, and on Escape when `on_key` does not take it.
    pub fn on_dismiss(mut self, message: M) -> Self {
        self.on_dismiss = Some(message);
        self
    }

    /// Called on a right-click inside the content with the click's offset from the content's top-left corner; open
    /// the panels with [`Placement::Offset`] of that offset.
    pub fn on_context(mut self, f: impl Fn(Vector) -> M + 'a) -> Self {
        self.on_context = Some(Box::new(f));
        self
    }

    /// Sees key presses while panels show; a returned message is published and the key goes no further.
    pub fn on_key(mut self, f: impl Fn(&Key, Modifiers) -> Option<M> + 'a) -> Self {
        self.on_key = Some(Box::new(f));
        self
    }
}

impl<'a, M: Clone + 'a> From<Anchored<'a, M>> for Element<'a, M> {
    fn from(a: Anchored<'a, M>) -> Self {
        Element::new(a)
    }
}

#[derive(Default)]
struct State {
    /// The last right-click inside the content, in the content's coordinates.
    point: Option<Point>,
}

impl<M: Clone> Widget<M, Theme, Renderer> for Anchored<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        std::iter::once(&self.content).chain(&self.panels).map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let all: Vec<&Element<'_, M>> = std::iter::once(&self.content).chain(&self.panels).collect();
        tree.diff_children(&all);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> Node {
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
        if let (Some(open), Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))) = (&self.on_context, event) {
            if let Some(point) = cursor.position_over(layout.bounds()) {
                tree.state.downcast_mut::<State>().point = Some(point);
                shell.publish(open(point - layout.position()));
                shell.capture_event();
                return;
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
        let point = tree.state.downcast_ref::<State>().point;
        let (content_tree, panel_trees) = tree.children.split_first_mut()?;
        let inner = self.content.as_widget_mut().overlay(content_tree, layout, renderer, viewport, translation);
        let bounds = layout.bounds() + translation;
        let origin = match (self.placement, point) {
            (Placement::Cursor, Some(p)) => Origin::Point(p + translation),
            (Placement::Cursor, None) => Origin::Rect(bounds, Placement::BELOW),
            (Placement::Offset(v), _) => Origin::Point(bounds.position() + v),
            (side, _) => Origin::Rect(bounds, side),
        };
        let popup = (!self.panels.is_empty()).then(|| {
            overlay::Element::new(Box::new(Popup {
                panels: &mut self.panels,
                trees: panel_trees,
                links: &self.links,
                origin,
                on_dismiss: self.on_dismiss.clone(),
                on_key: self.on_key.as_deref(),
            }))
        });
        match (inner, popup) {
            (None, None) => None,
            (Some(one), None) | (None, Some(one)) => Some(one),
            (Some(a), Some(b)) => Some(overlay::Group::with_children(vec![a, b]).overlay()),
        }
    }
}

/// What panel 0 is placed against, in window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    Point(Point),
    Rect(Rectangle, Placement),
}

struct Popup<'a, 'b, M> {
    panels: &'b mut [Element<'a, M>],
    trees: &'b mut [Tree],
    links: &'b [Option<usize>],
    origin: Origin,
    on_dismiss: Option<M>,
    on_key: Option<&'b KeyFn<'a, M>>,
}

/// The bounds of row `row` of a panel laid out at `panel` (container → column → rows).
fn row_bounds(panel: &Node, row: usize) -> Option<Rectangle> {
    let column = panel.children().first()?;
    let node = column.children().get(row)?;
    let at = panel.bounds().position() + Vector::new(column.bounds().x, column.bounds().y);
    Some(Rectangle::new(at + Vector::new(node.bounds().x, node.bounds().y), node.bounds().size()))
}

fn clamp(v: f32, len: f32, max: f32) -> f32 {
    v.min(max - len).max(0.0)
}

/// Where panel 0 of `size` goes in `window`.
pub fn place(origin: Origin, size: Size, window: Size) -> Point {
    match origin {
        Origin::Point(p) => {
            let x = if p.x + size.width > window.width { p.x - size.width } else { p.x };
            let y = if p.y + size.height > window.height { p.y - size.height } else { p.y };
            Point::new(clamp(x, size.width, window.width), clamp(y, size.height, window.height))
        }
        Origin::Rect(r, Placement::Offset(v)) => place(Origin::Point(r.position() + v), size, window),
        Origin::Rect(r, Placement::Cursor) => place(Origin::Point(Point::new(r.x, r.y + r.height)), size, window),
        Origin::Rect(r, Placement::Side { side, align, gap }) => {
            let along = |start: f32, len: f32, own: f32| match align {
                Align::Start => start,
                Align::Center => start + (len - own) / 2.0,
                Align::End => start + len - own,
            };
            let (x, y) = match side {
                Side::Below | Side::Above => {
                    let below = r.y + r.height + gap;
                    let above = r.y - gap - size.height;
                    let fits_below = below + size.height <= window.height;
                    let fits_above = above >= 0.0;
                    let y = match side {
                        Side::Below if fits_below || !fits_above => below,
                        Side::Above if !fits_above && fits_below => below,
                        _ => above,
                    };
                    (along(r.x, r.width, size.width), y)
                }
                Side::Right | Side::Left => {
                    let right = r.x + r.width + gap;
                    let left = r.x - gap - size.width;
                    let fits_right = right + size.width <= window.width;
                    let fits_left = left >= 0.0;
                    let x = match side {
                        Side::Right if fits_right || !fits_left => right,
                        Side::Left if !fits_left && fits_right => right,
                        _ => left,
                    };
                    (x, along(r.y, r.height, size.height))
                }
            };
            Point::new(clamp(x, size.width, window.width), clamp(y, size.height, window.height))
        }
    }
}

/// Where a submenu of `size` goes: right of its parent panel (left when that does not fit), its first row level with
/// the row that opened it.
pub fn place_submenu(parent: Rectangle, row: Rectangle, size: Size, window: Size) -> Point {
    let right = parent.x + parent.width;
    let x = if right + size.width <= window.width { right } else { parent.x - size.width };
    Point::new(clamp(x, size.width, window.width), clamp(row.y - MENU_PAD, size.height, window.height))
}

impl<M: Clone> overlay::Overlay<M, Theme, Renderer> for Popup<'_, '_, M> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> Node {
        let mut nodes: Vec<Node> = Vec::with_capacity(self.panels.len());
        for (k, (panel, tree)) in self.panels.iter_mut().zip(self.trees.iter_mut()).enumerate() {
            let node = panel.as_widget_mut().layout(tree, renderer, &layout::Limits::new(Size::ZERO, bounds));
            let size = node.size();
            let at = match (k, nodes.last()) {
                (0, _) | (_, None) => place(self.origin, size, bounds),
                (_, Some(parent)) => {
                    let parent_bounds = parent.bounds();
                    let row = self.links[k].and_then(|r| row_bounds(parent, r)).unwrap_or(parent_bounds);
                    place_submenu(parent_bounds, row, size, bounds)
                }
            };
            nodes.push(node.move_to(at));
        }
        Node::with_children(bounds, nodes)
    }

    fn draw(&self, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor) {
        use iced::advanced::Renderer as _;
        for ((panel, tree), l) in self.panels.iter().zip(self.trees.iter()).zip(layout.children()) {
            // One layer per panel, so a submenu's fill covers its parent's text; wide enough for the shadow.
            renderer.with_layer(l.bounds().expand(48.0), |r| {
                panel.as_widget().draw(tree, r, theme, style, l, cursor, &l.bounds());
            });
        }
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        for ((panel, tree), l) in self.panels.iter_mut().zip(self.trees.iter_mut()).zip(layout.children()) {
            panel.as_widget_mut().operate(tree, l, renderer, operation);
        }
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
    ) {
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            if let Some(message) = self.on_key.and_then(|f| f(key, *modifiers)) {
                shell.publish(message);
                shell.capture_event();
                return;
            }
            if let (Key::Named(Named::Escape), Some(dismiss)) = (key, &self.on_dismiss) {
                shell.publish(dismiss.clone());
                shell.capture_event();
                return;
            }
        }
        let over = layout.children().any(|l| cursor.is_over(l.bounds()));
        if let (Event::Mouse(mouse::Event::ButtonPressed(_)), false, Some(dismiss)) = (event, over, &self.on_dismiss) {
            shell.publish(dismiss.clone());
            shell.capture_event();
            return;
        }
        let window = layout.bounds();
        for ((panel, tree), l) in self.panels.iter_mut().zip(self.trees.iter_mut()).zip(layout.children()) {
            panel.as_widget_mut().update(tree, event, l, cursor, renderer, clipboard, shell, &window);
        }
        if over && matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::ButtonReleased(_) | mouse::Event::WheelScrolled { .. }))
        {
            shell.capture_event();
        }
    }

    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer) -> mouse::Interaction {
        for ((panel, tree), l) in self.panels.iter().zip(self.trees.iter()).zip(layout.children()).rev() {
            if cursor.is_over(l.bounds()) {
                let inner = panel.as_widget().mouse_interaction(tree, l, cursor, &l.bounds(), renderer);
                return if inner == mouse::Interaction::None { mouse::Interaction::Idle } else { inner };
            }
        }
        mouse::Interaction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size { width: 1000.0, height: 700.0 };
    const MENU: Size = Size { width: 264.0, height: 300.0 };

    #[test]
    fn a_context_menu_opens_at_the_click_and_flips_at_the_window_edges() {
        assert_eq!(place(Origin::Point(Point::new(100.0, 100.0)), MENU, WINDOW), Point::new(100.0, 100.0));
        assert_eq!(place(Origin::Point(Point::new(900.0, 100.0)), MENU, WINDOW), Point::new(636.0, 100.0), "flips left");
        assert_eq!(place(Origin::Point(Point::new(100.0, 600.0)), MENU, WINDOW), Point::new(100.0, 300.0), "opens upward");
        let tall = Size::new(264.0, 900.0);
        assert_eq!(place(Origin::Point(Point::new(10.0, 50.0)), tall, WINDOW).y, 0.0, "a menu taller than the window starts at the top");
    }

    #[test]
    fn a_popover_goes_below_its_anchor_or_above_when_below_does_not_fit() {
        let button = Rectangle::new(Point::new(50.0, 40.0), Size::new(100.0, 32.0));
        assert_eq!(place(Origin::Rect(button, Placement::BELOW), MENU, WINDOW), Point::new(50.0, 76.0));
        let low = Rectangle::new(Point::new(50.0, 600.0), Size::new(100.0, 32.0));
        assert_eq!(place(Origin::Rect(low, Placement::BELOW), MENU, WINDOW).y, 600.0 - 4.0 - 300.0);
        let centered = Placement::Side { side: Side::Above, align: Align::Center, gap: 8.0 };
        assert_eq!(place(Origin::Rect(low, centered), Size::new(200.0, 40.0), WINDOW), Point::new(0.0, 552.0), "clamped at the left edge");
        let right = Placement::Side { side: Side::Right, align: Align::End, gap: 0.0 };
        let edge = Rectangle::new(Point::new(900.0, 100.0), Size::new(50.0, 50.0));
        assert_eq!(place(Origin::Rect(edge, right), Size::new(200.0, 40.0), WINDOW), Point::new(700.0, 110.0), "flips to the left side");
    }

    #[test]
    fn a_submenu_opens_beside_its_row_and_flips_left_near_the_edge() {
        let parent = Rectangle::new(Point::new(100.0, 100.0), MENU);
        let row = Rectangle::new(Point::new(106.0, 170.0), Size::new(252.0, 32.0));
        assert_eq!(place_submenu(parent, row, MENU, WINDOW), Point::new(364.0, 164.0));
        let far = Rectangle::new(Point::new(800.0, 100.0), MENU);
        assert_eq!(place_submenu(far, row, MENU, WINDOW).x, 536.0);
        let low_row = Rectangle::new(Point::new(106.0, 650.0), Size::new(252.0, 32.0));
        assert_eq!(place_submenu(parent, low_row, MENU, WINDOW).y, 400.0, "kept inside the window");
    }
}
