//! Atoms: a transfer's route tag and a file's type tile.

use iced::widget::{container, text};
use iced::{border, Background, Color, Element, Theme};

use crate::ui::fonts;
use crate::ui::palette::{oklch, Palette, DANGER_TAG, ON_HUE, TAG_FILL};
use crate::ui::style;
use crate::ui::tokens::{FS_META, S2};

/// A route tag ("Direct", "3 sources"): 22 px, an 11 px semibold label in `color`'s role on a faint fill, 2 px corners.
pub fn route_tag<'a, M: 'a>(label: impl text::IntoFragment<'a>, color: fn(&Palette) -> Color) -> Element<'a, M> {
    container(text(label).size(FS_META).font(fonts::SEMIBOLD).style(move |t: &Theme| text::Style { color: Some(color(Palette::of(t))) }))
        .height(22)
        .center_y(22)
        .padding([0.0, S2])
        .style(style::container::patch_color(TAG_FILL, 2.0))
        .into()
}

/// The sizes of a [`file_type_tile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileSize {
    /// 36 by 44, a 9 px label, 6 px corners (`h-11 w-9 rounded-md text-[9px]`): a transfer's row.
    Tall,
    /// 36 by 28, a 10 px label, 4 px corners: a file picked to add.
    Wide,
    /// A small tag beside a file's name in a message (`.att-ext`): a 9 px semibold label, 1 by 4 px padding, 2 px
    /// corners, muted on the strong border colour; in the danger colours when the file can run code.
    Tag { danger: bool },
}

/// A file's type ("PDF", "MP4") in bold white on the file tile's blue (`oklch(45% 0.14 220)`), or as a small tag
/// ([`TileSize::Tag`]).
pub fn file_type_tile<'a, M: 'a>(label: impl text::IntoFragment<'a>, size: TileSize) -> Element<'a, M> {
    let (h, font, radius) = match size {
        TileSize::Tall => (44.0, 9.0, 6.0),
        TileSize::Wide => (28.0, 10.0, 4.0),
        TileSize::Tag { danger } => {
            let ink: fn(&Palette) -> Color = if danger { |p| p.danger_text } else { |p| p.muted };
            let fill: fn(&Palette) -> Color = if danger { |_| DANGER_TAG } else { |p| p.border_strong };
            return container(text(label).size(9).font(fonts::SEMIBOLD).style(style::text::of(ink))).padding([1, 4]).style(style::container::patch(fill, 2.0)).into();
        }
    };
    let tile = container(text(label).size(font).font(fonts::BOLD).color(ON_HUE));
    let tile = if size == TileSize::Tall { tile.width(36).height(h) } else { tile };
    tile.center_x(36)
        .center_y(h)
        .style(move |_| container::Style { background: Some(Background::Color(oklch(0.45, 0.14, 220.0))), border: border::rounded(radius), ..Default::default() })
        .into()
}
