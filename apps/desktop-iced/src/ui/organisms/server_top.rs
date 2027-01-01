//! Organism: the top of a server's channel column (`ServerTop` in `sidebar.tsx`). With a banner (an uploaded picture or
//! a preset gradient), the banner fills the top of the column at 16:9 with the server name over it, and it collapses
//! into the plain 56 px header as the channel list scrolls, as Discord does. Without one, the plain header.

use dissent_ui_model::server::BANNER_PRESETS;
use iced::widget::{column, container, image, stack, Space};
use iced::{Background, Color, ContentFit, Element, Length};

use super::header::header_bar_padded;
use crate::ui::atoms::avatar::hue_of;
use crate::ui::atoms::separator;
use crate::ui::palette::{hex_color, hue_color, BANNER_SHADE};
use crate::ui::style;
use crate::ui::tokens::{HEADER_H, S2, SIDEBAR_W};

/// The column's inner width: the sidebar less its 1 px edge.
const WIDTH: f32 = SIDEBAR_W - 1.0;
/// The shade behind the name at the top of an open banner (`h-16 from-black/55`).
const SHADE_H: f32 = 64.0;
/// The name switches to white text once the banner is this open (`open > 0.35`).
const ON_BANNER: f32 = 0.35;

/// A server's banner: its decoded picture once loaded, else its preset, else (while the picture loads) its hue.
#[derive(Clone, Copy)]
pub struct ServerBanner<'a> {
    pub picture: Option<&'a image::Handle>,
    pub preset: Option<u8>,
    pub community: &'a str,
}

/// The banner's height and how open it is (1 open, 0 collapsed into the header) with the list scrolled `y` px.
pub fn banner_open(y: f32) -> (f32, f32) {
    let full = WIDTH * 9.0 / 16.0;
    let height = (full - y.max(0.0)).max(HEADER_H);
    (height, (height - HEADER_H) / (full - HEADER_H))
}

/// Whether the name sits on the banner (white text, a dark hover) rather than on the plain header.
pub fn on_banner(banner: bool, y: f32) -> bool {
    banner && banner_open(y).1 > ON_BANNER
}

/// The column's top: `head` (the server name button) over the banner when there is one, else in the plain header.
pub fn server_top<'a, M: 'a>(banner: Option<ServerBanner<'a>>, head: Element<'a, M>, y: f32) -> Element<'a, M> {
    let Some(b) = banner else {
        return header_bar_padded(head, None, [0.0, S2]);
    };
    let (height, open) = banner_open(y);
    let fill: Element<'a, M> = match (b.picture, b.preset.and_then(|i| BANNER_PRESETS.get(i as usize))) {
        (Some(handle), _) => image(handle.clone()).width(Length::Fill).height(height).content_fit(ContentFit::Cover).opacity(open).into(),
        (None, preset) => {
            let background = match preset {
                // A 135° gradient: from the top left to the bottom right.
                Some((_, a, c)) => Background::Gradient(
                    iced::gradient::Linear::new(std::f32::consts::FRAC_PI_4 * 3.0).add_stop(0.0, hex_color(*a).scale_alpha(open)).add_stop(1.0, hex_color(*c).scale_alpha(open)).into(),
                ),
                None => Background::Color(hue_color(hue_of(b.community)).scale_alpha(open)),
            };
            container(Space::new()).width(Length::Fill).height(height).style(style::container::background(background)).into()
        }
    };
    let shade = Background::Gradient(iced::gradient::Linear::new(std::f32::consts::PI).add_stop(0.0, BANNER_SHADE.scale_alpha(open)).add_stop(1.0, Color::TRANSPARENT).into());
    let shade = container(Space::new()).width(Length::Fill).height(SHADE_H.min(height)).style(style::container::background(shade));
    let bar = container(head).padding([0.0, S2]).height(HEADER_H - 1.0).center_y(HEADER_H - 1.0).width(Length::Fill);
    column![container(stack![fill, shade, bar]).width(Length::Fill).height(height - 1.0).clip(true), separator()].into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_collapses_into_the_header_as_the_list_scrolls() {
        let full = WIDTH * 9.0 / 16.0;
        assert_eq!(banner_open(0.0), (full, 1.0));
        assert_eq!(banner_open(-20.0), (full, 1.0), "overscroll keeps it open");
        let (h, open) = banner_open(full - HEADER_H);
        assert_eq!(h, HEADER_H);
        assert_eq!(open, 0.0);
        assert_eq!(banner_open(1000.0), (HEADER_H, 0.0), "it never gets shorter than the header");
        assert!(on_banner(true, 0.0));
        assert!(!on_banner(true, full));
        assert!(!on_banner(false, 0.0), "no banner, no white name");
    }
}
