//! How a profile card looks (`profile/banner.ts`, `lib/profile-theme.ts`): the banner (the person's picture, then a
//! preset gradient, then their primary colour, then the hue of their id) and, when they set profile colours, the card
//! drawn as their vertical gradient with white text and translucent panels on it.

use dissent_ui_model::profile_theme::{theme_colors, ProfileTheme, Rgb, ThemeColors};
use dissent_ui_model::server::BANNER_PRESETS;
use iced::widget::{container, image, Space};
use iced::{border, Background, Border, Color, Element, Length};

use crate::ui::{tokens, ImageCache, ImageKind, Palette};

/// What a profile shows of itself: the banner fields and the colours of a `UserView` or `MeView`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProfileLook<'a> {
    pub seed: &'a str,
    pub banner: Option<&'a str>,
    pub poster: Option<&'a str>,
    pub preset: Option<u8>,
    pub theme: Option<(Rgb, Rgb)>,
}

impl<'a> ProfileLook<'a> {
    pub fn of_user(v: &'a dissent_core::UserView) -> Self {
        Self { seed: &v.root_id, banner: v.banner.as_deref(), poster: v.banner_poster.as_deref(), preset: v.banner_preset, theme: v.theme.map(|t| (t.primary, t.accent)) }
    }

    pub fn of_me(v: &'a dissent_core::MeView) -> Self {
        Self { seed: &v.root_id, banner: v.banner.as_deref(), poster: v.banner_poster.as_deref(), preset: v.banner_preset, theme: v.theme.map(|t| (t.primary, t.accent)) }
    }

    /// The picture file the banner shows: the still frame of an animated one (the app does not play them), else the
    /// picture itself.
    pub fn picture(&self) -> Option<&'a str> {
        self.poster.or(self.banner)
    }

    /// The card's colours when the profile has a theme.
    pub fn colors(&self) -> Option<ThemeColors> {
        self.theme.map(|(primary, accent)| theme_colors(&ProfileTheme { primary, accent }))
    }
}

pub fn rgb([r, g, b]: Rgb) -> Color {
    Color::from_rgb8(r, g, b)
}

/// The colours a card's contents use: the app's own, or on a themed card the ones `[data-profile-theme]` sets.
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    pub strong: Color,
    pub text: Color,
    pub muted: Color,
    pub link: Color,
    /// The grouped panel (`bg-profile-panel`).
    pub panel: Color,
    /// Chips (`bg-border-strong`).
    pub chip: Color,
    /// The ring around the avatar and its presence dot.
    pub ring: Color,
    pub themed: bool,
}

impl Ink {
    pub fn new(p: &Palette, colors: Option<ThemeColors>) -> Self {
        let black = |a: f32| Color { a, ..Color::BLACK };
        match colors {
            Some(c) => Ink {
                strong: Color::WHITE,
                text: Color::WHITE,
                muted: Color::from_rgb8(0xe4, 0xe6, 0xea),
                link: Color::from_rgb8(0xcf, 0xe3, 0xff),
                panel: black(0.32),
                chip: black(0.42),
                ring: rgb(c.ring),
                themed: true,
            },
            None => Ink { strong: p.text_strong, text: p.text, muted: p.muted, link: p.link, panel: p.panel, chip: p.border_strong, ring: p.ink, themed: false },
        }
    }
}

/// The card behind a profile: `bg-ink`, or the theme's gradient top to bottom with its edge colour, rounded, with the
/// menu shadow.
pub fn card_style(p: &Palette, colors: Option<ThemeColors>, shadow: iced::Shadow) -> container::Style {
    match colors {
        Some(c) => container::Style {
            background: Some(Background::Gradient(iced::gradient::Linear::new(std::f32::consts::PI).add_stop(0.0, rgb(c.top)).add_stop(1.0, rgb(c.bottom)).into())),
            border: Border { color: rgb(c.edge_top), width: 1.0, radius: tokens::R2.into() },
            shadow,
            ..container::Style::default()
        },
        None => container::Style { background: Some(Background::Color(p.ink)), border: border::rounded(tokens::R2), shadow, ..container::Style::default() },
    }
}

/// The fill behind a banner without a loaded picture: a preset, the primary colour, or the hue gradient.
pub fn banner_fill(look: &ProfileLook<'_>) -> Background {
    if let Some((_, a, b)) = look.preset.and_then(|i| BANNER_PRESETS.get(i as usize)) {
        let hex = |c: u32| Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8);
        return Background::Gradient(iced::gradient::Linear::new(iced::Radians(135f32.to_radians())).add_stop(0.0, hex(*a)).add_stop(1.0, hex(*b)).into());
    }
    if let Some((primary, _)) = look.theme {
        return Background::Color(rgb(primary));
    }
    super::rows::banner_background(look.seed)
}

/// The banner, `height` tall with rounded top corners: the picture once loaded, otherwise its fill.
pub fn banner<'a, M: 'a>(images: &ImageCache, look: &ProfileLook<'_>, height: f32) -> Element<'a, M> {
    let top = border::Radius { top_left: tokens::R2, top_right: tokens::R2, bottom_left: 0.0, bottom_right: 0.0 };
    if let Some(h) = look.picture().and_then(|p| images.get(ImageKind::Picture, std::path::Path::new(p))) {
        return image(h.clone()).width(Length::Fill).height(height).content_fit(iced::ContentFit::Cover).border_radius(top).into();
    }
    let fill = banner_fill(look);
    container(Space::new()).width(Length::Fill).height(height).style(move |_| container::Style { background: Some(fill), border: Border { radius: top, ..Border::default() }, ..container::Style::default() }).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_prefers_a_preset_then_the_theme_then_the_hue() {
        let base = ProfileLook { seed: "abc", ..ProfileLook::default() };
        assert!(matches!(banner_fill(&base), Background::Gradient(_)), "the hue gradient");
        let themed = ProfileLook { theme: Some(([10, 20, 30], [40, 50, 60])), ..base };
        assert_eq!(banner_fill(&themed), Background::Color(rgb([10, 20, 30])), "the primary colour");
        let preset = ProfileLook { preset: Some(6), ..themed };
        assert!(matches!(banner_fill(&preset), Background::Gradient(_)), "the preset wins over the theme");
        assert_eq!(ProfileLook { banner: Some("a.png"), poster: Some("a-still.png"), ..base }.picture(), Some("a-still.png"));
        assert!(themed.colors().is_some() && base.colors().is_none());
    }
}
