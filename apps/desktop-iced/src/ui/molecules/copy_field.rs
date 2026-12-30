//! Molecule: a read-only value (`font-mono text-meta`) and an outline Copy button with its icon.

use iced::widget::row;
use iced::{Alignment, Element, Length};

use crate::ui::atoms::{btn_icon, input, ButtonKind};
use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::tokens::{FS_META, S2};

/// `on_copy` is sent by the button (the app puts `value` on the clipboard and says so).
pub fn copy_field<'a, M: Clone + 'a>(icons: &Icons, value: &'a str, on_copy: M) -> Element<'a, M> {
    row![input("", value).font(fonts::MONO).size(FS_META).width(Length::Fill), btn_icon(icons, Icon::Copy, "Copy", Some(on_copy), ButtonKind::Outline),]
        .spacing(S2)
        .align_y(Alignment::Center)
        .into()
}
