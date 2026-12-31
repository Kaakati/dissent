//! Style functions for iced's widgets, matching `components/ui/*.tsx` and `chat.css`.
//!
//! Each widget kind has a function that takes the [`Palette`] (`button::style(p, Button::Primary, status)`), and
//! shorthands with iced's `Fn(&Theme, Status)` shape that look the palette up from the theme
//! (`button(..).style(style::button::primary)`), so a view needs no captured palette.

use iced::{border, Background, Border, Color, Shadow, Theme};

use super::palette::{TOOLBAR_SHADOW, REACTION_MINE, REACTION_MINE_HOVER, SUCCESS_TINT_HOVER, TAG_FILL, TAG_FILL_HOVER};
use super::palette::{Palette, BANNER_BUTTON, BANNER_BUTTON_HOVER, THEMED_BUTTON, THEMED_BUTTON_HOVER, THEMED_GHOST_HOVER, THEMED_INPUT, THEMED_INPUT_BORDER, THEMED_MUTED, THEMED_TEXT, DECLINE, MEDIA, ON_MEDIA, OVERLAY, OVERLAY_CAPTION, OVERLAY_HOVER, PREVIEW, RINGING_SHADOW};
use super::tokens::{PILL, R1, R2, R3};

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
        /// An outline in the danger colour: danger edge and label, the danger tint on hover (Remove, Import phrase).
        DangerOutline,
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
        /// Success fill, white label (`bg-success hover:bg-success/90`): Join, Accept.
        Success,
        /// The chat invite card's wide button (`invite-card.tsx`): Join on the success-button fill with a white label, or
        /// Joined on the joined fill with strong text; disabled (Joining, expired) on the offline grey with strong text.
        Invite { joined: bool },
        /// A dark button over a video (`bg-black/55`, `/75` hovered), white glyph, 6 px corners.
        Overlay,
        /// No box at all: a pressable tile, name or picture.
        Bare,
        /// An outline pill (`rounded-full border`): a hover tint and body text (the quick replies).
        Chip,
        /// A round call control.
        Round(Round),
        /// An accent pill that turns tinted while `on` (Friends' Add Friend while its form is open).
        Toggle { on: bool },
        /// A list row (members, friends): the hover tint, also while `hovered` says the row is hovered elsewhere; body
        /// text; 8 px corners unless `flat`.
        Item { hovered: bool, flat: bool },
        /// A tile on the sidebar colour, elevated while hovered (Active Now's friends).
        Tile,
        /// A choice card (`border border-border-strong bg-sidebar hover:bg-hover`); its text and edge fade to 55 %
        /// when disabled.
        Choice,
        /// A secondary button on a profile-theme card: translucent black, white label.
        Shade,
        /// A ghost button on a profile-theme card: no fill until hovered, white label.
        ShadeGhost,
        /// Bare text, muted until hovered (on a profile-theme card in its own muted and white).
        Quiet { themed: bool },
        /// Bare text in the accent text colour (`text-accent-text`).
        TextAccent,
        /// [`Button::Icon`] that stays on the selected fill while `on` (a header toggle: pins, the member list).
        IconToggle { on: bool },
        /// An icon button that fills with the accent while hovered (the composer's Send); its glyph goes white then.
        AccentIcon,
        /// A reaction under a message: a faint fill, or the accent tint and edge when it is `mine`; 8 px corners.
        Reaction { mine: bool },
        /// The add-reaction button beside the reactions: the reaction's faint fill, 8 px corners.
        ReactionAdd,
        /// A picture tile: the rail colour behind it, 4 px corners, no hover; unchanged when it presses nothing.
        Media,
    }

    /// The round call controls (`call-controls.tsx`, `incoming.tsx`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Round {
        /// Elevated, or the danger tint while `pressed` (muted, deafened, camera on).
        Plain { pressed: bool },
        /// Danger fill: leave, stop streaming.
        Danger,
        /// Answer: success fill, no hover change.
        Accept,
        /// Decline: its own red, no hover change.
        Decline,
        /// A friend row's action: the sidebar colour, elevated while hovered.
        Sidebar,
        /// A button on a profile banner: white on translucent black.
        Banner,
        /// Download a file or an update: the success tint, deeper while hovered.
        Download,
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
            Button::DangerOutline => (hovered.then_some(p.danger_tint), p.danger_text, Some(p.danger_text), R2),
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
            Button::Success => (Some(if hovered { p.success.scale_alpha(0.9) } else { p.success }), p.on_accent, None, R2),
            Button::Invite { .. } if status == Status::Disabled => (Some(p.offline), p.text_strong, None, R2),
            Button::Invite { joined } => {
                let (fill, ink) = if joined { (p.joined_button, p.text_strong) } else { (p.success_button, p.on_accent) };
                (Some(if hovered { fill.scale_alpha(0.9) } else { fill }), ink, None, R2)
            }
            Button::Overlay => (Some(if status == Status::Hovered { OVERLAY_HOVER } else { OVERLAY }), ON_MEDIA, None, R3),
            Button::Bare => (None, ON_MEDIA, None, 0.0),
            Button::Chip => (hovered.then_some(p.hover), p.text, Some(p.border), PILL),
            Button::Round(round) => {
                let fill = match round {
                    Round::Plain { pressed: true } => p.danger_tint,
                    Round::Plain { pressed: false } => {
                        if hovered {
                            p.elevated_hover
                        } else {
                            p.elevated
                        }
                    }
                    Round::Danger => {
                        if hovered {
                            p.danger_hover
                        } else {
                            p.danger
                        }
                    }
                    Round::Accept => p.success,
                    Round::Decline => DECLINE,
                    Round::Sidebar => {
                        if hovered {
                            p.elevated_hover
                        } else {
                            p.sidebar
                        }
                    }
                    Round::Banner => {
                        if hovered {
                            BANNER_BUTTON_HOVER
                        } else {
                            BANNER_BUTTON
                        }
                    }
                    Round::Download => {
                        if hovered {
                            SUCCESS_TINT_HOVER
                        } else {
                            p.success_tint
                        }
                    }
                };
                let ink = match round {
                    Round::Plain { pressed: true } => p.danger_text,
                    Round::Plain { pressed: false } => p.text_strong,
                    Round::Sidebar => p.text,
                    Round::Banner => ON_MEDIA,
                    Round::Download => p.success,
                    _ => p.on_accent,
                };
                (Some(fill), ink, None, PILL)
            }
            Button::Toggle { on } => {
                if on {
                    (Some(p.accent_tint), p.accent_text, None, PILL)
                } else {
                    (Some(if hovered { p.accent_hover } else { p.accent }), p.on_accent, None, PILL)
                }
            }
            Button::Item { hovered: forced, flat } => ((forced || hovered).then_some(p.hover), p.text, None, if flat { 0.0 } else { R2 }),
            Button::Tile => (Some(if hovered { p.elevated } else { p.sidebar }), p.text, None, R2),
            Button::Choice => {
                let fade = |c: Color| if status == Status::Disabled { c.scale_alpha(0.55) } else { c };
                (Some(if hovered { p.hover } else { p.sidebar }), fade(p.text_strong), Some(fade(p.border_strong)), R2)
            }
            Button::Shade => (Some(if hovered { THEMED_BUTTON_HOVER } else { THEMED_BUTTON }), THEMED_TEXT, None, R2),
            Button::ShadeGhost => (hovered.then_some(THEMED_GHOST_HOVER), THEMED_TEXT, None, R2),
            Button::Quiet { themed } => {
                let on = status == Status::Hovered;
                (None, match (themed, on) { (true, true) => THEMED_TEXT, (true, false) => THEMED_MUTED, (false, true) => p.text, (false, false) => p.muted }, None, 0.0)
            }
            Button::TextAccent => (None, p.accent_text, None, 0.0),
            Button::IconToggle { on } => (if on { Some(p.selected) } else { hovered.then_some(p.hover) }, if hovered { p.text } else { p.muted }, None, R1),
            Button::AccentIcon => (hovered.then_some(p.accent), if hovered { p.on_accent } else { p.accent_text }, None, R1),
            Button::Reaction { mine } => match (mine, hovered) {
                (true, false) => (Some(REACTION_MINE), p.text_strong, Some(p.accent_text), R2),
                (true, true) => (Some(REACTION_MINE_HOVER), p.text_strong, Some(p.accent_text), R2),
                (false, false) => (Some(TAG_FILL), p.muted, Some(Color::TRANSPARENT), R2),
                (false, true) => (Some(TAG_FILL_HOVER), p.text, Some(p.border_strong), R2),
            },
            Button::ReactionAdd => (Some(if status == Status::Hovered { TAG_FILL_HOVER } else { TAG_FILL }), if hovered { p.text } else { p.muted }, None, R2),
            Button::Media => (Some(p.rail), p.text, None, R1),
        };
        // Bare and round controls keep their ink when disabled (their glyphs carry their own colour), and so does the
        // danger outline (the settings pages' Import phrase reads at full strength until it can run).
        // Rows, tiles, choices and bare text keep their look too: a row that opens nothing still shows its hover, a
        // choice fades its own way.
        let keep_ink = matches!(
            kind,
            Button::Bare | Button::Round(_) | Button::Overlay | Button::Chip | Button::DangerOutline | Button::Item { .. } | Button::Tile | Button::Choice | Button::Quiet { .. } | Button::TextAccent | Button::Media | Button::Invite { .. }
        );
        let keep_fill = matches!(kind, Button::Item { .. } | Button::Tile | Button::Choice | Button::Media | Button::Round(Round::Banner) | Button::Invite { .. });
        let disabled = status == Status::Disabled;
        Style {
            background: fill.map(|c| if disabled && !keep_fill { dim(c) } else { c }).and_then(bg),
            text_color: if disabled && !keep_ink { dim(text) } else { text },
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

    fn hovered(status: Status) -> bool {
        matches!(status, Status::Hovered | Status::Pressed)
    }

    /// A window control in the title bar (46 x 30, square): no fill until hovered, then the hover fill, or the danger
    /// fill for Close. The glyph colours itself (see `organisms::titlebar`).
    pub fn window_control(close: bool) -> impl Fn(&Theme, Status) -> Style {
        move |theme, status| {
            let p = Palette::of(theme);
            let fill = match (hovered(status), close) {
                (false, _) => None,
                (true, false) => Some(Background::Color(p.hover)),
                (true, true) => Some(Background::Color(p.danger)),
            };
            Style { background: fill, text_color: p.muted, ..Style::default() }
        }
    }

    /// A selectable tile (the avatar decorations, Upload Image): elevated fill, a muted glyph that turns strong on
    /// hover, a 1 px border or, chosen, a 2 px accent ring.
    pub fn tile(selected: bool) -> impl Fn(&Theme, Status) -> Style {
        move |theme, status| {
            let p = Palette::of(theme);
            Style {
                background: bg(p.elevated),
                text_color: if hovered(status) { p.text_strong } else { p.muted },
                border: Border { color: if selected { p.accent } else { p.border }, width: if selected { 2.0 } else { 1.0 }, radius: R2.into() },
                ..Default::default()
            }
        }
    }

    /// One choice of a segmented row ("2 of 3"): a strong edge, a hover tint; chosen, an accent edge on the accent tint.
    pub fn choice(selected: bool) -> impl Fn(&Theme, Status) -> Style {
        move |theme, status| {
            let p = Palette::of(theme);
            Style {
                background: if selected { bg(p.accent_tint) } else { hovered(status).then_some(Background::Color(p.hover)) },
                text_color: p.text_strong,
                border: Border { color: if selected { p.accent_text } else { p.border_strong }, width: 1.0, radius: R2.into() },
                ..Default::default()
            }
        }
    }

    /// The Settings window's round close button: a 2 px faint ring, a muted X that turns strong on a hover tint.
    pub fn close_ring(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        Style {
            background: hovered(status).then_some(Background::Color(p.hover)),
            text_color: if hovered(status) { p.text_strong } else { p.muted },
            border: Border { color: p.faint, width: 2.0, radius: 20.0.into() },
            ..Default::default()
        }
    }

    /// A dropdown's box (a settings select): the field fill and edge, a strong edge on hover, 8 px radius.
    pub fn dropdown(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        Style {
            background: bg(p.input),
            text_color: p.text_strong,
            border: Border { color: if hovered(status) { p.border_strong } else { p.input_border }, width: 1.0, radius: R2.into() },
            ..Default::default()
        }
    }

    /// A key to bind (Push to Talk): the field fill and edge; accent text and edge while it waits for a key.
    pub fn key_bind(waiting: bool) -> impl Fn(&Theme, Status) -> Style {
        move |theme, _| {
            let p = Palette::of(theme);
            Style {
                background: bg(p.input),
                text_color: if waiting { p.accent_text } else { p.text_strong },
                border: Border { color: if waiting { p.accent } else { p.input_border }, width: 1.0, radius: R2.into() },
                ..Default::default()
            }
        }
    }

    /// A bordered option row (Create Channel's Text and Voice): an 8 px border, the elevated fill on hover.
    pub fn option_card(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        Style {
            background: hovered(status).then_some(Background::Color(p.elevated)),
            border: border::rounded(8).width(1).color(p.border),
            text_color: p.text,
            ..Default::default()
        }
    }

    /// The edge of a colour swatch.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SwatchEdge {
        /// A 1 px field edge (a colour beside the field that types it).
        Field,
        /// A 1 px border, or a 2 px accent ring when chosen (the banner presets).
        Choice { selected: bool },
        /// No edge, or a 2 px strong ring when chosen (a role's colours).
        Ring { selected: bool },
    }

    /// A swatch's look: `fill` (none shows what is behind it) inside its edge, `radius` corners.
    pub fn swatch_style(p: &Palette, fill: Option<Background>, edge: SwatchEdge, radius: f32) -> iced::widget::container::Style {
        let border = match edge {
            SwatchEdge::Field => Border { color: p.input_border, width: 1.0, radius: radius.into() },
            SwatchEdge::Choice { selected } => {
                Border { color: if selected { p.accent } else { p.border }, width: if selected { 2.0 } else { 1.0 }, radius: radius.into() }
            }
            SwatchEdge::Ring { selected } => border::rounded(radius).width(if selected { 2 } else { 0 }).color(p.text_strong),
        };
        iced::widget::container::Style { background: fill, border, ..Default::default() }
    }

    /// [`swatch_style`] for a pressable swatch.
    pub fn swatch(fill: Option<Background>, edge: SwatchEdge, radius: f32) -> impl Fn(&Theme, Status) -> Style {
        move |theme, _| {
            let s = swatch_style(Palette::of(theme), fill, edge, radius);
            Style { background: s.background, border: s.border, ..Default::default() }
        }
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

    /// The Settings search (`bg-rail border-white/[0.06]`): the field on the rail colour with a faint white edge, the
    /// accent edge while focused.
    pub fn settings_search(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        let mut st = style(p, status);
        st.background = Background::Color(p.rail);
        if !matches!(status, Status::Focused { .. }) {
            st.border.color = super::super::palette::SEARCH_EDGE;
        }
        st
    }

    /// A field drawn as the line it edits (the first-run name): no fill and no edge, strong text.
    pub fn bare(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        let focused = matches!(status, Status::Focused { .. });
        Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border { color: if focused { p.border_strong } else { Color::TRANSPARENT }, width: 0.0, radius: 0.0.into() },
            placeholder: p.muted,
            value: p.text_strong,
            ..style(p, status)
        }
    }

    /// A field on a profile-theme card (`--input`, `--input-border`): translucent black, a faint white edge, white text.
    pub fn profile_theme(theme: &Theme, status: Status) -> Style {
        Style { background: Background::Color(THEMED_INPUT), border: Border { color: THEMED_INPUT_BORDER, ..style(Palette::of(theme), status).border }, value: THEMED_TEXT, placeholder: THEMED_MUTED, ..style(Palette::of(theme), status) }
    }

    /// A read-only field (`<Input readOnly>`): the field at full strength although it takes no input.
    pub fn read_only(theme: &Theme, status: Status) -> Style {
        style(Palette::of(theme), if status == Status::Disabled { Status::Active } else { status })
    }

    /// The composer's editor: no fill or edge of its own (the composer's box draws them), muted placeholder, body text.
    pub fn composer(theme: &Theme, status: iced::widget::text_editor::Status) -> iced::widget::text_editor::Style {
        let p = Palette::of(theme);
        iced::widget::text_editor::Style { background: Background::Color(Color::TRANSPARENT), border: Border::default(), placeholder: p.muted, value: p.text, ..editor(theme, status) }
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

    /// The web UI's native checkbox with `accent-color` (the settings pages): a grey filled box; accent with a white
    /// tick when on. Use with `.size(20)`.
    pub fn native(theme: &Theme, status: Status) -> Style {
        use super::super::palette::{NATIVE_EDGE, NATIVE_FILL, NATIVE_ON};
        let p = Palette::of(theme);
        let (on, hovered, disabled) = match status {
            Status::Active { is_checked } => (is_checked, false, false),
            Status::Hovered { is_checked } => (is_checked, true, false),
            Status::Disabled { is_checked } => (is_checked, false, true),
        };
        let alpha = |c: Color| if disabled { dim(c) } else { c };
        let fill = if on { if hovered { p.accent_hover } else { p.accent } } else { NATIVE_FILL };
        Style {
            background: Background::Color(alpha(fill)),
            icon_color: alpha(NATIVE_ON),
            border: Border { color: alpha(if on { fill } else if hovered { p.muted } else { NATIVE_EDGE }), width: 1.0, radius: 3.0.into() },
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

    /// The web UI's native radio (the settings pages): a grey filled disc; chosen, an accent ring, a white gap and an
    /// accent dot. Use with `.size(20)`.
    pub fn native(theme: &Theme, status: Status) -> Style {
        use super::super::palette::{NATIVE_EDGE, NATIVE_FILL, NATIVE_ON};
        let p = Palette::of(theme);
        let (on, hovered) = match status {
            Status::Active { is_selected } => (is_selected, false),
            Status::Hovered { is_selected } => (is_selected, true),
        };
        Style {
            background: Background::Color(if on { NATIVE_ON } else { NATIVE_FILL }),
            dot_color: p.accent,
            border_width: if on { 1.5 } else { 1.0 },
            border_color: if on { p.accent } else if hovered { p.muted } else { NATIVE_EDGE },
            text_color: Some(p.text_strong),
        }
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

    /// A handle with no rail of its own, over a level meter that shows under it (Input Sensitivity).
    pub fn over_meter(theme: &Theme, status: Status) -> Style {
        let p = Palette::of(theme);
        let mut st = style(p, status);
        st.rail.backgrounds = (Background::Color(Color::TRANSPARENT), Background::Color(Color::TRANSPARENT));
        st.handle.background = Background::Color(p.text_strong);
        st
    }
}

pub mod select {
    use iced::widget::pick_list::{Status, Style};

    use super::*;

    /// A select on the rail colour (the call lobby's devices): body text, a 1 px border that turns strong while
    /// hovered or open, 8 px corners. Use on `atoms::select`.
    pub fn rail_style(p: &Palette, status: Status) -> Style {
        let lit = matches!(status, Status::Hovered | Status::Opened { .. });
        Style {
            text_color: p.text,
            placeholder_color: p.muted,
            handle_color: p.text,
            background: Background::Color(p.rail),
            border: Border { color: if lit { p.text_strong } else { p.border }, width: 1.0, radius: R2.into() },
        }
    }

    pub fn rail(theme: &Theme, status: Status) -> Style {
        rail_style(Palette::of(theme), status)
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

    /// The 8 px download bar: 4 px corners.
    pub fn large(theme: &Theme) -> Style {
        Style { border: border::rounded(4.0), ..style(Palette::of(theme)) }
    }

    /// A moving file (a message's card, the Transfers page, a tracker file): the strong border colour as the track,
    /// the fill in the transfer's tone: accent while it moves, muted while paused, the warning colour while stalled,
    /// danger once failed, success once done.
    pub fn transfer(tone: crate::ui::atoms::BarTone) -> impl Fn(&Theme) -> Style {
        use crate::ui::atoms::BarTone;
        move |theme| {
            let p = Palette::of(theme);
            let fill = match tone {
                BarTone::Active => p.accent,
                BarTone::Quiet => p.muted,
                BarTone::Warn => p.warn,
                BarTone::Danger => p.danger,
                BarTone::Success => p.success,
            };
            Style { background: Background::Color(p.border_strong), bar: Background::Color(fill), border: border::rounded(3.0) }
        }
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

    /// A small boxed note on the sidebar colour (`rounded-[var(--r-1)] bg-sidebar shadow-[inset_0_0_0_1px_var(--border)]`):
    /// the chat invite card before its preview shows (closed, loading, failed).
    pub fn sidebar_note(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.sidebar), text_color: Some(p.text), border: Border { color: p.border, width: 1.0, radius: R1.into() }, ..Default::default() }
    }

    /// A rounded section (`rounded-lg border border-border`) on the palette role `pick`, with the body text colour (the
    /// gate's card, the first-run screen's two halves).
    pub fn section(pick: fn(&Palette) -> Color) -> impl Fn(&Theme) -> Style {
        move |t| {
            let p = Palette::of(t);
            Style { background: bg(pick(p)), text_color: Some(p.text), border: Border { color: p.border, width: 1.0, radius: R2.into() }, ..Default::default() }
        }
    }

    /// An empty ring: a `width` px edge in the palette role `pick`, `radius` px corners, no fill (a step still to do).
    pub fn hoop(pick: fn(&Palette) -> Color, width: f32, radius: f32) -> impl Fn(&Theme) -> Style {
        move |t| Style { border: Border { color: pick(Palette::of(t)), width, radius: radius.into() }, ..Default::default() }
    }

    /// A profile card (`profile/profile-card.tsx`): `bg-ink` with 8 px corners, or with a profile theme its `(top,
    /// bottom, edge)` colours as a gradient top to bottom inside a 1 px edge; `shadow` under it.
    pub fn profile_card(p: &Palette, theme: Option<(Color, Color, Color)>, shadow: Shadow) -> Style {
        match theme {
            Some((top, bottom, edge)) => Style {
                background: Some(Background::Gradient(iced::gradient::Linear::new(std::f32::consts::PI).add_stop(0.0, top).add_stop(1.0, bottom).into())),
                border: Border { color: edge, width: 1.0, radius: R2.into() },
                shadow,
                ..Default::default()
            },
            None => Style { background: bg(p.ink), border: border::rounded(R2), shadow, ..Default::default() },
        }
    }

    /// `fill` (a colour or a gradient) with only its top corners rounded by `radius` (a banner over a card).
    pub fn top_rounded(fill: Background, radius: f32) -> impl Fn(&Theme) -> Style + Copy {
        let radius = border::Radius { top_left: radius, top_right: radius, bottom_left: 0.0, bottom_right: 0.0 };
        move |_| Style { background: Some(fill), border: Border { radius, ..Border::default() }, ..Default::default() }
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

    /// A plain fill and nothing else: a bar, a 1 px rule, a tint behind a row.
    pub fn fill(color: Color) -> impl Fn(&Theme) -> Style + Copy {
        move |_| Style { background: bg(color), ..Default::default() }
    }

    /// A fill that may be a gradient (a server banner).
    pub fn background(fill: Background) -> impl Fn(&Theme) -> Style + Copy {
        move |_| Style { background: Some(fill), ..Default::default() }
    }

    /// A fill with rounded corners and a 1 px edge.
    pub fn outlined(color: Color, radius: impl Into<border::Radius> + Copy, edge: Color) -> impl Fn(&Theme) -> Style + Copy {
        move |_| Style { background: bg(color), border: Border { color: edge, width: 1.0, radius: radius.into() }, ..Default::default() }
    }

    /// A long text to read (`rounded-md border bg-sidebar`): sidebar fill, body text, 1 px border, 6 px radius.
    pub fn sunken(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.sidebar), text_color: Some(p.text), border: Border { color: p.border, width: 1.0, radius: R3.into() }, ..Default::default() }
    }

    /// A large card (`rounded-xl border bg-panel`, the server card): like [`card`] with 12 px corners.
    pub fn card_round(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.panel), border: Border { color: p.border, width: 1.0, radius: 12.0.into() }, ..Default::default() }
    }

    /// A message's hover toolbar (`.msg-actions`): elevated fill, a strong 1 px edge, 4 px corners, a small shadow.
    pub fn toolbar(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.elevated), border: Border { color: p.border_strong, width: 1.0, radius: R1.into() }, shadow: TOOLBAR_SHADOW, ..Default::default() }
    }

    /// A danger note (`border-danger-text bg-danger-tint rounded-md`).
    pub fn danger_note(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.danger_tint), border: Border { color: p.danger_text, width: 1.0, radius: R3.into() }, ..Default::default() }
    }

    /// A level meter's track (Input Sensitivity): the field fill and edge, 4 px corners.
    pub fn level_track(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.input), border: Border { color: p.input_border, width: 1.0, radius: 4.0.into() }, ..Default::default() }
    }

    /// A round picture drop (Create server's icon): elevated fill, a 2 px strong ring.
    pub fn picture_drop(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.elevated), border: border::rounded(48).width(2).color(p.border_strong), ..Default::default() }
    }

    /// The accent "+" badge on a picture drop's corner: accent fill, a 2 px ring in the dialog's colour.
    pub fn plus_badge(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.accent), border: border::rounded(14).width(2).color(p.chat), ..Default::default() }
    }

    /// An option card's radio mark (Create Channel): a 2 px faint ring; chosen, accent filled.
    pub fn radio_mark(selected: bool) -> impl Fn(&Theme) -> Style {
        move |theme| {
            let p = Palette::of(theme);
            Style {
                background: selected.then_some(Background::Color(p.accent)),
                border: border::rounded(10).width(2).color(if selected { p.accent } else { p.faint }),
                ..Default::default()
            }
        }
    }

    /// The ink well a call's stage sits in: ink fill, 8 px corners.
    pub fn ink(theme: &Theme) -> Style {
        Style { background: bg(Palette::of(theme).ink), border: border::rounded(R2), ..Default::default() }
    }

    /// A borderless panel: panel fill, 8 px corners (a note under a form, the faces of who is in a call).
    pub fn panel(theme: &Theme) -> Style {
        Style { background: bg(Palette::of(theme).panel), border: border::rounded(R2), ..Default::default() }
    }

    /// A band on the sidebar colour, 8 px corners (the call's route line).
    pub fn band(theme: &Theme) -> Style {
        Style { background: bg(Palette::of(theme).sidebar), border: border::rounded(R2), ..Default::default() }
    }

    /// Black behind a video or a shared screen, with `radius` px corners.
    pub fn media(radius: f32) -> impl Fn(&Theme) -> Style {
        move |_| Style { background: bg(MEDIA), border: border::rounded(radius), ..Default::default() }
    }

    /// The call lobby's camera preview while the camera is off: near-black, 10 px corners.
    pub fn preview(_: &Theme) -> Style {
        Style { background: bg(PREVIEW), border: border::rounded(10.0), ..Default::default() }
    }

    /// A label over a video: [`OVERLAY`] (or the caption's darker [`OVERLAY_CAPTION`]) with white text, `radius` px
    /// corners.
    pub fn overlay(caption: bool, radius: f32) -> impl Fn(&Theme) -> Style {
        move |_| Style { background: bg(if caption { OVERLAY_CAPTION } else { OVERLAY }), text_color: Some(ON_MEDIA), border: border::rounded(radius), ..Default::default() }
    }

    /// The "LIVE" label: danger fill, white text, 4 px corners.
    pub fn live(theme: &Theme) -> Style {
        Style { background: bg(Palette::of(theme).danger), text_color: Some(ON_MEDIA), border: border::rounded(R1), ..Default::default() }
    }

    /// A solid block in a palette colour with `radius` px corners (a bar of the mic meter, a progress fill).
    pub fn block(fill: Color, radius: f32) -> impl Fn(&Theme) -> Style {
        move |_| Style { background: bg(fill), border: border::rounded(radius), ..Default::default() }
    }

    /// The handle of a drag divider: border colour, 2 px corners.
    pub fn grip(theme: &Theme) -> Style {
        Style { background: bg(Palette::of(theme).border), border: border::rounded(2.0), ..Default::default() }
    }

    /// A circle's 2 px success outline at `alpha` (the ringing dialog's still rings).
    pub fn ring(alpha: f32) -> impl Fn(&Theme) -> Style {
        move |theme| Style { border: Border { color: Palette::of(theme).success.scale_alpha(alpha), width: 2.0, radius: PILL.into() }, ..Default::default() }
    }

    /// The chat colour around an overlapping face (`ring-2 ring-chat`).
    pub fn cutout(theme: &Theme) -> Style {
        Style { background: bg(Palette::of(theme).chat), border: border::rounded(PILL), ..Default::default() }
    }

    /// A call tile: `fill` behind the face, a 3 px success edge while the person speaks, 8 px corners.
    pub fn call_tile(fill: Color, speaking: bool) -> impl Fn(&Theme) -> Style {
        move |theme| Style {
            background: bg(fill),
            border: Border { color: if speaking { Palette::of(theme).success } else { Color::TRANSPARENT }, width: if speaking { 3.0 } else { 0.0 }, radius: R2.into() },
            ..Default::default()
        }
    }

    /// The ringing dialog (`incoming.tsx`): chat fill, 12 px corners, its own deep shadow.
    pub fn ringing(theme: &Theme) -> Style {
        let p = Palette::of(theme);
        Style { background: bg(p.chat), text_color: Some(p.text), border: border::rounded(12.0), shadow: RINGING_SHADOW, snap: true }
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
            Pill::Muted => (p.elevated, p.muted),
            Pill::Rail => (p.rail, p.muted),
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
        /// Elevated fill, muted text (a plain fact beside status pills).
        Muted,
        /// Rail fill, muted text (waiting).
        Rail,
    }
}

pub mod text {
    use iced::widget::text::Style;

    use super::*;

    fn color(c: impl Fn(&Palette) -> Color) -> impl Fn(&Theme) -> Style {
        move |theme| Style { color: Some(c(Palette::of(theme))) }
    }

    /// Text in the palette role `pick` (a member's name in their role's colour).
    pub fn of(pick: fn(&Palette) -> Color) -> impl Fn(&Theme) -> Style {
        color(pick)
    }

    pub fn strong(theme: &Theme) -> Style {
        color(|p| p.text_strong)(theme)
    }
    pub fn warn(theme: &Theme) -> Style {
        color(|p| p.warn)(theme)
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
