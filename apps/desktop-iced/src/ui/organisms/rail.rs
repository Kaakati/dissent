//! Organism: the server rail (`.rail` in `shell.css`): a 72 px column of 48 px tiles, each in a slot with the white
//! pill on its left edge (the open place, or unread) and a count badge at its bottom-right corner. The shell fills it
//! with Home, unread conversations, the servers, Add a Server and, while one is ready, the update.

use iced::widget::{button, container, image, Column, Space, Stack};
use iced::{border, Alignment, Background, Border, Color, Element, Length, Padding, Theme};

use crate::ui::atoms::{pill, scroll, unread_mark, Pill, ServerAvatar};
use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::style;
use crate::ui::tokens::{FS_UI, ICON_LG, RAIL_ITEM, RAIL_W, S1};

/// `--rail-gap`: the space between rail items.
const RAIL_GAP: f32 = 8.0;
/// The rail's tiles: `rounded-2xl`, selected or not.
const TILE_R: f32 = 16.0;
/// The rail's bottom padding, which keeps the last item clear of the floating user panel (`pb-[82px]`).
const RAIL_BOTTOM: f32 = 82.0;
/// A rail slot's height: the 48 px item and the 4 px its badge hangs below it. The rail's gap is 4 px less to match.
const RAIL_SLOT: f32 = RAIL_ITEM + 4.0;

/// The rail: `items` (from [`item`]) in a scrolling column on the rail colour.
pub fn rail<'a, M: 'a>(items: Vec<Element<'a, M>>) -> Element<'a, M> {
    let list = Column::with_children(items).spacing(RAIL_GAP - (RAIL_SLOT - RAIL_ITEM)).align_x(Alignment::Center);
    container(scroll(list.padding(Padding { top: S1, bottom: RAIL_BOTTOM, ..Padding::ZERO })).height(Length::Fill))
        .width(RAIL_W)
        .height(Length::Fill)
        .style(style::container::fill_of(|p| p.rail))
        .into()
}

/// One rail slot, 72 by 48 (`.rail-item`): the tile in the middle, the white pill on the left edge (40 px for the open
/// place, 8 px for unread), and the count badge at the tile's bottom-right corner, ringed in the rail's colour.
pub fn item<'a, M: 'a>(tile: Element<'a, M>, selected: bool, unread: bool, count: Option<String>) -> Element<'a, M> {
    let h = if selected { 40.0 } else if unread { 8.0 } else { 0.0 };
    let mut layers: Vec<Element<'a, M>> = vec![container(container(tile).center_x(RAIL_W).height(RAIL_ITEM)).height(RAIL_SLOT).into()];
    if h > 0.0 {
        layers.push(container(unread_mark(h)).height(RAIL_ITEM).align_y(Alignment::Center).into());
    }
    if let Some(n) = count {
        let badge = container(pill(n, Pill::Accent)).padding(2).style(|t: &Theme| container::Style {
            background: Some(Background::Color(Palette::of(t).rail)),
            border: border::rounded(10),
            ..container::Style::default()
        });
        // `right-2 -bottom-0.5`: 8 px in from the slot's right edge, 2 px below it; the ring adds 2 px each way.
        layers.push(container(badge).width(RAIL_W - 6.0).height(RAIL_SLOT).align_right(Length::Fill).align_bottom(Length::Fill).into());
    }
    Stack::with_children(layers).into()
}

fn tile_style(p: &Palette, fill: Color) -> container::Style {
    container::Style { background: Some(Background::Color(fill)), border: Border { radius: TILE_R.into(), ..Border::default() }, text_color: Some(p.on_accent), ..container::Style::default() }
}

/// The Home tile: `mark` (the owl) on the accent while Home is open, else on the chat colour.
pub fn home<'a, M: Clone + 'a>(mark: impl Into<Element<'a, M>>, selected: bool, on: M) -> Element<'a, M> {
    button(container(mark).center(RAIL_ITEM).style(move |t| tile_style(Palette::of(t), if selected { Palette::of(t).accent } else { Palette::of(t).chat })))
        .padding(0)
        .style(|_, _| button::Style::default())
        .on_press(on)
        .into()
}

/// A face on the rail (an unread conversation's avatar), pressable, centred in the 48 px tile.
pub fn face<'a, M: Clone + 'a>(face: impl Into<Element<'a, M>>, on: M) -> Element<'a, M> {
    button(container(face).center(RAIL_ITEM)).padding(0).style(|_, _| button::Style::default()).on_press(on).into()
}

/// "+N" more unread conversations: a round tile, the accent while hovered.
pub fn more<'a, M: Clone + 'a>(label: String, on: M) -> Element<'a, M> {
    button(container(iced::widget::text(label).size(FS_UI).font(fonts::BOLD)).center(RAIL_ITEM))
        .padding(0)
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hovered { p.accent } else { p.chat })),
                text_color: if hovered { p.on_accent } else { p.text_strong },
                border: border::rounded(RAIL_ITEM / 2.0),
                ..button::Style::default()
            }
        })
        .on_press(on)
        .into()
}

/// Add a Server: an accent "+" on the chat colour, the accent fill while hovered.
pub fn add<'a, M: Clone + 'a>(icons: &Icons, on: M) -> Element<'a, M> {
    button(container(icons.themed(Icon::Plus, ICON_LG, |p| p.accent_text)).center(RAIL_ITEM))
        .padding(0)
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style { background: Some(Background::Color(if hovered { p.accent } else { p.chat })), border: border::rounded(TILE_R), ..button::Style::default() }
        })
        .on_press(on)
        .into()
}

/// Update available: the download glyph in the success colour on its tint, round so it reads as an action rather
/// than a server, the success fill while hovered.
pub fn update<'a, M: Clone + 'a>(icons: &Icons, on: M) -> Element<'a, M> {
    button(container(icons.themed(Icon::Download, ICON_LG, |p| p.success)).center(RAIL_ITEM))
        .padding(0)
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            let fill = if hovered { p.success } else { p.success.scale_alpha(0.18) };
            button::Style { background: Some(Background::Color(fill)), border: border::rounded(RAIL_ITEM / 2.0), ..button::Style::default() }
        })
        .on_press(on)
        .into()
}

/// The 32 by 2 line between the conversations and the servers.
pub fn divider<'a, M: 'a>() -> Element<'a, M> {
    let line = container(Space::new()).width(32).height(2).style(|t: &Theme| container::Style {
        background: Some(Background::Color(Palette::of(t).chat)),
        border: border::rounded(1),
        ..container::Style::default()
    });
    container(line).padding(Padding { bottom: RAIL_SLOT - RAIL_ITEM, ..Padding::ZERO }).into()
}

/// A server's tile: its initials on its hue (semibold 15 px), or its picture over them; `drop_here` rings it in the
/// accent while another server is dragged over it.
pub fn server_face<'a, M: 'a>(seed: &'a str, name: &'a str, picture: Option<&image::Handle>, drop_here: bool) -> Element<'a, M> {
    let face = ServerAvatar::new(seed, name).size(RAIL_ITEM, TILE_R, 15.0).initials(fonts::SEMIBOLD, true).picture(picture).over_initials();
    if drop_here { face.outline(2.0, |p| p.accent) } else { face }.into()
}
