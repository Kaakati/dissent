//! Dialogs (`components/ui/dialog.tsx`, `alert-dialog.tsx`, `dialogs/dialog-host.tsx`).
//!
//! [`host`] draws the app with a stack of dialog [`Layer`]s over it. Only the top layer takes input: the app and the
//! layers below it are [`inert`](super::layer::inert). Each layer dims what is under it; a press on the dim area or
//! Escape sends the layer's `on_close`, and Tab cycles focus among the layer's own fields. A layer with no
//! `on_close` (the disclaimer) can only be left through its own buttons.

use iced::widget::{button, column, container, mouse_area, opaque, row, scrollable, stack, text, Space};
use iced::{Alignment, Element, Length, Padding};

use super::fonts;
use super::icons::{Icon, Icons};
use super::layer::{inert, trap};
use super::style;
use super::tokens::{DIALOG_W, DIALOG_WIDE_W, FS_HEAD, FS_SM, HIT, S1, S2, S4, S5};

/// One dialog on the stack.
pub struct Layer<'a, M> {
    pub content: Element<'a, M>,
    pub on_close: Option<M>,
}

impl<'a, M> Layer<'a, M> {
    pub fn new(content: impl Into<Element<'a, M>>, on_close: Option<M>) -> Self {
        Self { content: content.into(), on_close }
    }
}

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

/// A dialog box: title, optional description and close button, a body that scrolls when tall, and a footer band
/// with the actions on the right.
pub struct Dialog<'a, M> {
    title: &'a str,
    description: Option<&'a str>,
    body: Vec<Element<'a, M>>,
    actions: Vec<Element<'a, M>>,
    close: Option<Element<'a, M>>,
    wide: bool,
}

pub fn dialog<'a, M: 'a>(title: &'a str) -> Dialog<'a, M> {
    Dialog { title, description: None, body: Vec::new(), actions: Vec::new(), close: None, wide: false }
}

impl<'a, M: Clone + 'a> Dialog<'a, M> {
    pub fn description(mut self, text: &'a str) -> Self {
        self.description = Some(text);
        self
    }

    pub fn push(mut self, element: impl Into<Element<'a, M>>) -> Self {
        self.body.push(element.into());
        self
    }

    /// A footer button, in the order given (put the main action last).
    pub fn action(mut self, element: impl Into<Element<'a, M>>) -> Self {
        self.actions.push(element.into());
        self
    }

    /// An X in the header that sends `message`.
    pub fn close(mut self, icons: &Icons, message: M) -> Self {
        self.close = Some(
            button(icons.themed(Icon::X, 20.0, |p| p.muted))
                .on_press(message)
                .width(HIT)
                .height(HIT)
                .padding(6)
                .style(style::button::icon)
                .into(),
        );
        self
    }

    /// 600 px instead of 520.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }
}

impl<'a, M: Clone + 'a> From<Dialog<'a, M>> for Element<'a, M> {
    fn from(d: Dialog<'a, M>) -> Self {
        let mut heading = column![text(d.title).size(FS_HEAD).font(fonts::BOLD).style(style::text::strong)].spacing(S1);
        if let Some(desc) = d.description {
            heading = heading.push(text(desc).size(FS_SM).line_height(iced::widget::text::LineHeight::Absolute(19.into())).style(style::text::muted));
        }
        let mut header = row![container(heading).width(Length::Fill)].spacing(S4).align_y(Alignment::Start);
        if let Some(close) = d.close {
            header = header.push(close);
        }
        let mut parts = column![container(header).padding(Padding { top: S5, right: S5, bottom: 0.0, left: S5 })];
        let has_body = !d.body.is_empty();
        if has_body {
            let body = column(d.body).spacing(S4).padding(Padding { top: S4, right: S5, bottom: S5, left: S5 });
            parts = parts.push(scrollable(body).direction(style::scroll::thin()).style(style::scroll::default));
        }
        if !d.actions.is_empty() {
            let actions = row(d.actions).spacing(S2).align_y(Alignment::Center);
            let footer = container(row![Space::new().width(Length::Fill), actions])
                .padding([S4, S5])
                .width(Length::Fill)
                .style(style::container::dialog_footer);
            if !has_body {
                parts = parts.push(Space::new().height(S4));
            }
            parts = parts.push(footer);
        } else if !has_body {
            parts = parts.push(Space::new().height(S5));
        }
        container(parts)
            .width(if d.wide { DIALOG_WIDE_W } else { DIALOG_W })
            .max_width(if d.wide { DIALOG_WIDE_W } else { DIALOG_W })
            .style(style::container::dialog)
            .into()
    }
}

/// A question before an action (`lib/dialog.ts confirm`): Cancel, and a confirm button that is red for destructive
/// actions. Keep one in state while it is open and pass [`Confirm::layer`] to [`host`].
#[derive(Clone, Debug)]
pub struct Confirm<A> {
    pub title: String,
    pub body: String,
    pub confirm: String,
    pub danger: bool,
    pub action: A,
}

impl<A: Clone> Confirm<A> {
    pub fn new(title: impl Into<String>, body: impl Into<String>, confirm: impl Into<String>, action: A) -> Self {
        Self { title: title.into(), body: body.into(), confirm: confirm.into(), danger: false, action }
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// The dialog; Cancel, Escape and a press outside send `on_cancel`.
    pub fn layer<'a, M: Clone + 'a>(&'a self, on_confirm: impl Fn(A) -> M, on_cancel: M) -> Layer<'a, M> {
        let confirm = button(text(self.confirm.as_str()).font(fonts::SEMIBOLD).size(14))
            .on_press(on_confirm(self.action.clone()))
            .padding([10.0, S5])
            .style(if self.danger { style::button::danger } else { style::button::primary });
        let cancel = button(text("Cancel").font(fonts::MEDIUM).size(14)).on_press(on_cancel.clone()).padding([10.0, S5]).style(style::button::ghost);
        let content = dialog(self.title.as_str()).description(self.body.as_str()).action(cancel).action(confirm);
        Layer::new(content, Some(on_cancel))
    }
}
