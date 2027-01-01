//! The colours of the app: the web UI's `index.css` tokens, by the same names, as one [`Palette`] per [`Mode`].
//!
//! `index.css` is dark only. [`LIGHT`] is new: the same roles on light surfaces, with text, accent-as-text, danger
//! text and links chosen to keep 4.5:1 on every light surface, as the dark ones do on theirs.

use iced::theme::palette::{self as iced_palette, Pair};
use iced::{Color, Shadow, Theme, Vector};

const fn hex(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const fn rgba(rgb: u32, a: f32) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, a)
}

/// Dark (the web UI's only look) or light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

/// Every colour token of `index.css`. Field names follow the CSS variables (`--text-strong` is `text_strong`); the
/// shadcn aliases map onto them: `background` = `chat`, `card` = `panel`, `popover` = `ink`, `primary`/`accent` =
/// `accent`, `secondary` = `elevated`, `muted` = `hover`, `muted-foreground` = `muted`, `destructive` = `danger`,
/// `ring` = `focus`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub mode: Mode,
    // Surfaces.
    pub rail: Color,
    pub sidebar: Color,
    pub chat: Color,
    pub panel: Color,
    pub elevated: Color,
    pub elevated_hover: Color,
    pub input: Color,
    pub input_border: Color,
    pub divider: Color,
    pub border: Color,
    pub ink: Color,
    // States.
    pub hover: Color,
    pub selected: Color,
    pub hover_msg: Color,
    pub border_strong: Color,
    pub border_menu: Color,
    // Text.
    pub text: Color,
    pub text_strong: Color,
    pub muted: Color,
    pub faint: Color,
    pub offline: Color,
    // Accent and status.
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_active: Color,
    pub accent_text: Color,
    pub accent_tint: Color,
    pub accent_tint_soft: Color,
    /// Text on an accent, danger or success fill.
    pub on_accent: Color,
    pub brand: Color,
    pub danger: Color,
    pub danger_hover: Color,
    pub danger_text: Color,
    pub danger_tint: Color,
    pub warn: Color,
    pub warn_tint: Color,
    pub success: Color,
    pub success_text: Color,
    pub success_tint: Color,
    pub success_button: Color,
    pub joined_button: Color,
    pub link: Color,
    pub link_hover: Color,
    pub role_owner: Color,
    pub role_admin: Color,
    pub role_mod: Color,
    pub focus: Color,
    /// The dim layer under a dialog (`bg-black/70`).
    pub scrim: Color,
    /// `--shadow-1..3`: tooltips, menus and toasts, dialogs.
    pub shadow: [Shadow; 3],
}

const fn shadow(y: f32, blur: f32, a: f32) -> Shadow {
    Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, a), offset: Vector::new(0.0, y), blur_radius: blur }
}

pub const DARK: Palette = Palette {
    mode: Mode::Dark,
    rail: hex(0x121214),
    sidebar: hex(0x121214),
    chat: hex(0x1a1a1e),
    panel: hex(0x202024),
    elevated: hex(0x2a2b30),
    elevated_hover: hex(0x33343a),
    input: hex(0x222327),
    input_border: hex(0x27282b),
    divider: hex(0x222225),
    border: hex(0x252529),
    ink: hex(0x111214),
    hover: rgba(0xffffff, 0.05),
    selected: rgba(0xffffff, 0.09),
    hover_msg: rgba(0x000000, 0.06),
    border_strong: rgba(0xffffff, 0.12),
    border_menu: rgba(0xffffff, 0.08),
    text: hex(0xdbdee1),
    text_strong: hex(0xf2f3f5),
    muted: hex(0xa0a6b0),
    faint: hex(0x6b6f78),
    offline: hex(0x80848e),
    accent: hex(0xd93f00),
    accent_hover: hex(0xc23800),
    accent_active: hex(0xb83400),
    accent_text: hex(0xff8a5c),
    accent_tint: rgba(0xff4f00, 0.18),
    accent_tint_soft: rgba(0xff4f00, 0.14),
    on_accent: hex(0xffffff),
    brand: hex(0xff4f00),
    danger: hex(0xd0105a),
    danger_hover: hex(0xb00d4c),
    danger_text: hex(0xff7aa0),
    danger_tint: rgba(0xd0105a, 0.15),
    warn: hex(0xf0b232),
    warn_tint: rgba(0xf0b232, 0.15),
    success: hex(0x23a55a),
    success_text: hex(0x7fdba6),
    success_tint: rgba(0x23a55a, 0.15),
    success_button: hex(0x1a7f43),
    joined_button: hex(0x4f545c),
    link: hex(0x7cb7ff),
    link_hover: hex(0xa9cfff),
    role_owner: hex(0xf0b232),
    role_admin: hex(0xff8a72),
    role_mod: hex(0x7cb7ff),
    focus: hex(0xff4f00),
    scrim: rgba(0x000000, 0.7),
    shadow: [shadow(2.0, 8.0, 0.3), shadow(8.0, 24.0, 0.4), shadow(16.0, 48.0, 0.5)],
};

