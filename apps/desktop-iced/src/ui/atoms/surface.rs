//! Atom: a container in one of the kit's surfaces (a card, a dialog, a patch of a palette role). Pages lay out with
//! plain `container`s and give one a look only through [`surface`], so every surface's look lives in `ui/style.rs`.

use iced::widget::container::{self, Container};
use iced::{Background, Color, Element, Theme};

use crate::ui::palette::Palette;
use crate::ui::style::container as s;
use crate::ui::style::container::Pill;

/// A surface's look. Each is one style of `ui/style.rs`'s `container` module.
#[derive(Clone, Copy, Debug)]
pub enum Surface {
    Card,
    CardRound,
    Dialog,
    DialogFooter,
    Panel,
    PanelRow,
    Raised,
    Sunken,
    Menu,
    Band,
    Ink,
    Scrim,
    Toolbar,
    DangerNote,
    SidebarNote,
    LevelTrack,
    PictureDrop,
    PlusBadge,
    Preview,
    Live,
    Grip,
    Cutout,
    Ringing,
    /// A plain surface in the palette role `pick` (the rail, the sidebar, the chat pane).
    Fill(fn(&Palette) -> Color),
    /// A section band in the palette role `pick`.
    Section(fn(&Palette) -> Color),
    /// A rounded patch of the palette role `pick` with this corner radius.
    Patch(fn(&Palette) -> Color, f32),
    /// A rounded patch of a computed colour (a swatch's sample, a role's colour).
    PatchColor(Color, f32),
    /// A ring of the palette role `pick`: width, radius.
    Hoop(fn(&Palette) -> Color, f32, f32),
    /// A computed colour (an avatar tile's fill).
    FillColor(Color),
    /// A background (a gradient banner).
    Background(Background),
    /// A background rounded on the top corners only.
    TopRounded(Background, f32),
    /// A computed fill with a radius and an edge colour.
    Outlined(Color, f32, Color),
    /// A filled block with this radius.
    Block(Color, f32),
    /// A picture's frame with this radius.
    Media(f32),
    /// A caption overlay (`true`) or a plain dim overlay, with this radius.
    Overlay(bool, f32),
    /// A speaking ring at this opacity.
    Ring(f32),
    /// A radio's mark, filled when selected.
    RadioMark(bool),
    /// A call tile in this fill, ringed while speaking.
    CallTile(Color, bool),
    /// A pill or badge.
    Pill(Pill),
    /// A patch of a computed colour with its own radius per corner (a grouped menu panel's top or bottom).
    PatchCorners(Color, iced::border::Radius),
    /// A style worked out beforehand from colours the theme does not hold (a profile card in its owner's colours).
    Fixed(container::Style),
    /// A computed fill with the body text colour (a message row's hover, mention or selection tint).
    Tinted(Color),
    /// [`Surface::Outlined`] with its own radius per corner (the composer's box under a reply bar).
    OutlinedCorners(Color, iced::border::Radius, Color),
}

impl Surface {
    /// The surface's container style in `theme`.
    pub fn style(self, theme: &Theme) -> container::Style {
        match self {
            Surface::Card => s::card(theme),
            Surface::CardRound => s::card_round(theme),
            Surface::Dialog => s::dialog(theme),
            Surface::DialogFooter => s::dialog_footer(theme),
            Surface::Panel => s::panel(theme),
            Surface::PanelRow => s::panel_row(theme),
            Surface::Raised => s::raised(theme),
            Surface::Sunken => s::sunken(theme),
            Surface::Menu => s::menu(theme),
            Surface::Band => s::band(theme),
            Surface::Ink => s::ink(theme),
            Surface::Scrim => s::scrim(theme),
            Surface::Toolbar => s::toolbar(theme),
            Surface::DangerNote => s::danger_note(theme),
            Surface::SidebarNote => s::sidebar_note(theme),
            Surface::LevelTrack => s::level_track(theme),
            Surface::PictureDrop => s::picture_drop(theme),
            Surface::PlusBadge => s::plus_badge(theme),
            Surface::Preview => s::preview(theme),
            Surface::Live => s::live(theme),
            Surface::Grip => s::grip(theme),
            Surface::Cutout => s::cutout(theme),
            Surface::Ringing => s::ringing(theme),
            Surface::Fill(pick) => s::fill_of(pick)(theme),
            Surface::Section(pick) => s::section(pick)(theme),
            Surface::Patch(pick, r) => s::patch(pick, r)(theme),
            Surface::PatchColor(c, r) => s::patch_color(c, r)(theme),
            Surface::Hoop(pick, w, r) => s::hoop(pick, w, r)(theme),
            Surface::FillColor(c) => s::fill(c)(theme),
            Surface::Background(b) => s::background(b)(theme),
            Surface::TopRounded(b, r) => s::top_rounded(b, r)(theme),
            Surface::Outlined(c, r, edge) => s::outlined(c, r, edge)(theme),
            Surface::Block(c, r) => s::block(c, r)(theme),
            Surface::Media(r) => s::media(r)(theme),
            Surface::Overlay(caption, r) => s::overlay(caption, r)(theme),
            Surface::Ring(alpha) => s::ring(alpha)(theme),
            Surface::RadioMark(on) => s::radio_mark(on)(theme),
            Surface::CallTile(c, speaking) => s::call_tile(c, speaking)(theme),
            Surface::Pill(kind) => s::pill_of(kind)(theme),
            Surface::PatchCorners(c, r) => s::patch_color(c, r)(theme),
            Surface::Fixed(style) => s::fixed(style)(theme),
            Surface::Tinted(c) => s::surface(Palette::of(theme), c),
            Surface::OutlinedCorners(c, r, edge) => s::outlined(c, r, edge)(theme),
        }
    }
}

/// `content` in a container with the look of `surface`; set padding, size and alignment on the result.
pub fn surface<'a, M: 'a>(content: impl Into<Element<'a, M>>, surface: Surface) -> Container<'a, M> {
    iced::widget::container(content).style(move |t| surface.style(t))
}
