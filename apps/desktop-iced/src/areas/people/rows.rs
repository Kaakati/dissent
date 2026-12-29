//! Pieces the people views share: a person's avatar from the image cache, the short tag, the presence line, and an
//! icon button with a tooltip.

use std::path::Path;

use dissent_core::{Presence, RootId};
use dissent_ui_model::people;
use iced::widget::{button, container, text};
use iced::{Element, Length};

use crate::ui::popover::{tip, TipPosition};
use crate::ui::{style, tokens, Avatar, AvatarSize, Icon, ImageCache, ImageKind, Kit};

/// The person's picture, when it is cached.
pub fn picture<'a>(images: &'a ImageCache, path: Option<&str>) -> Option<&'a iced::widget::image::Handle> {
    images.get(ImageKind::Avatar, Path::new(path?))
}

pub fn avatar<'a>(images: &'a ImageCache, seed: &'a str, name: &'a str, path: Option<&str>, size: AvatarSize, presence: Option<Presence>) -> Avatar<'a> {
    Avatar::new(seed, name).picture(picture(images, path)).size(size).presence(presence)
}

/// The short form of a person's address, as tags show it ("dsu1abcd…wxyz12"), or the id's first 8 characters.
pub fn short_tag(root_id: &str) -> String {
    match root_id.parse::<RootId>() {
        Ok(r) => people::short_address(&r.address()),
        Err(_) => root_id.chars().take(8).collect(),
    }
}

pub fn presence_of(p: Presence) -> people::Presence {
    match p {
        Presence::Online => people::Presence::Online,
        Presence::Idle => people::Presence::Idle,
        Presence::Dnd => people::Presence::Dnd,
        Presence::Offline => people::Presence::Offline,
    }
}

pub fn presence_label(p: Presence) -> &'static str {
    presence_of(p).label()
}

/// A square icon button with a tooltip naming it.
pub fn icon_button<'a, M: Clone + 'a>(kit: &'a Kit, icon: Icon, label: &'a str, msg: Option<M>) -> Element<'a, M> {
    let b = button(container(kit.icons.themed(icon, tokens::ICON_SM, |p| p.muted)).center(Length::Fixed(tokens::HIT)))
        .padding(0)
        .width(tokens::HIT)
        .height(tokens::HIT)
        .style(style::button::icon)
        .on_press_maybe(msg);
    tip(b, label, TipPosition::Top)
}

/// A title and a line for an empty list.
pub fn empty<'a, M: 'a>(title: &'a str, line: &'a str) -> Element<'a, M> {
    container(
        iced::widget::column![
            text(title).size(tokens::FS_BODY).font(crate::ui::fonts::SEMIBOLD).style(style::text::strong),
            text(line).size(tokens::FS_SM).style(style::text::muted),
        ]
        .spacing(tokens::S1)
        .align_x(iced::Alignment::Center),
    )
    .padding(tokens::S8)
    .center_x(Length::Fill)
    .into()
}