pub const LIGHT: Palette = Palette {
    mode: Mode::Light,
    rail: hex(0xe3e5e8),
    sidebar: hex(0xf2f3f5),
    chat: hex(0xffffff),
    panel: hex(0xf7f7f8),
    elevated: hex(0xe8e9ec),
    elevated_hover: hex(0xdcdee2),
    input: hex(0xf2f3f5),
    input_border: hex(0xd4d6da),
    divider: hex(0xe3e4e7),
    border: hex(0xe1e2e5),
    ink: hex(0xffffff),
    hover: rgba(0x000000, 0.05),
    selected: rgba(0x000000, 0.08),
    hover_msg: rgba(0x000000, 0.03),
    border_strong: rgba(0x000000, 0.16),
    border_menu: rgba(0x000000, 0.10),
    text: hex(0x313338),
    text_strong: hex(0x060607),
    muted: hex(0x5c5f66),
    faint: hex(0x6d7078),
    offline: hex(0x80848e),
    accent: hex(0xd93f00),
    accent_hover: hex(0xc23800),
    accent_active: hex(0xb83400),
    accent_text: hex(0xb83400),
    accent_tint: rgba(0xff4f00, 0.14),
    accent_tint_soft: rgba(0xff4f00, 0.10),
    on_accent: hex(0xffffff),
    brand: hex(0xff4f00),
    danger: hex(0xd0105a),
    danger_hover: hex(0xb00d4c),
    danger_text: hex(0xb00d4c),
    danger_tint: rgba(0xd0105a, 0.10),
    warn: hex(0xf0b232),
    warn_tint: rgba(0xf0b232, 0.18),
    success: hex(0x23a55a),
    success_text: hex(0x16703b),
    success_tint: rgba(0x23a55a, 0.12),
    success_button: hex(0x1a7f43),
    joined_button: hex(0x6d717a),
    link: hex(0x0060d0),
    link_hover: hex(0x004aa3),
    role_owner: hex(0x9a6700),
    role_admin: hex(0xc4361d),
    role_mod: hex(0x0060d0),
    focus: hex(0xff4f00),
    scrim: rgba(0x000000, 0.5),
    shadow: [shadow(2.0, 8.0, 0.12), shadow(8.0, 24.0, 0.16), shadow(16.0, 48.0, 0.22)],
};

impl Palette {
    pub const fn of_mode(mode: Mode) -> &'static Palette {
        match mode {
            Mode::Dark => &DARK,
            Mode::Light => &LIGHT,
        }
    }

    /// The palette behind `theme`: [`LIGHT`] for any light theme, [`DARK`] otherwise. So the style functions work
    /// with [`theme`]'s themes and with iced's built-in `Theme::Dark` alike.
    pub fn of(theme: &Theme) -> &'static Palette {
        Self::of_mode(if theme.extended_palette().is_dark { Mode::Dark } else { Mode::Light })
    }
}

