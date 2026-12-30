//! Molecule: a note with a mark (`Callout` in `gate.tsx`): panel fill, border, 8 px radius, 16 x 14 padding, a 16 px
//! circle-alert and 14 px text.

use iced::widget::{container, row, text};
use iced::{Element, Length, Padding, Theme};

use crate::ui::atoms::lh;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::style;
use crate::ui::tokens::{FS_UI, ICON_SM, S1, S3, S4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutKind {
    /// An accent mark and muted text.
    Info,
    /// The mark and the text in the warning colour.
    Warn,
}

pub fn callout<'a, M: 'a>(icons: &Icons, kind: CalloutKind, body: impl text::IntoFragment<'a>) -> Element<'a, M> {
    let warn = kind == CalloutKind::Warn;
    let mark = container(icons.themed(Icon::CircleAlert, ICON_SM, move |p| if warn { p.warn } else { p.accent_text })).padding(Padding { top: S1 / 2.0, ..Padding::ZERO });
    let body = text(body)
        .size(FS_UI)
        .line_height(lh(20.0))
        .style(move |t: &Theme| {
            let p = Palette::of(t);
            text::Style { color: Some(if warn { p.warn } else { p.muted }) }
        })
        .width(Length::Fill);
    container(row![mark, body].spacing(S3)).padding([14.0, S4]).width(Length::Fill).style(style::container::card).into()
}
