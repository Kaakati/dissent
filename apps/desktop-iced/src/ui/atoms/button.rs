//! Atom: buttons (`components/ui/button.tsx`). Every kind of [`ButtonKind`] (primary, secondary, outline, ghost,
//! danger, icon, link) at the default size, with or without a leading icon, and the 32 px square icon button.

use iced::widget::text::LineHeight;
use iced::widget::{button, container, row, svg, text};
use iced::{Alignment, Background, Border, Element, Length};

use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::{Palette, ON_MEDIA};
use crate::ui::style;
use crate::ui::tokens::{FS_SM, FS_UI, HIT, ICON_SM, R3, S2, S3, S5};

/// A round call control's glyph.
const ICON_ROUND: f32 = 28.0;

/// The button kinds (`variant` in `button.tsx`).
pub use crate::ui::style::button::Button as ButtonKind;
/// The round call controls' looks ([`ButtonKind::Round`]).
pub use crate::ui::style::button::Round;

/// A button (size default): 40 px high, 20 px sides, a 13 px label, semibold for the filled kinds and medium for
/// outline and ghost. `None` draws it disabled.
pub fn btn<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    button(label_text(label, kind)).on_press_maybe(msg).padding([11.0, S5]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// [`btn`] with a 16 px icon before the label (`<Copy /> Copy link`), the icon in the label's colour.
pub fn btn_icon<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, label: impl text::IntoFragment<'a>, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    let glyph = icons.handle(icon);
    let content = row![
        svg(glyph).width(ICON_SM).height(ICON_SM).style(move |t, s| {
            let b = style::button::style(Palette::of(t), kind, if s == svg::Status::Hovered { button::Status::Hovered } else { button::Status::Active });
            svg::Style { color: Some(b.text_color) }
        }),
        label_text(label, kind),
    ]
    .spacing(S2)
    .align_y(Alignment::Center);
    button(content).on_press_maybe(msg).padding([11.0, S5]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}


/// A 32 px square button holding a muted 16 px icon (`size="icon"`): [`ButtonKind::Icon`] (4 px corners) or
/// [`ButtonKind::Ghost`] (8 px).
pub fn icon_button<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    button(container(icons.themed(icon, ICON_SM, |p| p.muted)).center(Length::Fill))
        .on_press_maybe(msg)
        .width(HIT)
        .height(HIT)
        .padding(0)
        .style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// A button of `kind` around any `content`, for a size [`btn`] doesn't draw (a 32 px Join, a segment, a tile). The
/// caller sets the padding, size and handler.
pub fn button_with<'a, M: Clone + 'a>(content: impl Into<Element<'a, M>>, kind: ButtonKind) -> button::Button<'a, M> {
    button(content).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// A key to bind around any `content` (Push to Talk's key): the field fill and edge, accent text and edge while
/// `waiting` for a key. The caller sets the padding, size and handler.
pub fn key_bind_button<'a, M: Clone + 'a>(content: impl Into<Element<'a, M>>, waiting: bool) -> button::Button<'a, M> {
    button(content).style(style::button::key_bind(waiting))
}

/// A bordered option row around any `content` (Create Channel's Text and Voice): 8 px corners, a 1 px edge, the
/// elevated fill while hovered. The caller sets the padding, size and handler.
pub fn option_card<'a, M: Clone + 'a>(content: impl Into<Element<'a, M>>) -> button::Button<'a, M> {
    button(content).style(style::button::option_card)
}

/// A round call control, `w` by `h`, with a 28 px glyph in the look's ink (`call-controls.tsx`, `incoming.tsx`).
/// `None` draws it at half strength.
pub fn round_button<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, msg: Option<M>, look: Round, w: f32, h: f32) -> button::Button<'a, M> {
    let kind = ButtonKind::Round(look);
    let glyph = icons.themed(icon, ICON_ROUND, move |p| style::button::style(p, kind, button::Status::Active).text_color);
    button(container(glyph).center(Length::Fill)).on_press_maybe(msg).width(w).height(h).padding(0).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// A 32 px dark button over a video ([`ButtonKind::Overlay`]) with a white 16 px glyph.
pub fn overlay_button<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, msg: M) -> button::Button<'a, M> {
    button(icons.view(icon, ICON_SM, ON_MEDIA)).on_press(msg).width(HIT).height(HIT).padding(S2).style(move |t, s| style::button::style(Palette::of(t), ButtonKind::Overlay, s))
}

fn label_text<'a>(label: impl text::IntoFragment<'a>, kind: ButtonKind) -> text::Text<'a> {
    let font = match kind {
        ButtonKind::Outline | ButtonKind::Ghost | ButtonKind::DangerOutline => fonts::MEDIUM,
        _ => fonts::SEMIBOLD,
    };
    text(label).size(FS_SM).font(font).line_height(LineHeight::Absolute(18.into()))
}

