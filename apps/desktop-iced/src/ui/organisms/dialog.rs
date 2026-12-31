//! Organism: dialogs (`components/ui/dialog.tsx`, `alert-dialog.tsx`): the [`Dialog`] frame, the [`Confirm`] question
//! and the [`Layer`] a dialog is pushed as. The host that stacks layers over the app is the
//! `templates::overlays::host` template.

use iced::widget::text::LineHeight;
use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::atoms::{btn, icon_button, ButtonKind as Kind};
use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::squeeze::Squeeze;
use crate::ui::style;
use crate::ui::tokens::{DIALOG_W, DIALOG_WIDE_W, FS_HEAD, FS_SM, S1, S2, S4, S5};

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
        self.close = Some(icon_button(icons, Icon::X, Some(message), Kind::Icon).into());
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
        let mut parts: Vec<Element<'a, M>> = vec![container(header).padding(header_pad).into()];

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
        // The body scrolls in what the header and footer leave, so the footer's buttons always stay on screen.
        let mut flex = usize::MAX;
        let has_body = !body.is_empty();
        if has_body {
            let bottom = if footer.is_some() || d.panel { S4 } else { S5 };
            let body = column(body).spacing(S4).padding(Padding { top: S4, right: side, bottom, left: side });
            flex = parts.len();
            parts.push(scrollable(body).direction(style::scroll::thin()).style(style::scroll::default).into());
        }
        match footer {
            Some(f) => {
                if !has_body {
                    parts.push(Space::new().height(d.footer_gap).into());
                }
                parts.push(f.into());
            }
            None if !has_body => parts.push(Space::new().height(side).into()),
            None => {}
        }
        let parts = Squeeze::new(parts, flex);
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