/// The iced theme for `mode`: iced's own widgets (text editors, pick lists, default buttons) take these colours.
/// Build it once per mode change and keep it; each call allocates.
pub fn theme(mode: Mode) -> Theme {
    let p = Palette::of_mode(mode);
    let base = iced::theme::Palette {
        background: p.chat,
        text: p.text,
        primary: p.accent,
        success: p.success,
        warning: p.warn,
        danger: p.danger,
    };
    let name = match mode {
        Mode::Dark => "Dissent Dark",
        Mode::Light => "Dissent Light",
    };
    Theme::custom_with_fn(name, base, move |base| {
        let mut ext = iced_palette::Extended::generate(base);
        let pair = |color, text| Pair { color, text };
        ext.background.base = pair(p.chat, p.text);
        ext.background.weakest = pair(p.panel, p.text);
        ext.background.weaker = pair(p.input, p.text_strong);
        ext.background.weak = pair(p.elevated, p.text_strong);
        ext.background.neutral = pair(p.elevated_hover, p.text_strong);
        ext.background.strong = pair(p.border_strong, p.text_strong);
        ext.background.stronger = pair(p.muted, p.chat);
        ext.background.strongest = pair(p.text_strong, p.chat);
        ext.primary.base = pair(p.accent, p.on_accent);
        ext.primary.strong = pair(p.accent_hover, p.on_accent);
        ext.primary.weak = pair(p.accent_tint, p.text_strong);
        ext.secondary.base = pair(p.elevated, p.text_strong);
        ext.secondary.strong = pair(p.elevated_hover, p.text_strong);
        ext.danger.base = pair(p.danger, p.on_accent);
        ext.danger.strong = pair(p.danger_hover, p.on_accent);
        ext.is_dark = mode == Mode::Dark;
        ext
    })
}

