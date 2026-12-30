//! Style functions for iced's widgets, matching `components/ui/*.tsx` and `chat.css`.
//!
//! Each widget kind has a function that takes the [`Palette`] (`button::style(p, Button::Primary, status)`), and
//! shorthands with iced's `Fn(&Theme, Status)` shape that look the palette up from the theme
//! (`button(..).style(style::button::primary)`), so a view needs no captured palette.

use iced::{border, Background, Border, Color, Shadow, Theme};

use super::palette::Palette;
use super::tokens::{PILL, R1, R2};

fn bg(c: Color) -> Option<Background> {
    Some(Background::Color(c))
}

fn dim(c: Color) -> Color {
    c.scale_alpha(0.5)
}

pub mod button {
    use iced::widget::button::{Status, Style};

    use super::*;

    /// The React `Button` variants (`default` is [`Button::Primary`], `destructive` is [`Button::Danger`]), plus the
    /// app's flat rows: list rows, menu rows and tabs.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Button {
        /// Accent fill, white label: the main action of a dialog or page.
        Primary,
        /// Elevated fill.
        Secondary,
        /// A strong 1 px edge on no fill.
        Outline,
        /// No fill until hovered; muted label.
        Ghost,
        /// Danger fill, white label.
        Danger,
        /// A 32 px square icon button: muted glyph, hover tint.
        Icon,
        /// Link-coloured text, no box.
        Link,
        /// A sidebar row: transparent, hover tint, selected tint.
        Row { selected: bool },
        /// A tab (Friends, Transfers, Files): selected tint and strong text when on.
        Tab { selected: bool },
        /// A context-menu row: accent (or danger) fill while highlighted.
        MenuRow { highlighted: bool, danger: bool },
    }

    pub fn style(p: &Palette, kind: Button, status: Status) -> Style {
        let hovered = matches!(status, Status::Hovered | Status::Pressed);
        let pressed = status == Status::Pressed;
        let (fill, text, edge, radius) = match kind {
            Button::Primary => {
                (Some(if pressed { p.accent_active } else if hovered { p.accent_hover } else { p.accent }), p.on_accent, None, R2)
            }
            Button::Danger => (Some(if hovered { p.danger_hover } else { p.danger }), p.on_accent, None, R2),
            Button::Secondary => (Some(if hovered { p.elevated_hover } else { p.elevated }), p.text_strong, None, R2),
            Button::Outline => (hovered.then_some(p.hover), p.text_strong, Some(p.border_strong), R2),
            Button::Ghost => (hovered.then_some(p.hover), if hovered { p.text } else { p.muted }, None, R2),
            Button::Icon => (hovered.then_some(p.hover), if hovered { p.text } else { p.muted }, None, R1),
            Button::Link => (None, if hovered { p.link_hover } else { p.link }, None, 0.0),
            Button::Row { selected } => (
                if selected { Some(p.selected) } else { hovered.then_some(p.hover) },
                if selected { p.text_strong } else if hovered { p.text } else { p.muted },
                None,
                R2,
            ),
            Button::Tab { selected } => (
                if selected { Some(p.selected) } else { hovered.then_some(p.hover) },
                if selected { p.text_strong } else if hovered { p.text } else { p.muted },
                None,
                R2,
            ),
            Button::MenuRow { highlighted, danger } => match (highlighted, danger) {
                (true, false) => (Some(p.accent), p.on_accent, None, R3),
                (true, true) => (Some(p.danger), p.on_accent, None, R3),
                (false, false) => (None, p.text, None, R3),
                (false, true) => (None, p.danger_text, None, R3),
            },
        };
        let disabled = status == Status::Disabled;
        Style {
            background: fill.map(|c| if disabled { dim(c) } else { c }).and_then(bg),
            text_color: if disabled { dim(text) } else { text },
            border: Border { color: edge.unwrap_or(Color::TRANSPARENT), width: if edge.is_some() { 1.0 } else { 0.0 }, radius: radius.into() },
            shadow: Shadow::default(),
            snap: true,
        }
    }

    use super::super::tokens::R3;

    fn with(kind: Button) -> impl Fn(&Theme, Status) -> Style {
        move |theme, status| style(Palette::of(theme), kind, status)
    }

    pub fn primary(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), Button::Primary, status)
    }
    pub fn secondary(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), Button::Secondary, status)
    }
    pub fn outline(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), Button::Outline, status)
    }
    pub fn ghost(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), Button::Ghost, status)
    }
    pub fn danger(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), Button::Danger, status)
    }
    pub fn icon(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), Button::Icon, status)
    }
    pub fn link(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), Button::Link, status)
    }
    pub fn row(selected: bool) -> impl Fn(&Theme, Status) -> Style {
        with(Button::Row { selected })
    }
    pub fn tab(selected: bool) -> impl Fn(&Theme, Status) -> Style {
        with(Button::Tab { selected })
    }
    pub fn menu_row(highlighted: bool, danger: bool) -> impl Fn(&Theme, Status) -> Style {
        with(Button::MenuRow { highlighted, danger })
    }
}

