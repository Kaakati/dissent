//! Atom: a person's or server's picture (`user-avatar.tsx`): a circle with the decoded picture, or initials on the
//! id's hue, with an optional presence dot whose shape (not only its colour) tells the state (`.presence` in
//! `shell.css`).
//!
//! Takes plain values only: the presence is this module's [`Presence`] (organisms convert the engine's status into it).

use iced::widget::{container, image, pin, stack, text, Space};
use iced::{border, Background, Border, Color, ContentFit, Element, Length, Theme};

use crate::ui::fonts;
use crate::ui::palette::{Palette, ON_HUE};
pub use crate::ui::palette::{hue_color, oklch};

/// What the presence dot shows: the same four states as the engine's status, as plain UI data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Presence {
    Online,
    Idle,
    Dnd,
    Offline,
}

/// `--avatar-*`: 16, 24, 32, 40 and 80 px.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

impl AvatarSize {
    pub fn px(self) -> f32 {
        match self {
            AvatarSize::Xs => 16.0,
            AvatarSize::Sm => 24.0,
            AvatarSize::Md => 32.0,
            AvatarSize::Lg => 40.0,
            AvatarSize::Xl => 80.0,
        }
    }

    /// The initials' size.
    pub fn font(self) -> f32 {
        match self {
            AvatarSize::Xs => 7.0,
            AvatarSize::Sm => 9.0,
            AvatarSize::Md => 11.0,
            AvatarSize::Lg => 14.0,
            AvatarSize::Xl => 27.0,
        }
    }

    /// The presence dot's diameter and how far it sits past the avatar's bottom-right edge.
    fn dot(self) -> (f32, f32) {
        match self {
            AvatarSize::Xl => (18.0, 0.0),
            AvatarSize::Xs | AvatarSize::Sm => (8.0, 1.0),
            _ => (10.0, 2.0),
        }
    }
}

/// An avatar. `seed` is the id whose hue colours the fallback (one person keeps one colour everywhere).
pub struct Avatar<'a> {
    seed: &'a str,
    name: &'a str,
    picture: Option<image::Handle>,
    size: AvatarSize,
    presence: Option<Presence>,
    ring: Option<Color>,
    speaking: bool,
    /// A size off the scale, with its initials' size: a call tile's avatar grows with the tile.
    custom: Option<(f32, f32)>,
}

impl<'a> Avatar<'a> {
    pub fn new(seed: &'a str, name: &'a str) -> Self {
        Self { seed, name, picture: None, size: AvatarSize::Md, presence: None, ring: None, speaking: false, custom: None }
    }

    /// The decoded picture (`ImageCache::get(ImageKind::Avatar, path)`); initials show while it is `None`.
    pub fn picture(mut self, picture: Option<&image::Handle>) -> Self {
        self.picture = picture.cloned();
        self
    }

    pub fn size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }

    /// The dot's state; takes anything that converts into a [`Presence`] (the engine's status does).
    pub fn presence<P: Into<Presence>>(mut self, presence: Option<P>) -> Self {
        self.presence = presence.map(Into::into);
        self
    }

    /// The surface the dot sits on, drawn as its ring (`--presence-ring`). Defaults to the sidebar colour.
    pub fn ring(mut self, surface: Color) -> Self {
        self.ring = Some(surface);
        self
    }

    /// A diameter off the scale, with the initials at `font` px (a call tile's avatar, `h-[min(6rem,55%)]`).
    pub fn custom_px(mut self, px: f32, font: f32) -> Self {
        self.custom = Some((px, font));
        self
    }

    /// A 2 px success ring while the person speaks in a call.
    pub fn speaking(mut self, speaking: bool) -> Self {
        self.speaking = speaking;
        self
    }
}

impl<'a, M: 'a> From<Avatar<'a>> for Element<'a, M> {
    fn from(a: Avatar<'a>) -> Self {
        let (px, font) = a.custom.unwrap_or((a.size.px(), a.size.font()));
        let face: Element<'a, M> = match a.picture {
            Some(handle) => image(handle)
                .width(px)
                .height(px)
                .content_fit(ContentFit::Cover)
                .border_radius(px / 2.0)
                .into(),
            None => {
                let fill = hue_color(hue_of(a.seed));
                container(text(initials(a.name)).size(font).font(fonts::SEMIBOLD).color(ON_HUE))
                    .center(px)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(fill)),
                        border: border::rounded(px / 2.0),
                        ..Default::default()
                    })
                    .into()
            }
        };
        let mut layers = vec![face];
        if a.speaking {
            layers.push(
                container(Space::new())
                    .width(px)
                    .height(px)
                    .style(move |theme: &Theme| container::Style {
                        border: Border { color: Palette::of(theme).success, width: 2.0, radius: (px / 2.0).into() },
                        ..Default::default()
                    })
                    .into(),
            );
        }
        if let Some(presence) = a.presence {
            let (dot, out) = a.size.dot();
            let ring_w = 3.0;
            let at = px - dot + out - ring_w;
            layers.push(pin(presence_dot(presence, dot, ring_w, a.ring)).x(at).y(at).into());
        }
        stack(layers).width(px).height(px).into()
    }
}