/// A small button (`size="sm"`): 6 by 12 px padding around a 13 px medium label, for row and toolbar actions (Jump,
/// Remove, Dismiss). `None` draws it disabled.
pub fn btn_sm<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    button(text(label).size(FS_SM).font(fonts::MEDIUM)).on_press_maybe(msg).padding([6.0, S3]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// A large button (`size="lg"`): 10 by 20 px padding around a 14 px semibold label, a page's one call to action
/// (Download).
pub fn btn_lg<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    button(text(label).size(FS_UI).font(fonts::SEMIBOLD)).on_press_maybe(msg).padding([10.0, S5]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// One of a set of choices drawn as outline buttons (`variant="outline"`, `aria-pressed`): `height` px, 12 px sides, a
/// 14 px semibold label, 6 px corners; the chosen one has the selected fill and an accent edge.
pub fn btn_choice<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, pressed: bool, msg: Option<M>, height: f32) -> button::Button<'a, M> {
    button(container(text(label).size(FS_UI).font(fonts::SEMIBOLD)).center_y(Length::Fill)).height(height).padding([0.0, S3]).on_press_maybe(msg).style(move |t, status| {
        let p = Palette::of(t);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if pressed { Some(Background::Color(p.selected)) } else { hovered.then_some(Background::Color(p.hover)) },
            text_color: p.text_strong,
            border: Border { color: if pressed { p.accent } else { p.border }, width: 1.0, radius: R3.into() },
            ..Default::default()
        }
    })
}

/// A square (or, with [`ButtonKind::Round`], round) button holding one glyph: by default 32 px with a muted 16 px
/// glyph, as [`icon_button`]. `.size` sets the box, `.glyph` the glyph's size and colour role.
pub struct IconButton<'a, M> {
    glyph: svg::Svg<'a>,
    px: f32,
    kind: ButtonKind,
    msg: Option<M>,
}

impl<'a, M: Clone + 'a> IconButton<'a, M> {
    pub fn new(icons: &Icons, icon: Icon, kind: ButtonKind) -> Self {
        Self { glyph: icons.themed(icon, ICON_SM, |p| p.muted), px: HIT, kind, msg: None }
    }

    /// The glyph at `size` px in the palette role `color` (the user panel's 20 px controls).
    pub fn glyph(mut self, icons: &Icons, icon: Icon, size: f32, color: fn(&Palette) -> iced::Color) -> Self {
        self.glyph = icons.themed(icon, size, color);
        self
    }

    /// The glyph at `size` px in the kind's label colour, hovered while the pointer is on it (the composer's Send goes
    /// white on its accent fill).
    pub fn glyph_ink(mut self, icons: &Icons, icon: Icon, size: f32) -> Self {
        let kind = self.kind;
        self.glyph = svg(icons.handle(icon)).width(size).height(size).style(move |t, s| {
            let b = style::button::style(Palette::of(t), kind, if s == svg::Status::Hovered { button::Status::Hovered } else { button::Status::Active });
            svg::Style { color: Some(b.text_color) }
        });
        self
    }

    /// The box's side.
    pub fn size(mut self, px: f32) -> Self {
        self.px = px;
        self
    }

    pub fn on_press(mut self, msg: M) -> Self {
        self.msg = Some(msg);
        self
    }

    pub fn into_button(self) -> button::Button<'a, M> {
        let kind = self.kind;
        button(container(self.glyph).center(Length::Fill)).on_press_maybe(self.msg).width(self.px).height(self.px).padding(0).style(move |t, s| style::button::style(Palette::of(t), kind, s))
    }
}

impl<'a, M: Clone + 'a> From<IconButton<'a, M>> for Element<'a, M> {
    fn from(b: IconButton<'a, M>) -> Self {
        b.into_button().into()
    }
}

/// A toggle chip (a file type to allow): 4 by 12 px padding around a 13 px label, fully rounded with a 1 px edge; on,
/// it has the selected fill, an accent edge and strong text.
pub fn chip_button<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, on: bool, msg: M) -> button::Button<'a, M> {
    button(text(label).size(FS_SM)).on_press(msg).padding([4.0, S3]).style(move |theme, status| {
        let p = Palette::of(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (on || hovered).then_some(Background::Color(if on { p.selected } else { p.hover })),
            text_color: if on { p.text_strong } else { p.muted },
            border: Border { color: if on { p.accent } else { p.border }, width: 1.0, radius: crate::ui::tokens::PILL.into() },
            ..Default::default()
        }
    })
}

/// The compact size of [`btn`] and [`btn_icon`] (the settings pages' `size="sm"`, `h-9 px-3.5`): 36 px high, 14 px
/// sides, the same 13 px label. `btn(..).compact()`.
pub trait Compact {
    fn compact(self) -> Self;
}

impl<'a, M: Clone + 'a> Compact for button::Button<'a, M> {
    fn compact(self) -> Self {
        self.padding([9.0, 14.0])
    }
}