pub mod input {
    use iced::widget::text_input::{Status, Style};

    use super::*;

    /// The field: input fill, 1 px input edge, 8 px radius; a 2 px accent edge while focused.
    pub fn style(p: &Palette, status: Status) -> Style {
        let focused = matches!(status, Status::Focused { .. });
        let disabled = status == Status::Disabled;
        Style {
            background: Background::Color(if disabled { dim(p.input) } else { p.input }),
            border: Border {
                color: if focused { p.accent } else { p.input_border },
                width: if focused { 2.0 } else { 1.0 },
                radius: R2.into(),
            },
            icon: p.muted,
            placeholder: p.muted,
            value: if disabled { dim(p.text_strong) } else { p.text_strong },
            selection: p.accent.scale_alpha(0.4),
        }
    }

    pub fn default(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), status)
    }

    /// The header search (`.search`): the field on the rail colour with a 1 px border edge that stays while focused.
    pub fn search(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        Style { background: Background::Color(p.rail), border: Border { color: p.border, width: 1.0, radius: R2.into() }, ..style(p, status) }
    }

    /// The same field for iced's multi-line `text_editor` (the composer, descriptions).
    pub fn editor(theme: &Theme, status: iced::widget::text_editor::Status) -> iced::widget::text_editor::Style {
        use iced::widget::text_editor::Status as E;
        let status = match status {
            E::Active => Status::Active,
            E::Hovered => Status::Hovered,
            E::Focused { is_hovered } => Status::Focused { is_hovered },
            E::Disabled => Status::Disabled,
        };
        let s = style(Palette::of(theme), status);
        iced::widget::text_editor::Style {
            background: s.background,
            border: s.border,
            placeholder: s.placeholder,
            value: s.value,
            selection: s.selection,
        }
    }
}

pub mod toggle {
    use iced::widget::toggler::{Status, Style};

    use super::*;

    /// The switch (`PrivateSwitch`): elevated track with a 1 px edge and a muted knob; accent track and a white knob
    /// when on. Use with `toggler(on).size(20.0)` for its 40 x 20 track.
    pub fn style(p: &Palette, status: Status) -> Style {
        let (on, hovered, disabled) = match status {
            Status::Active { is_toggled } => (is_toggled, false, false),
            Status::Hovered { is_toggled } => (is_toggled, true, false),
            Status::Disabled { is_toggled } => (is_toggled, false, true),
        };
        let track = match (on, hovered) {
            (true, false) => p.accent,
            (true, true) => p.accent_hover,
            (false, false) => p.elevated,
            (false, true) => p.elevated_hover,
        };
        let knob = if on { p.on_accent } else { p.muted };
        let alpha = |c: Color| if disabled { c.scale_alpha(0.6) } else { c };
        Style {
            background: Background::Color(alpha(track)),
            background_border_width: if on { 0.0 } else { 1.0 },
            background_border_color: p.border,
            foreground: Background::Color(alpha(knob)),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: Some(p.text_strong),
            border_radius: None,
            padding_ratio: 0.2,
        }
    }

    pub fn default(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), status)
    }
}

pub mod checkbox {
    use iced::widget::checkbox::{Status, Style};

    use super::*;

