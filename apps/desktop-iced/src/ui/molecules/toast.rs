//! Molecule: one toast card (`toaster.tsx`): a mark, the message and its link-styled actions on the menu surface.
//! The stack, its timers and its messages are the `organisms::toast` organism.

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element};

use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style;
use crate::ui::tokens::{FS_SM, ICON_SM, S1, S2, S3, S4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
}

/// A card as wide as its text (the stack caps it at 360 px); each action is a label and the message it sends.
pub fn toast_card<'a, M: Clone + 'a>(icons: &Icons, kind: ToastKind, message: &'a str, actions: Vec<(&'a str, M)>) -> Element<'a, M> {
    let glyph = match kind {
        ToastKind::Info => icons.themed(Icon::Info, ICON_SM, |p| p.link),
        ToastKind::Error => icons.themed(Icon::CircleAlert, ICON_SM, |p| p.danger_text),
    };
    let words = text(message).size(FS_SM).style(if kind == ToastKind::Error { style::text::strong } else { style::text::body });
    let mut line = row![container(glyph).padding([2.0, 0.0]), words].spacing(S2).align_y(Alignment::Start);
    if !actions.is_empty() {
        let actions = actions.into_iter().map(|(label, msg)| {
            button(text(label).size(FS_SM).font(fonts::SEMIBOLD).style(style::text::accent)).on_press(msg).padding(0).style(style::button::link).into()
        });
        line = line.push(column(actions).spacing(S1).align_x(Alignment::End));
    }
    container(line).padding([S3, S4]).style(style::container::toast).into()
}
