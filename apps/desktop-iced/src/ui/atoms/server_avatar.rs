//! Atom: a server's icon (`server-card.tsx`, the rail, the DM panel): a rounded square in the server's hue with its
//! initials (or its picture), optionally set in a ring of a surface colour so it can sit over a banner's edge.

use iced::widget::{container, image, stack, text};
use iced::{border, Background, Border, Color, ContentFit, Element, Font};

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
    weight: Font,
    tight: bool,
    over_initials: bool,
    ring: Option<(f32, Role)>,
    outline: Option<(f32, Role)>,
}

impl<'a> ServerAvatar<'a> {
    /// A 48 px icon with 16 px corners and 18 px initials (the rail's size).
    pub fn new(seed: &'a str, name: &'a str) -> Self {
        Self { seed, name, picture: None, px: 48.0, radius: 16.0, font: 18.0, weight: fonts::BOLD, tight: false, over_initials: false, ring: None, outline: None }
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

    /// The initials' font (bold by default), and `tight` sets them on a line as high as the text (the rail's).
    pub fn initials(mut self, weight: Font, tight: bool) -> Self {
        self.weight = weight;
        self.tight = tight;
        self
    }

    /// The picture is drawn over the initials, so they show through a picture's transparent parts (the rail).
    pub fn over_initials(mut self) -> Self {
        self.over_initials = true;
        self
    }

    /// A `width` px edge in `color` drawn over the icon's border (the rail's drop target), its size unchanged.
    pub fn outline(mut self, width: f32, color: Role) -> Self {
        self.outline = Some((width, color));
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
        let letters = || -> Element<'a, M> {
            let fill = hue_color(hue_of(a.seed));
            let mut label = text(initials(a.name)).size(a.font).font(a.weight).color(ON_HUE);
            if a.tight {
                label = label.line_height(1.0);
            }
            container(label).center(px).style(move |_| container::Style { background: Some(Background::Color(fill)), border: border::rounded(radius), ..Default::default() }).into()
        };
        let face: Element<'a, M> = match a.picture.clone() {
            Some(handle) => {
                let picture = image(handle).width(px).height(px).content_fit(ContentFit::Cover).border_radius(radius);
                if a.over_initials {
                    stack![letters(), picture].into()
                } else {
                    picture.into()
                }
            }
            None => letters(),
        };
        let face = match a.outline {
            None => face,
            Some((width, color)) => container(face).style(move |t| container::Style { border: Border { color: color(Palette::of(t)), width, radius: radius.into() }, ..Default::default() }).into(),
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