    /// A box with a 2 px muted edge; accent fill and a white tick when checked (the menu's checkbox rows).
    pub fn style(p: &Palette, status: Status) -> Style {
        let (checked, hovered, disabled) = match status {
            Status::Active { is_checked } => (is_checked, false, false),
            Status::Hovered { is_checked } => (is_checked, true, false),
            Status::Disabled { is_checked } => (is_checked, false, true),
        };
        let edge = if checked { p.accent } else if hovered { p.text } else { p.muted };
        let alpha = |c: Color| if disabled { dim(c) } else { c };
        Style {
            background: Background::Color(alpha(if checked { p.accent } else { Color::TRANSPARENT })),
            icon_color: p.on_accent,
            border: Border { color: alpha(edge), width: 2.0, radius: R1.into() },
            text_color: Some(alpha(p.text_strong)),
        }
    }

    pub fn default(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), status)
    }

    /// A form checkbox (`CHECK_CLASS`: `size-5 accent-accent border border-input-border bg-input`): input fill with a
    /// 1 px strong edge (the native box draws a visible one), accent fill when checked. Use with `.size(20)`.
    pub fn field(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        let (checked, hovered, disabled) = match status {
            Status::Active { is_checked } => (is_checked, false, false),
            Status::Hovered { is_checked } => (is_checked, true, false),
            Status::Disabled { is_checked } => (is_checked, false, true),
        };
        let alpha = |c: Color| if disabled { dim(c) } else { c };
        let edge = if checked { p.accent } else if hovered { p.muted } else { p.border_strong };
        Style {
            background: Background::Color(alpha(if checked { p.accent } else { p.input })),
            icon_color: p.on_accent,
            border: Border { color: alpha(edge), width: 1.0, radius: 3.0.into() },
            text_color: Some(alpha(p.text_strong)),
        }
    }
}

pub mod radio {
    use iced::widget::radio::{Status, Style};

    use super::*;

    /// A ring with a 2 px muted edge; accent ring and accent dot when selected.
    pub fn style(p: &Palette, status: Status) -> Style {
        let (selected, hovered) = match status {
            Status::Active { is_selected } => (is_selected, false),
            Status::Hovered { is_selected } => (is_selected, true),
        };
        Style {
            background: Background::Color(Color::TRANSPARENT),
            dot_color: p.accent,
            border_width: 2.0,
            border_color: if selected { p.accent } else if hovered { p.text } else { p.muted },
            text_color: Some(p.text_strong),
        }
    }

    pub fn default(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), status)
    }
}

pub mod slider {
    use iced::widget::slider::{Handle, HandleShape, Rail, Status, Style};

    use super::*;

    /// A 4 px rail, accent up to the value; a round knob.
    pub fn style(p: &Palette, status: Status) -> Style {
        let active = !matches!(status, Status::Active);
        Style {
            rail: Rail {
                backgrounds: (Background::Color(p.accent), Background::Color(p.elevated_hover)),
                width: 4.0,
                border: border::rounded(2.0),
            },
            handle: Handle {
                shape: HandleShape::Circle { radius: if active { 8.0 } else { 7.0 } },
                background: Background::Color(p.text_strong),
                border_width: 1.0,
                border_color: p.border_strong,
            },
        }
    }

    pub fn default(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), status)
    }
}

pub mod progress {
    use iced::widget::progress_bar::Style;

    use super::*;

    /// The thin bar: rail track, accent fill, 3 px corners.
    pub fn style(p: &Palette) -> Style {
        Style { background: Background::Color(p.rail), bar: Background::Color(p.accent), border: border::rounded(3.0) }
    }

    pub fn default(theme: &Theme) -> Style {
        style(Palette::of(theme))
    }
}

pub mod scroll {
    use iced::widget::container;
    use iced::widget::scrollable::{AutoScroll, Direction, Rail, Scrollbar, Scroller, Status, Style};

    use super::*;