/// The presence glyph: green dot; amber crescent (idle); red dot with a white bar (do not disturb); hollow ring
/// (offline). `ring_w` px of the surface colour surround it.
pub fn presence_dot<'a, M: 'a>(presence: Presence, dot: f32, ring_w: f32, ring: Option<Color>) -> Element<'a, M> {
    let ring_of = move |p: &Palette| ring.unwrap_or(p.sidebar);
    let circle = move |d: f32, fill: fn(&Palette) -> Color| {
        container(Space::new()).width(d).height(d).style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(fill(Palette::of(theme)))),
            border: border::rounded(d / 2.0),
            ..Default::default()
        })
    };
    let glyph: Element<'a, M> = match presence {
        Presence::Online => circle(dot, |p| p.success).into(),
        Presence::Dnd => {
            let bar = container(Space::new()).width(dot * 0.56).height((dot * 0.2).max(2.0)).style(|_| container::Style {
                background: Some(Background::Color(ON_HUE)),
                border: border::rounded(1.0),
                ..Default::default()
            });
            stack![circle(dot, |p| p.danger), container(bar).center(dot)].into()
        }
        Presence::Idle => {
            let cut = dot * 0.9;
            let cutout = container(Space::new()).width(cut).height(cut).style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(ring_of(Palette::of(theme)))),
                border: border::rounded(cut / 2.0),
                ..Default::default()
            });
            stack![circle(dot, |p| p.warn), pin(cutout).x(dot * 0.4).y(-dot * 0.3)].width(dot).height(dot).into()
        }
        Presence::Offline => container(Space::new())
            .width(dot)
            .height(dot)
            .style(move |theme: &Theme| {
                let p = Palette::of(theme);
                container::Style {
                    background: Some(Background::Color(ring_of(p))),
                    border: Border { color: p.offline, width: (dot * 0.2).max(2.0), radius: (dot / 2.0).into() },
                    ..Default::default()
                }
            })
            .into(),
    };
    let outer = dot + ring_w * 2.0;
    container(glyph)
        .center(Length::Fixed(outer))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(ring_of(Palette::of(theme)))),
            border: border::rounded(outer / 2.0),
            ..Default::default()
        })
        .into()
}

/// The stable hue of an id (`hueOf` in `lib/identity.ts`, the same hash, so a person keeps the web UI's colour).
pub fn hue_of(seed: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for ch in seed.chars() {
        h = (h ^ ch as u32).wrapping_mul(0x0100_0193);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h % 360
}

/// Up to two letters: the first two words, or the first and last of three or more; one word gives its first two
/// letters (`initials` in `lib/identity.ts`).
pub fn initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    match parts.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [first, .., last] if parts.len() > 2 => first.chars().take(1).chain(last.chars().take(1)).collect::<String>().to_uppercase(),
        [first, second, ..] => first.chars().take(1).chain(second.chars().take(1)).collect::<String>().to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_match_the_web_ui() {
        assert_eq!(initials("Open Source Arabic"), "OA");
        assert_eq!(initials("Book Club"), "BC");
        assert_eq!(initials("alice"), "AL");
        assert_eq!(initials("   "), "?");
        assert_eq!(initials("é z"), "ÉZ");
    }

    #[test]
    fn the_hue_hash_is_the_web_uis() {
        // Values computed with lib/identity.ts `hueOf` in node.
        for (seed, hue) in [("", 169), ("abc", 169), ("alice", 322), ("Book Club", 49), ("ünï😀", 100)] {
            assert_eq!(hue_of(seed), hue, "{seed:?}");
        }
    }

    #[test]
    fn oklch_hits_known_srgb_values() {
        let white = oklch(1.0, 0.0, 0.0);
        assert!((white.r - 1.0).abs() < 0.01 && (white.g - 1.0).abs() < 0.01 && (white.b - 1.0).abs() < 0.01);
        // oklch(48% 0.14 30) is about rgb(160, 58, 52).
        let red = hue_color(30);
        assert!((red.r * 255.0 - 160.0).abs() < 6.0 && (red.g * 255.0 - 58.0).abs() < 8.0, "{red:?}");
    }
}
