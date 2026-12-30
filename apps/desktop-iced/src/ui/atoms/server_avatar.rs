//! Atom: a server's icon (`server-card.tsx`, the rail, the DM panel): a rounded square in the server's hue with its
//! initials (or its picture), optionally set in a ring of a surface colour so it can sit over a banner's edge.

use iced::widget::{container, image, text};
use iced::{border, Background, Color, ContentFit, Element};

use crate::ui::atoms::avatar::{hue_of, initials};
use crate::ui::fonts;
use crate::ui::palette::{hue_color, Palette, ON_HUE};

/// A palette role, picked when drawn.
type Role = fn(&Palette) -> Color;

/// A server icon. `seed` is the server's id, whose hue fills the fallback.
pub struct ServerAvatar<'a> {
    seed: &'a str,
    name: &'a str,
    picture: Option<image::Handle>,
    px: f32,
    radius: f32,
    font: f32,
    ring: Option<(f32, Role)>,
}

impl<'a> ServerAvatar<'a> {
    /// A 48 px icon with 16 px corners and 18 px initials (the rail's size).
    pub fn new(seed: &'a str, name: &'a str) -> Self {
        Self { seed, name, picture: None, px: 48.0, radius: 16.0, font: 18.0, ring: None }
    }

    /// The decoded picture; the initials show while it is `None`.
    pub fn picture(mut self, picture: Option<&image::Handle>) -> Self {
        self.picture = picture.cloned();
        self
    }

    /// The side, the corner radius and the initials' size.
    pub fn size(mut self, px: f32, radius: f32, font: f32) -> Self {
        self.px = px;
        self.radius = radius;
        self.font = font;
        self
    }

    /// A `width` px ring in `surface`'s colour around the icon, its corners `width` larger.
    pub fn ring(mut self, width: f32, surface: Role) -> Self {
        self.ring = Some((width, surface));
        self
    }
}

impl<'a, M: 'a> From<ServerAvatar<'a>> for Element<'a, M> {
    fn from(a: ServerAvatar<'a>) -> Self {
        let (px, radius) = (a.px, a.radius);
        let face: Element<'a, M> = match a.picture {
            Some(handle) => image(handle).width(px).height(px).content_fit(ContentFit::Cover).border_radius(radius).into(),
            None => {
                let fill = hue_color(hue_of(a.seed));
                container(text(initials(a.name)).size(a.font).font(fonts::BOLD).color(ON_HUE))
                    .center(px)
                    .style(move |_| container::Style { background: Some(Background::Color(fill)), border: border::rounded(radius), ..Default::default() })
                    .into()
            }
        };
        match a.ring {
            None => face,
            Some((width, surface)) => container(face)
                .padding(width)
                .style(move |t| container::Style { background: Some(Background::Color(surface(Palette::of(t)))), border: border::rounded(radius + width), ..Default::default() })
                .into(),
        }
    }
}