    /// Thin thumbs in the rail colour on no track (`.dissent-scroll`); a little stronger while dragged.
    pub fn style(p: &Palette, status: Status) -> Style {
        let thumb = match p.mode {
            super::super::palette::Mode::Dark => p.rail,
            super::super::palette::Mode::Light => p.border_strong,
        };
        let grabbed = matches!(status, Status::Dragged { .. });
        let rail = Rail {
            background: None,
            border: Border::default(),
            scroller: Scroller {
                background: Background::Color(if grabbed { p.elevated_hover } else { thumb }),
                border: border::rounded(PILL),
            },
        };
        Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: AutoScroll {
                background: Background::Color(p.ink),
                border: Border { color: p.border_menu, width: 1.0, radius: PILL.into() },
                shadow: p.shadow[0],
                icon: p.text,
            },
        }
    }

    pub fn default(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), status)
    }

    /// The thin vertical bar: an 8 px thumb with 1 px around it.
    pub fn thin() -> Direction {
        Direction::Vertical(Scrollbar::new().width(8).scroller_width(8).margin(1))
    }
}

pub mod rule {
    use iced::widget::rule::{FillMode, Style};

    use super::*;

    /// A 1 px separator in the border colour.
    pub fn style(p: &Palette) -> Style {
        Style { color: p.border, radius: 0.0.into(), fill_mode: FillMode::Full, snap: true }
    }

    pub fn default(theme: &Theme) -> Style {
        style(Palette::of(theme))
    }

    /// The separator inside a menu.
    pub fn menu(theme: &Theme) -> Style {
        Style { color: Palette::of(theme).border_menu, ..default(theme) }
    }
}

pub mod container {
    use iced::widget::container::Style;

    use super::*;

    /// A plain surface with the body text colour.
    pub fn surface(p: &Palette, color: Color) -> Style {
        Style { background: bg(color), text_color: Some(p.text), ..Default::default() }
    }

    /// [`surface`] in the palette role `pick` (the rail, the sidebar, the chat pane).
    pub fn fill_of(pick: fn(&Palette) -> Color) -> impl Fn(&Theme) -> Style {
        move |t| surface(Palette::of(t), pick(Palette::of(t)))
    }

    /// A rounded patch of the palette role `pick`, with no edge or text colour (a meter's track, a note's panel).
    pub fn patch(pick: fn(&Palette) -> Color, radius: impl Into<border::Radius>) -> impl Fn(&Theme) -> Style {
        let radius = radius.into();
        move |t| Style { background: bg(pick(Palette::of(t))), border: Border { radius, ..Default::default() }, ..Default::default() }
    }

    /// A rounded patch of a colour worked out at draw time (a meter's segment, a profile's themed panel).
    pub fn patch_color(color: Color, radius: impl Into<border::Radius>) -> impl Fn(&Theme) -> Style {
        let radius = radius.into();
        move |_| Style { background: bg(color), border: Border { radius, ..Default::default() }, ..Default::default() }
    }

    /// A style worked out beforehand from colours the theme does not hold (a profile card in its owner's colours).
    pub fn fixed(style: Style) -> impl Fn(&Theme) -> Style {
        move |_| style
    }

