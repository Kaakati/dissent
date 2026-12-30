//! Molecule: a filled tab (the Friends page's Online, All, Pending, Blocked): 36 px, 12 px sides, a 14 px medium label
//! and an optional accent count; the selected tab has the selected tint.

use iced::widget::{container, row, text};
use iced::{Alignment, Element};

use crate::ui::atoms::{button_with, pill, ButtonKind, Pill};
use crate::ui::fonts;
use crate::ui::tokens::{BTN_SM_H, FS_UI, S2, S3};

pub fn tab<'a, M: Clone + 'a>(label: &'a str, count: Option<String>, selected: bool, msg: M) -> Element<'a, M> {
    let label = text(label).size(FS_UI).font(fonts::MEDIUM);
    let content: Element<'a, M> = match count {
        Some(n) => row![label, pill(n, Pill::Accent)].spacing(S2).align_y(Alignment::Center).into(),
        None => label.into(),
    };
    button_with(container(content).center_y(BTN_SM_H), ButtonKind::Tab { selected }).height(BTN_SM_H).padding([0.0, S3]).on_press(msg).into()
}
