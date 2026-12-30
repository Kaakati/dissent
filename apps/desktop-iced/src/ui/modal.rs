//! Dialogs (`components/ui/dialog.tsx`, `alert-dialog.tsx`, `dialogs/dialog-host.tsx`).
//!
//! [`host`] draws the app with a stack of dialog [`Layer`]s over it. Only the top layer takes input: the app and the
//! layers below it are [`inert`](super::layer::inert). Each layer dims what is under it; a press on the dim area or
//! Escape sends the layer's `on_close`, and Tab cycles focus among the layer's own fields. A layer with no
//! `on_close` (the disclaimer) can only be left through its own buttons.

use iced::widget::text::LineHeight;
use iced::widget::{button, column, container, mouse_area, opaque, row, scrollable, stack, text, Space};
use iced::{Alignment, Element, Length, Padding};

use super::fonts;
use super::icons::{Icon, Icons};
use super::layer::{inert, trap};
use super::palette::Palette;
use super::style;
use super::style::button::Button as Kind;
use super::tokens::{DIALOG_W, DIALOG_WIDE_W, FS_HEAD, FS_SM, HIT, S1, S2, S3, S4, S5};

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

/// A dialog button (`components/ui/button.tsx`, size default): 40 px high, 20 px sides, a 13 px label, semibold for
/// the filled kinds and medium for outline and ghost.
pub fn btn<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, msg: Option<M>, kind: Kind) -> button::Button<'a, M> {
    button(label_text(label, kind)).on_press_maybe(msg).padding([11.0, S5]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// [`btn`] with a 16 px icon before the label (`<Copy /> Copy link`).
pub fn btn_icon<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, label: impl text::IntoFragment<'a>, msg: Option<M>, kind: Kind) -> button::Button<'a, M> {
    let glyph = icons.handle(icon);
    let content = row![
        iced::widget::svg(glyph).width(16).height(16).style(move |t, s| {
            let b = style::button::style(Palette::of(t), kind, if s == iced::widget::svg::Status::Hovered { button::Status::Hovered } else { button::Status::Active });
            iced::widget::svg::Style { color: Some(b.text_color) }
        }),
        label_text(label, kind),
    ]
    .spacing(S2)
    .align_y(Alignment::Center);
    button(content).on_press_maybe(msg).padding([11.0, S5]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// A form field (`components/ui/input.tsx`): 40 px high, 12 px sides, 14 px text.
pub fn input<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> iced::widget::TextInput<'a, M> {
    iced::widget::text_input(placeholder, value).size(super::tokens::FS_UI).line_height(LineHeight::Absolute(20.into())).padding([10.0, S3]).style(style::input::default)
}

fn label_text<'a>(label: impl text::IntoFragment<'a>, kind: Kind) -> text::Text<'a> {
    let font = match kind {
        Kind::Outline | Kind::Ghost => fonts::MEDIUM,
        _ => fonts::SEMIBOLD,
    };
    text(label).size(FS_SM).font(font).line_height(LineHeight::Absolute(18.into()))
}

/// A dialog box: title, optional description and close button, a body that scrolls when tall, and the actions: a
/// footer band on the sidebar surface (the default), or a plain row at the end of the body ([`Dialog::inline`]).
pub struct Dialog<'a, M> {
    title: &'a str,
    description: Option<&'a str>,
    body: Vec<Element<'a, M>>,
    lead: Vec<Element<'a, M>>,
    actions: Vec<Element<'a, M>>,
    close: Option<Element<'a, M>>,
    width: f32,
    inline: bool,
    footer_gap: f32,
    panel: bool,
}