/// WCAG 2 contrast ratio of two opaque colours.
pub fn contrast(a: Color, b: Color) -> f32 {
    let (la, lb) = (a.relative_luminance(), b.relative_luminance());
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The ink of initials and marks drawn on a hue fill ([`hue_color`]) or a danger dot: white in both modes.
pub const ON_HUE: Color = Color::WHITE;

// Media surfaces: video tiles, shared screens and the labels over them look the same in both modes.
/// Letterboxing behind a video or shared screen.
pub const MEDIA: Color = Color::BLACK;
/// Text and glyphs over a video or a dark overlay.
pub const ON_MEDIA: Color = Color::WHITE;
/// A label or button over a video (`bg-black/55`), and hovered (`/75`).
pub const OVERLAY: Color = rgba(0x000000, 0.55);
pub const OVERLAY_HOVER: Color = rgba(0x000000, 0.75);
/// The caption over the call lobby's camera preview (`bg-black/60`).
pub const OVERLAY_CAPTION: Color = rgba(0x000000, 0.6);
/// The call lobby's camera preview while the camera is off.
pub const PREVIEW: Color = hex(0x0f1012);
/// The mic meter's loud bars.
pub const METER_HOT: Color = hex(0xe0a030);
/// The ringing dialog's Decline button (`bg-[#d9302c]`).
pub const DECLINE: Color = hex(0xd9302c);
/// The ringing dialog's shadow (`0 24px 64px rgba(0,0,0,.45)`).
pub const RINGING_SHADOW: Shadow = shadow(24.0, 64.0, 0.45);
/// A transfer's route tag (`bg-white/[.06]`), the same in both modes.
pub const TAG_FILL: Color = rgba(0xffffff, 0.06);
/// The file store meter's segments (the web UI's): accent for shared files, blue for downloads, grey for partials.
pub const STORE_SEGMENTS: [Color; 3] = [hex(0xff4f00), hex(0x4f8cff), hex(0x6b6f78)];

/// `oklch(26% 0.03 hue)`, a call tile's fill behind the avatar while the camera is off.
pub fn tile_color(hue: u32) -> Color {
    oklch(0.26, 0.03, hue as f32)
}

// A profile-theme card (`[data-profile-theme]`, `lib/profile-theme.ts`): white text and translucent black panels over
// the person's own gradient, the same in both modes.
/// Text on a themed card (`--text`, `--text-strong`).
pub const THEMED_TEXT: Color = Color::WHITE;
pub const THEMED_MUTED: Color = hex(0xe4e6ea);
pub const THEMED_LINK: Color = hex(0xcfe3ff);
/// The grouped panel (`bg-profile-panel`) and chips (`bg-border-strong`) on a themed card.
pub const THEMED_PANEL: Color = rgba(0x000000, 0.32);
pub const THEMED_CHIP: Color = rgba(0x000000, 0.42);
/// A secondary button on a themed card (`--elevated`), hovered (`--hover`); a ghost one hovered.
pub const THEMED_BUTTON: Color = rgba(0x000000, 0.34);
pub const THEMED_BUTTON_HOVER: Color = rgba(0x000000, 0.48);
pub const THEMED_GHOST_HOVER: Color = rgba(0x000000, 0.22);
/// A field on a themed card (`--input`, `--input-border`).
pub const THEMED_INPUT: Color = rgba(0x000000, 0.34);
pub const THEMED_INPUT_BORDER: Color = rgba(0xffffff, 0.28);
/// The shade behind a server's name at the top of its banner (`from-black/55`), fading to nothing below.
pub const BANNER_SHADE: Color = rgba(0x000000, 0.55);
/// A round button on a profile banner (`BANNER_BUTTON`: black at 50 %, 70 % hovered).
pub const BANNER_BUTTON: Color = rgba(0x000000, 0.5);
pub const BANNER_BUTTON_HOVER: Color = rgba(0x000000, 0.7);
/// The web UI's native checkboxes and radios (Chromium's dark controls, the settings pages): the unchecked fill and
/// edge, and the white of a tick and of the gap around a chosen radio's dot. The same in both modes.
pub const NATIVE_FILL: Color = hex(0x3b3b3b);
pub const NATIVE_EDGE: Color = hex(0x6b6b6b);
pub const NATIVE_ON: Color = Color::WHITE;
/// The Settings search field's faint edge (`border-white/[0.06]`), the same in both modes.
pub const SEARCH_EDGE: Color = rgba(0xffffff, 0.06);
/// A role with no colour of its own (`#99aab5`).
pub const ROLE_DEFAULT: Color = hex(0x99aab5);

// Chat (`chat.css`), the same in both modes.
/// The round download and update buttons hovered (`bg-success/28`).
pub const SUCCESS_TINT_HOVER: Color = rgba(0x23a55a, 0.28);
/// A file's type tag when the file can run code.
pub const DANGER_TAG: Color = rgba(0xd0105a, 0.2);
/// A failed file card's edge.
pub const DANGER_EDGE: Color = rgba(0xfa7679, 0.4);
/// A reaction of your own, and hovered.
pub const REACTION_MINE: Color = rgba(0xff4f00, 0.12);
pub const REACTION_MINE_HOVER: Color = rgba(0xff4f00, 0.2);
/// A reaction (and the add-reaction button) hovered; at rest they use [`TAG_FILL`].
pub const TAG_FILL_HOVER: Color = rgba(0xffffff, 0.1);
/// The message toolbar's shadow (`0 1px 3px rgba(0,0,0,.3)`).
pub const TOOLBAR_SHADOW: Shadow = shadow(1.0, 3.0, 0.3);

/// A colour a person picked (a profile theme's `[r, g, b]`).
pub const fn rgb8([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb8(r, g, b)
}

/// A `0xRRGGBB` colour from data (a banner preset).
pub const fn hex_color(rgb: u32) -> Color {
    hex(rgb)
}

/// `oklch(48% 0.14 hue)`, the fallback fill of avatars and server tiles, in sRGB.
pub fn hue_color(hue: u32) -> Color {
    oklch(0.48, 0.14, hue as f32)
}

/// An OKLCH colour in sRGB, clamped into gamut.
pub fn oklch(l: f32, c: f32, h_deg: f32) -> Color {
    let h = h_deg.to_radians();
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
    let g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
    let bl = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;
    let gamma = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        }
    };
    Color::from_rgb(gamma(r), gamma(g), gamma(bl))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_themes_resolve_back_to_their_palette() {
        assert_eq!(Palette::of(&theme(Mode::Dark)).mode, Mode::Dark);
        assert_eq!(Palette::of(&theme(Mode::Light)).mode, Mode::Light);
        assert_eq!(Palette::of(&Theme::Dark).mode, Mode::Dark, "the app's current Theme::Dark maps to the dark palette");
        assert_eq!(Palette::of(&Theme::Light).mode, Mode::Light);
    }

    #[test]
    fn text_passes_aa_on_every_surface_in_both_modes() {
        for p in [&DARK, &LIGHT] {
            for surface in [p.rail, p.sidebar, p.chat, p.panel, p.ink, p.input] {
                for (name, text) in [("text", p.text), ("strong", p.text_strong), ("muted", p.muted), ("link", p.link)] {
                    assert!(contrast(text, surface) >= 4.5, "{:?} {name} on {surface:?}: {}", p.mode, contrast(text, surface));
                }
            }
            for surface in [p.chat, p.panel, p.ink] {
                assert!(contrast(p.accent_text, surface) >= 4.5, "{:?} accent text", p.mode);
                assert!(contrast(p.danger_text, surface) >= 4.5, "{:?} danger text", p.mode);
            }
            assert!(contrast(p.on_accent, p.accent) >= 4.5);
            assert!(contrast(p.on_accent, p.danger) >= 4.5);
        }
    }
}
