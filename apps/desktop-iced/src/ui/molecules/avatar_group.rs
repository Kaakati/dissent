//! Molecule: a group conversation's picture (`GroupAvatar` in `sidebar.tsx`): two members' faces, the second over the
//! first's bottom-right, ringed in the surface it sits on.

use iced::widget::{container, image, pin, text, Space, Stack};
use iced::{border, Background, Color, ContentFit, Element, Theme};

use crate::ui::atoms::avatar::{hue_of, initials};
use crate::ui::fonts;
use crate::ui::palette::{hue_color, Palette, ON_HUE};

/// One face: the member's id (its hue colours the fallback), name (for the initials) and decoded picture.
pub struct Face<'a> {
    pub seed: &'a str,
    pub name: &'a str,
    pub picture: Option<&'a image::Handle>,
}

/// The two faces. `large` is the rail's 48 px with 28 px faces; otherwise the sidebar's 32 px with 20 px faces.
/// `ring` is the surface under it (the rail or the sidebar).
pub fn avatar_group<'a, M: 'a>(faces: [Option<Face<'a>>; 2], large: bool, ring: fn(&Palette) -> Color) -> Element<'a, M> {
    let (box_px, face_px, font, ring_w) = if large { (48.0, 28.0, 9.0, 2.0) } else { (32.0, 20.0, 7.0, 2.0) };
    let face = |f: Face<'a>| -> Element<'a, M> {
        match f.picture {
            Some(h) => image(h.clone()).width(face_px).height(face_px).content_fit(ContentFit::Cover).border_radius(face_px / 2.0).into(),
            None => {
                let fill = hue_color(hue_of(f.seed));
                container(text(initials(f.name)).size(font).font(fonts::SEMIBOLD).color(ON_HUE).line_height(1.0))
                    .center(face_px)
                    .style(move |_| container::Style { background: Some(Background::Color(fill)), border: border::rounded(face_px / 2.0), ..container::Style::default() })
                    .into()
            }
        }
    };
    // A fixed base, with the faces pinned over it: a layer in a fixed-size stack would be stretched to its size.
    let mut layers: Vec<Element<'a, M>> = vec![Space::new().width(box_px).height(box_px).into()];
    let [a, b] = faces;
    if let Some(a) = a {
        layers.push(pin(face(a)).into());
    }
    if let Some(b) = b {
        let ringed = container(face(b))
            .padding(ring_w)
            .style(move |t: &Theme| container::Style { background: Some(Background::Color(ring(Palette::of(t)))), border: border::rounded(face_px), ..container::Style::default() });
        let at = box_px - face_px - ring_w;
        layers.push(pin(ringed).x(at).y(at).into());
    }
    Stack::with_children(layers).into()
}