pub fn dialog<'a, M: 'a>(title: &'a str) -> Dialog<'a, M> {
    Dialog { title, description: None, body: Vec::new(), lead: Vec::new(), actions: Vec::new(), close: None, width: DIALOG_W, inline: false, footer_gap: S4, panel: false }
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

    /// A button at the start of the actions row, with the others pushed to the end (`mr-auto`).
    pub fn lead(mut self, element: impl Into<Element<'a, M>>) -> Self {
        self.lead.push(element.into());
        self
    }

    /// The actions as a plain row at the end of the body, with no footer band (dialogs whose React content draws
    /// its own button row, such as the external-link one).
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    /// An X in the header that sends `message` (the ghost icon button `dialog-host.tsx` adds to every dialog).
    pub fn close(mut self, icons: &Icons, message: M) -> Self {
        self.close = Some(
            button(container(icons.themed(Icon::X, 16.0, |p| p.muted)).center(Length::Fill))
                .on_press(message)
                .width(HIT)
                .height(HIT)
                .padding(0)
                .style(style::button::icon)
                .into(),
        );
        self
    }

    /// 600 px instead of 520.
    pub fn wide(mut self) -> Self {
        self.width = DIALOG_WIDE_W;
        self
    }

    /// Any width (the disclaimer is 680 px).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Create Channel's frame (`FRAME` in `create-channel-dialog.tsx`): 480 px on the panel surface, 16 px paddings,
    /// and a footer on the panel surface whose buttons share its width (give them `.width(Length::Fill)`).
    pub fn panel(mut self) -> Self {
        self.panel = true;
        self.width = 480.0;
        self
    }

    /// The space between the header and a footer band when there is no body: 16 px (`DialogBody`'s top), 20 px for
    /// an alert (`AlertDialogFooter className="mt-s-5"`).
    fn footer_gap(mut self, gap: f32) -> Self {
        self.footer_gap = gap;
        self
    }
}

impl<'a, M: Clone + 'a> From<Dialog<'a, M>> for Element<'a, M> {
    fn from(d: Dialog<'a, M>) -> Self {
        let mut heading =
            column![text(d.title).size(FS_HEAD).line_height(LineHeight::Absolute(24.into())).font(fonts::BOLD).style(style::text::strong)].spacing(S1);
        if let Some(desc) = d.description {
            heading = heading.push(text(desc).size(FS_SM).line_height(LineHeight::Absolute(19.into())).style(style::text::muted));
        }
        // The close button sits 4 px above and 8 px right of the header's padding (`-mt-1 -mr-2`).
        let has_close = d.close.is_some();
        let mut header = row![container(heading).width(Length::Fill).padding(Padding { top: if has_close { S1 } else { 0.0 }, ..Padding::ZERO })]
            .spacing(S4)
            .align_y(Alignment::Start);
        if let Some(close) = d.close {
            header = header.push(close);
        }
        let side = if d.panel { S4 } else { S5 };
        let header_pad = if has_close { Padding { top: side - S1, right: side - S2, bottom: 0.0, left: side } } else { Padding { top: side, right: side, bottom: 0.0, left: side } };
        let mut parts = column![container(header).padding(header_pad)];

        let has_actions = !d.actions.is_empty() || !d.lead.is_empty();
        let actions = has_actions.then(|| {
            let mut r = row(d.lead).spacing(S2).align_y(Alignment::Center);
            if !d.panel {
                r = r.push(Space::new().width(Length::Fill));
            }
            for a in d.actions {
                r = r.push(a);
            }
            r
        });
        let mut body = d.body;
        let mut footer = None;
        match actions {
            Some(a) if d.inline => body.push(a.into()),
            Some(a) if d.panel => footer = Some(container(a).padding(S4).width(Length::Fill)),
            Some(a) => footer = Some(container(a).padding([S4, S5]).width(Length::Fill).style(style::container::dialog_footer)),
            None => {}
        }
        let has_body = !body.is_empty();
        if has_body {
            let bottom = if footer.is_some() || d.panel { S4 } else { S5 };
            let body = column(body).spacing(S4).padding(Padding { top: S4, right: side, bottom, left: side });
            parts = parts.push(scrollable(body).direction(style::scroll::thin()).style(style::scroll::default));
        }
        match footer {
            Some(f) => {
                if !has_body {
                    parts = parts.push(Space::new().height(d.footer_gap));
                }
                parts = parts.push(f);
            }
            None if !has_body => parts = parts.push(Space::new().height(side)),
            None => {}
        }
        let frame = container(parts).width(d.width).max_width(d.width);
        if d.panel {
            frame
                .style(|t: &iced::Theme| iced::widget::container::Style { background: Some(iced::Background::Color(Palette::of(t).panel)), ..style::container::dialog(t) })
                .into()
        } else {
            frame.style(style::container::dialog).into()
        }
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

    /// The dialog (`dialog-host.tsx`'s alert): the title ("Please confirm" when empty), the message, and a footer band
    /// with an outline Cancel and the confirm button. Cancel, Escape and a press outside send `on_cancel`.
    pub fn layer<'a, M: Clone + 'a>(&'a self, on_confirm: impl Fn(A) -> M, on_cancel: M) -> Layer<'a, M> {
        let confirm = btn(self.confirm.as_str(), Some(on_confirm(self.action.clone())), if self.danger { Kind::Danger } else { Kind::Primary });
        let cancel = btn("Cancel", Some(on_cancel.clone()), Kind::Outline);
        let title = if self.title.is_empty() { "Please confirm" } else { self.title.as_str() };
        let content = dialog(title).description(self.body.as_str()).action(cancel).action(confirm).footer_gap(S5);
        Layer::new(content, Some(on_cancel))
    }
}