    /// A raised panel (the user panel): panel fill, 1 px border, 8 px radius, the smallest shadow.
    pub fn raised(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.panel), border: Border { color: p.border, width: 1.0, radius: R2.into() }, shadow: p.shadow[0], ..Default::default() }
    }

    /// A bordered row on the panel fill, as [`card`] without its text colour (a file picked to add).
    pub fn panel_row(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.panel), border: Border { color: p.border, width: 1.0, radius: R2.into() }, ..Default::default() }
    }

    /// A card: panel fill, 1 px border, 8 px radius.
    pub fn card(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style {
            background: bg(p.panel),
            text_color: Some(p.text),
            border: Border { color: p.border, width: 1.0, radius: R2.into() },
            ..Default::default()
        }
    }

    /// A dialog box: chat fill, border, 8 px radius, the largest shadow.
    pub fn dialog(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style {
            background: bg(p.chat),
            text_color: Some(p.text),
            border: Border { color: p.border, width: 1.0, radius: R2.into() },
            shadow: p.shadow[2],
            snap: true,
        }
    }

    /// A dialog's footer band (`bg-sidebar`), rounded at the bottom only.
    pub fn dialog_footer(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style {
            background: bg(p.sidebar),
            border: Border { radius: border::Radius::default().bottom(R2), ..Default::default() },
            ..Default::default()
        }
    }

    /// The dim layer behind a dialog.
    pub fn scrim(theme: &Theme) -> Style {
        Style { background: bg(Palette::of(theme).scrim), ..Default::default() }
    }

    /// A menu or popover panel: ink fill, menu border, 8 px radius, shadow 2.
    pub fn menu(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style {
            background: bg(p.ink),
            text_color: Some(p.text),
            border: Border { color: p.border_menu, width: 1.0, radius: R2.into() },
            shadow: p.shadow[1],
            snap: true,
        }
    }

    /// A tooltip: ink fill, strong text, 8 px radius, shadow 1.
    pub fn tooltip(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.ink), text_color: Some(p.text_strong), border: border::rounded(R2), shadow: p.shadow[0], snap: true }
    }

    /// A toast: like a menu panel.
    pub fn toast(theme: &Theme) -> Style {
        menu(theme)
    }

    /// A pill or badge.
    pub fn pill(p: &Palette, kind: Pill) -> Style {
        let (fill, text) = match kind {
            Pill::Count => (p.danger, p.on_accent),
            Pill::Accent => (p.accent, p.on_accent),
            Pill::Neutral => (p.elevated, p.text_strong),
            Pill::Success => (p.success_tint, p.success_text),
            Pill::Warn => (p.warn_tint, p.warn),
            Pill::Danger => (p.danger_tint, p.danger_text),
            Pill::AccentTint => (p.accent_tint, p.accent_text),
        };
        Style { background: bg(fill), text_color: Some(text), border: border::rounded(PILL), ..Default::default() }
    }

    pub fn pill_of(kind: Pill) -> impl Fn(&Theme) -> Style {
        move |theme| pill(Palette::of(theme), kind)
    }

    /// Kinds of [`pill`].
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Pill {
        /// Unread and mention counts: danger fill, white text.
        Count,
        /// Accent fill, white text (the Friends "pending" count).
        Accent,
        /// Elevated fill.
        Neutral,
        /// Tinted status labels.
        Success,
        Warn,
        Danger,
        AccentTint,
    }
}

pub mod text {
    use iced::widget::text::Style;

    use super::*;

    fn color(c: impl Fn(&Palette) -> Color) -> impl Fn(&Theme) -> Style {
        move |theme| Style { color: Some(c(Palette::of(theme))) }
    }

    pub fn strong(theme: &Theme) -> Style {
        color(|p| p.text_strong)(theme)
    }
    pub fn body(theme: &Theme) -> Style {
        color(|p| p.text)(theme)
    }
    pub fn muted(theme: &Theme) -> Style {
        color(|p| p.muted)(theme)
    }
    pub fn faint(theme: &Theme) -> Style {
        color(|p| p.faint)(theme)
    }
    pub fn accent(theme: &Theme) -> Style {
        color(|p| p.accent_text)(theme)
    }
    pub fn danger(theme: &Theme) -> Style {
        color(|p| p.danger_text)(theme)
    }
    pub fn success(theme: &Theme) -> Style {
        color(|p| p.success_text)(theme)
    }
    pub fn link(theme: &Theme) -> Style {
        color(|p| p.link)(theme)
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::button::Status;

    use super::button::{style, Button};
    use super::*;
    use crate::ui::palette::{DARK, LIGHT};

    #[test]
    fn primary_darkens_on_hover_and_press_and_fades_when_disabled() {
        for p in [&DARK, &LIGHT] {
            let at = |s| style(p, Button::Primary, s).background;
            assert_eq!(at(Status::Active), bg(p.accent));
            assert_eq!(at(Status::Hovered), bg(p.accent_hover));
            assert_eq!(at(Status::Pressed), bg(p.accent_active));
            assert_eq!(at(Status::Disabled), bg(p.accent.scale_alpha(0.5)));
        }
    }

    #[test]
    fn menu_rows_highlight_in_accent_or_danger() {
        let p = &DARK;
        let row = |h, d| style(p, Button::MenuRow { highlighted: h, danger: d }, Status::Active);
        assert_eq!(row(true, false).background, bg(p.accent));
        assert_eq!(row(true, true).background, bg(p.danger));
        assert_eq!(row(false, true).text_color, p.danger_text);
        assert_eq!(row(false, false).background, None);
    }
}
