//! How a profile card looks (`profile/banner.ts`, `lib/profile-theme.ts`): the banner (the person's picture, then a
//! preset gradient, then their primary colour, then the hue of their id) and, when they set profile colours, the card
//! drawn as their vertical gradient with white text and translucent panels on it.

use dissent_ui_model::profile_theme::{theme_colors, ProfileTheme, Rgb, ThemeColors};
use dissent_ui_model::server::BANNER_PRESETS;
use iced::widget::{container, image, Space};
use iced::{border, Background, Color, Element, Length};

use crate::ui::palette;
use crate::ui::atoms::{surface, Surface};
use crate::ui::{style, tokens, ImageCache, ImageKind, Palette};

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

pub fn rgb(c: Rgb) -> Color {
    palette::rgb8(c)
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
        match colors {
            Some(c) => Ink {
                strong: palette::THEMED_TEXT,
                text: palette::THEMED_TEXT,
                muted: palette::THEMED_MUTED,
                link: palette::THEMED_LINK,
                panel: palette::THEMED_PANEL,
                chip: palette::THEMED_CHIP,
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
    style::container::profile_card(p, colors.map(|c| (rgb(c.top), rgb(c.bottom), rgb(c.edge_top))), shadow)
}

/// The fill behind a banner without a loaded picture: a preset, the primary colour, or the hue gradient.
pub fn banner_fill(look: &ProfileLook<'_>) -> Background {
    if let Some((_, a, b)) = look.preset.and_then(|i| BANNER_PRESETS.get(i as usize)) {
        return Background::Gradient(iced::gradient::Linear::new(iced::Radians(135f32.to_radians())).add_stop(0.0, palette::hex_color(*a)).add_stop(1.0, palette::hex_color(*b)).into());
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
    surface(Space::new(), Surface::TopRounded(banner_fill(look), tokens::R2)).width(Length::Fill).height(height).into()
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
