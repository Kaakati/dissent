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

/// A side column's title: 17 px bold on 24, strong (the transfers page's Storage, the friends page's Active Now).
pub fn column_title<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(17).line_height(lh(24.0)).font(fonts::BOLD).style(style::text::strong)
}

/// A code to read out loud: 28 px bold monospace on 36, strong (the recovery code).
pub fn code_display<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(28).line_height(lh(36.0)).font(iced::Font { weight: iced::font::Weight::Bold, ..fonts::MONO }).style(style::text::strong)
}

/// A welcome headline: 51 px bold on 60, strong (the first-run story's "You are your key").
pub fn hero<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(51).line_height(lh(60.0)).font(fonts::BOLD).style(style::text::strong)
}

/// The paragraph under a [`hero`]: 17 px on 28, muted.
pub fn lead<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(17).line_height(lh(28.0)).style(style::text::muted)
}

/// A full-page step's headline: 29 px bold on 38, strong (the first run's "Your recovery phrase").
pub fn display<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(29).line_height(lh(38.0)).font(fonts::BOLD).style(style::text::strong)
}

/// A call dialog's headline: 25 px bold on 32, strong (the incoming call's caller, the lobby's "Join the call?").
pub fn headline<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(25).line_height(lh(32.0)).font(fonts::BOLD).style(style::text::strong)
}

/// The settings address rows' value size (`text-[15px]`), off the type scale.
const FS_ADDRESS: f32 = 15.0;
/// The DM profile panel's name size (`text-[18px]`), off the type scale.
const FS_PANEL_NAME: f32 = 18.0;

/// An address to read and compare: 15 px monospace, strong (Settings' User and Device address rows).
pub fn address_mono<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_ADDRESS).font(fonts::MONO).style(style::text::strong)
}

/// A person's name at the top of the DM profile panel: 18 px semibold on 24; the caller sets the ink (the profile's
/// own colours or the palette's).
pub fn panel_name<'a>(t: impl text::IntoFragment<'a>) -> Text<'a> {
    text(t).size(FS_PANEL_NAME).line_height(lh(24.0)).font(fonts::SEMIBOLD)
}

/// A step of the type scale (the `--fs-*` tokens).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// 10 px.
    Tiny,
    /// 11 px.
    Meta,
    /// 12 px.
    Caption,
    /// 13 px.
    Sm,
    /// 14 px, the UI default.
    Ui,
    /// 16 px.
    Body,
    /// 19 px.
    Head,
    /// 23 px.
    Title,
}

impl Scale {
    /// The step's size in logical pixels.
    pub fn px(self) -> f32 {
        use crate::ui::tokens::{FS_CAPTION, FS_TINY};
        match self {
            Scale::Tiny => FS_TINY,
            Scale::Meta => FS_META,
            Scale::Caption => FS_CAPTION,
            Scale::Sm => FS_SM,
            Scale::Ui => FS_UI,
            Scale::Body => FS_BODY,
            Scale::Head => FS_HEAD,
            Scale::Title => FS_TITLE,
        }
    }
}

/// A face of the app's font.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
    /// The monospace face (code, keys, addresses).
    Mono,
}

impl Weight {
    pub fn font(self) -> iced::Font {
        match self {
            Weight::Regular => fonts::SANS,
            Weight::Medium => fonts::MEDIUM,
            Weight::Semibold => fonts::SEMIBOLD,
            Weight::Bold => fonts::BOLD,
            Weight::Mono => fonts::MONO,
        }
    }
}

/// The colour role of a run of text, from the palette.
#[derive(Clone, Copy, Debug)]
pub enum Tone {
    Body,
    Strong,
    Muted,
    Faint,
    Accent,
    Danger,
    Success,
    Warn,
    Link,
    /// The palette role `pick` (a member's name in their role's colour).
    Of(fn(&crate::ui::palette::Palette) -> iced::Color),
    /// A colour computed from the palette or a user's choice (an author's colour, a profile's ink).
    Color(iced::Color),
}

impl Tone {
    /// This tone's colour in palette `p`.
    pub fn color(self, p: &crate::ui::palette::Palette) -> iced::Color {
        match self {
            Tone::Body => p.text,
            Tone::Strong => p.text_strong,
            Tone::Muted => p.muted,
            Tone::Faint => p.faint,
            Tone::Accent => p.accent_text,
            Tone::Danger => p.danger_text,
            Tone::Success => p.success_text,
            Tone::Warn => p.warn,
            Tone::Link => p.link,
            Tone::Of(pick) => pick(p),
            Tone::Color(c) => c,
        }
    }
}

