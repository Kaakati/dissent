//! Pieces the people views share: a person's avatar from the image cache, the short tag and the presence line.

use std::path::Path;

use dissent_core::{Presence, RootId};
use dissent_ui_model::people;

use crate::ui::{Avatar, AvatarSize, ImageCache, ImageKind};

/// The person's picture, when it is cached.
pub fn picture<'a>(images: &'a ImageCache, path: Option<&str>) -> Option<&'a iced::widget::image::Handle> {
    images.get(ImageKind::Avatar, Path::new(path?))
}

pub fn avatar<'a>(images: &'a ImageCache, seed: &'a str, name: &'a str, path: Option<&str>, size: AvatarSize, presence: Option<Presence>) -> Avatar<'a> {
    Avatar::new(seed, name).picture(picture(images, path)).decoration(images.decoration_of(seed, size)).size(size).presence(presence)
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

/// The default banner behind a profile: a 135° gradient on the hue of the person's id (`bannerBackground` in
/// `profile/banner.ts`, without an own banner or theme).
pub fn banner_background(seed: &str) -> iced::Background {
    use crate::ui::atoms::avatar::hue_of;
    use crate::ui::palette::oklch;
    let hue = hue_of(seed) as f32;
    let gradient = iced::gradient::Linear::new(iced::Radians(135f32.to_radians())).add_stop(0.0, oklch(0.45, 0.11, hue)).add_stop(1.0, oklch(0.32, 0.08, hue));
    iced::Background::Gradient(iced::Gradient::Linear(gradient))
}
