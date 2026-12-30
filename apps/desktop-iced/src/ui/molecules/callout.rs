//! Molecule: a note with a mark (`Callout` in `gate.tsx`): panel fill, border, 8 px radius, 16 x 14 padding, a 16 px
//! circle-alert and 14 px text. The danger kind is the compact inline alert (`external-link.tsx`): danger tint and
//! edge, 6 px radius, 12 x 8 padding, 13 px strong text.

use iced::widget::{container, row, text};
use iced::{Element, Length, Padding, Theme};

use crate::ui::atoms::lh;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::style;
use crate::ui::tokens::{FS_SM, FS_UI, ICON_SM, S1, S2, S3, S4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutKind {
    /// An accent mark and muted text.
    Info,
    /// The mark and the text in the warning colour.
    Warn,
    /// A safety reminder: an accent shield and body text, 12 px padding top and bottom (the approve-recovery note).
    Safety,
    /// A danger mark and strong text on the danger tint, inside a danger edge.
    Danger,
}

pub fn callout<'a, M: 'a>(icons: &Icons, kind: CalloutKind, body: impl text::IntoFragment<'a>) -> Element<'a, M> {
    let (size, line) = if kind == CalloutKind::Danger { (FS_SM, 18.0) } else { (FS_UI, 20.0) };
    let body = text(body)
        .size(size)
        .line_height(lh(line))
        .style(move |t: &Theme| {
            let p = Palette::of(t);
            text::Style {
                color: Some(match kind {
                    CalloutKind::Info => p.muted,
                    CalloutKind::Safety => p.text,
                    CalloutKind::Warn => p.warn,
                    CalloutKind::Danger => p.text_strong,
                }),
            }
        })
        .width(Length::Fill);
    callout_with(icons, kind, body)
}

/// [`callout`] around any body (rich text with bold names, say); the body brings its own text style.
pub fn callout_with<'a, M: 'a>(icons: &Icons, kind: CalloutKind, body: impl Into<Element<'a, M>>) -> Element<'a, M> {
    let tone = move |p: &Palette| match kind {
        CalloutKind::Info | CalloutKind::Safety => p.accent_text,
        CalloutKind::Warn => p.warn,
        CalloutKind::Danger => p.danger_text,
    };
    if kind == CalloutKind::Danger {
        let mark = container(icons.themed(Icon::CircleAlert, ICON_SM, tone)).padding(Padding { top: 1.0, ..Padding::ZERO });
        return container(row![mark, body.into()].spacing(S2)).padding([S2, S3]).width(Length::Fill).style(style::container::danger_note).into();
    }
    let (icon, pad_y) = if kind == CalloutKind::Safety { (Icon::ShieldAlert, S3) } else { (Icon::CircleAlert, 14.0) };
    let mark = container(icons.themed(icon, ICON_SM, tone)).padding(Padding { top: S1 / 2.0, ..Padding::ZERO });
    container(row![mark, body.into()].spacing(S3)).padding([pad_y, S4]).width(Length::Fill).style(style::container::card).into()
}