/// Text at step `scale` of the type scale, regular, in the inherited colour. Set the face and colour with
/// [`Typeset`]: `label(name, Scale::Ui).weight(Weight::Medium).tone(Tone::Strong)`.
pub fn label<'a>(t: impl text::IntoFragment<'a>, scale: Scale) -> Text<'a> {
    text(t).size(scale.px())
}

/// A run of rich text (for `rich_text`) at step `scale` in face `weight` and colour `tone`, read from palette `p`
/// (a span has no theme of its own).
pub fn span<'a, L>(t: impl text::IntoFragment<'a>, scale: Scale, weight: Weight, tone: Tone, p: &crate::ui::palette::Palette) -> text::Span<'a, L> {
    text::Span::new(t).size(scale.px()).font(weight.font()).color(tone.color(p))
}

/// The face and colour of a [`label`], from the font and palette only.
pub trait Typeset: Sized {
    fn weight(self, w: Weight) -> Self;
    fn tone(self, t: Tone) -> Self;
}

impl<'a> Typeset for Text<'a> {
    fn weight(self, w: Weight) -> Self {
        self.font(w.font())
    }
    fn tone(self, t: Tone) -> Self {
        self.style(move |theme| text::Style { color: Some(t.color(crate::ui::palette::Palette::of(theme))) })
    }
}

/// A paragraph of [`span`]s.
pub fn rich<'a, L: Clone + 'a, M: 'a>(spans: Vec<text::Span<'a, L>>) -> text::Rich<'a, L, M, iced::Theme, iced::Renderer> {
    iced::widget::rich_text(spans)
}

/// Text at `px`, off the type scale: a message body's markdown sizes (15 px paragraphs, 24/20/17 px headings) that
/// `chat.css` sets apart from the UI's steps. Everything else uses [`label`].
pub fn prose<'a>(t: impl text::IntoFragment<'a>, px: f32) -> Text<'a> {
    text(t).size(px)
}

/// The face of a run of chat markdown: iced's default family, or monospace for code, bold and italic as marked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marked {
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
}

impl Marked {
    /// The font of this face.
    pub fn font(self) -> iced::Font {
        let mut f = if self.mono { iced::Font::MONOSPACE } else { iced::Font::DEFAULT };
        if self.bold {
            f.weight = iced::font::Weight::Bold;
        }
        if self.italic {
            f.style = iced::font::Style::Italic;
        }
        f
    }
}

/// A run of chat markdown in face `face`, at its paragraph's size and colour; the caller adds underline, strike,
/// colour, a background and a link on the [`text::Span`].
pub fn marked<'a, L>(t: impl text::IntoFragment<'a>, face: Marked) -> text::Span<'a, L> {
    text::Span::new(t).font(face.font())
}

/// A paragraph of runs at step `scale`; its face and colour come from [`Typeset`], and a run without its own takes
/// them (the dialogs' sentences with a bold name in them).
pub fn rich_at<'a, L: Clone + 'static, M: 'a>(spans: Vec<text::Span<'a, L>>, scale: Scale) -> text::Rich<'a, L, M, iced::Theme, iced::Renderer> {
    iced::widget::rich_text(spans).size(scale.px())
}

impl<'a, L: Clone + 'static, M> Typeset for text::Rich<'a, L, M, iced::Theme, iced::Renderer> {
    fn weight(self, w: Weight) -> Self {
        self.font(w.font())
    }
    fn tone(self, t: Tone) -> Self {
        self.style(move |theme| text::Style { color: Some(t.color(crate::ui::palette::Palette::of(theme))) })
    }
}

/// A run of a [`rich_at`] paragraph in the paragraph's own size, face and colour.
pub fn run<'a, L>(t: impl text::IntoFragment<'a>) -> text::Span<'a, L> {
    text::Span::new(t)
}

/// [`run`] in face `w` (a bold name inside a sentence).
pub fn run_in<'a, L>(t: impl text::IntoFragment<'a>, w: Weight) -> text::Span<'a, L> {
    text::Span::new(t).font(w.font())
}

/// [`label`] in the italic of face `w` (a deleted message, a delivery note).
pub fn italic<'a>(t: impl text::IntoFragment<'a>, scale: Scale, w: Weight) -> Text<'a> {
    label(t, scale).font(iced::Font { style: iced::font::Style::Italic, ..w.font() })
}

/// An emoji as text at `px`, off the type scale (the picker's 21 px cells, a reaction chip's 15 px).
pub fn emoji<'a>(t: impl text::IntoFragment<'a>, px: f32) -> Text<'a> {
    text(t).size(px)
}
