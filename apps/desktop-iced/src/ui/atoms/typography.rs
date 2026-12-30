//! Atoms: the text styles of the type scale. Each returns iced's `Text` so the caller can still set width, wrapping
//! or alignment; the size, line height, weight and colour come from here.

use iced::widget::text;
use iced::widget::text::{LineHeight, Text};

use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_BODY, FS_HEAD, FS_META, FS_SM, FS_TITLE, FS_UI};

/// A fixed line height of `px` logical pixels (the `--lh-*` tokens).
pub fn lh(px: f32) -> LineHeight {
    LineHeight::Absolute(px.into())
}

/// A page title: 23 px bold, strong.
pub fn title<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_TITLE).font(fonts::BOLD).style(style::text::strong)
}

/// A dialog or section heading: 19 px bold on 24, strong.
pub fn heading<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_HEAD).line_height(lh(24.0)).font(fonts::BOLD).style(style::text::strong)
}

/// UI text: 14 px on 20 in the body colour.
pub fn body<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_UI).line_height(lh(20.0)).style(style::text::body)
}

/// Secondary text: 13 px on 19, muted (descriptions, hints under a control).
pub fn muted<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_SM).line_height(lh(19.0)).style(style::text::muted)
}

/// Large text: 16 px on 22, strong (the update dialog's paragraphs).
pub fn body_lg<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_BODY).line_height(lh(22.0)).style(style::text::strong)
}

/// [`body_lg`], muted.
pub fn muted_lg<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_BODY).line_height(lh(22.0)).style(style::text::muted)
}

/// A small-caps label: the text upper-cased, 11 px semibold on 16, muted (field labels, section titles).
pub fn overline<'a>(t: &str) -> Text<'a> {
    text(t.to_uppercase()).size(FS_META).line_height(lh(16.0)).font(fonts::SEMIBOLD).style(style::text::muted)
}

/// [`overline`] on the font's own line height (1.3), for dense tables and forms (the files pages' column heads and
/// field labels).
pub fn overline_compact<'a>(t: &str) -> Text<'a> {
    text(t.to_uppercase()).size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted)
}

/// [`muted`] on the font's own line height (1.3) (the files pages' notes and hints).
pub fn muted_compact<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_SM).style(style::text::muted)
}

/// Code and keys: 11 px monospace.
pub fn mono<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_META).font(fonts::MONO)
}
