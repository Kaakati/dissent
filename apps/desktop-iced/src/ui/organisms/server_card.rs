//! Organism: the server card (`server-card.tsx`, invite variant): a 64 px banner strip (the uploaded picture, a preset
//! gradient, or the server's hue), the 72 px rounded icon over its bottom edge, the name, the online and member counts
//! with their dots, the founding month, the boost, the description and the traits, then an optional footer (the
//! invite card's Join button). The deep-link dialog and the chat's invite card both draw it.

use dissent_core::InvitePreviewView;
use dissent_ui_model::server::{boost_label, BANNER_PRESETS};
use iced::widget::{column, container, image, row, stack, text, Space};
use iced::{Alignment, Background, ContentFit, Element, Length, Padding};
use std::path::Path;

use crate::ui::atoms::avatar::hue_of;
use crate::ui::atoms::{chip, dot, lh, ServerAvatar};
use crate::ui::icons::{Icon, Icons};
use crate::ui::images::{ImageCache, ImageKind};
use crate::ui::palette::{hex_color, hue_color};
use crate::ui::{fonts, style, tokens};

/// The invite variant's banner strip (`h-16`).
const BANNER_H: f32 = 64.0;
/// The card's widest (`max-w-[360px]`).
pub const CARD_MAX_W: f32 = 360.0;

/// The picture files a card shows, for the shell's image cache to load: the icon (an avatar-sized picture) and the
/// uploaded banner. An animated one shows its still frame, since the native app draws no GIF motion.
pub fn picture_paths(p: &InvitePreviewView) -> (Option<&str>, Option<&str>) {
    (p.icon_poster.as_deref().or(p.icon.as_deref()), p.banner_poster.as_deref().or(p.banner.as_deref()))
}

/// The card for `p`. `images` holds the decoded icon and banner once the shell loaded them (initials and the preset or
/// hue show until then); `footer` goes under the traits.
pub fn server_card<'a, M: 'a>(icons: &Icons, images: Option<&'a ImageCache>, p: &'a InvitePreviewView, footer: Option<Element<'a, M>>) -> Element<'a, M> {
    let (icon_path, banner_path) = picture_paths(p);
    let cached = |kind, path: Option<&str>| images.zip(path).and_then(|(c, path)| c.get(kind, Path::new(path)));
    let icon = cached(ImageKind::Avatar, icon_path);
    let banner_picture = cached(ImageKind::Picture, banner_path);

    let banner: Element<'a, M> = match banner_picture {
        Some(handle) => image(handle.clone()).width(Length::Fill).height(BANNER_H).content_fit(ContentFit::Cover).into(),
        None => {
            let fill = match p.banner_preset.and_then(|i| BANNER_PRESETS.get(i as usize)) {
                // A 135° gradient: from the top left to the bottom right.
                Some((_, a, b)) => Background::Gradient(iced::gradient::Linear::new(std::f32::consts::FRAC_PI_4 * 3.0).add_stop(0.0, hex_color(*a)).add_stop(1.0, hex_color(*b)).into()),
                None => Background::Color(hue_color(hue_of(&p.community))),
            };
            container(Space::new()).width(Length::Fill).height(BANNER_H).style(style::container::background(fill)).into()
        }
    };

    let count = |online: bool, label: String| {
        row![dot(8.0, if online { |p| p.success } else { |p| p.offline }), text(label).size(tokens::FS_SM).line_height(lh(18.0)).style(style::text::muted)]
            .spacing(6)
            .align_y(Alignment::Center)
    };
    let members = format!("{} {}", p.member_count, if p.member_count == 1 { "Member" } else { "Members" });
    let name = if p.name.is_empty() { "Server name" } else { p.name.as_str() };
    let mut info = column![
        text(name).size(tokens::FS_BODY).line_height(lh(22.0)).font(fonts::BOLD).style(style::text::strong),
        row![count(true, format!("{} Online", p.online_count)), count(false, members)].spacing(tokens::S3).wrap(),
    ]
    .spacing(tokens::S1);
    if let Some(est) = founded(p.created_ms) {
        info = info.push(text(est).size(tokens::FS_CAPTION).line_height(lh(16.0)).style(style::text::muted));
    }
    if p.boost_level > 0 {
        info = info.push(
            row![icons.themed(Icon::Radio, 12.0, |pal| pal.text), text(boost_label(p.boost_level, p.boost_hosts as usize)).size(tokens::FS_CAPTION).line_height(lh(16.0)).font(fonts::MEDIUM)]
                .spacing(tokens::S1)
                .align_y(Alignment::Center),
        );
    }
    if !p.description.is_empty() {
        info = info.push(container(text(&p.description).size(tokens::FS_SM).line_height(lh(18.0)).style(style::text::body)).padding(Padding { top: tokens::S1, ..Padding::ZERO }));
    }
    if !p.traits.is_empty() {
        let chips = p.traits.iter().map(|t| {
            let label = if t.emoji.is_empty() { t.label.clone() } else { format!("{}  {}", t.emoji, t.label) };
            chip(label)
        });
        info = info.push(container(row(chips).spacing(6).wrap()).padding(Padding { top: tokens::S1, ..Padding::ZERO }));
    }
    if let Some(f) = footer {
        info = info.push(container(f).padding(Padding { top: tokens::S2, ..Padding::ZERO }));
    }
    let body = container(info).padding(Padding { top: 48.0, right: tokens::S4, bottom: tokens::S4, left: tokens::S4 }).width(Length::Fill);

    // The icon: 72 px, 20 px corners, a 4 px ring in the card colour, centred 36 px over the banner's bottom edge.
    let ring = ServerAvatar::new(&p.community, &p.name).picture(icon).size(72.0, 20.0, 24.0).ring(4.0, |p| p.panel);
    let tile = container(ring).padding(Padding { top: 24.0, left: tokens::S3, ..Padding::ZERO });

    container(stack![column![banner, body], tile]).width(Length::Fill).max_width(CARD_MAX_W).clip(true).style(style::container::card_round).into()
}

/// "Est. Mar 2026", in local time, or `None` for an unknown date.
fn founded(created_ms: u64) -> Option<String> {
    if created_ms == 0 {
        return None;
    }
    let t = chrono::DateTime::from_timestamp_millis(i64::try_from(created_ms).ok()?)?;
    Some(format!("Est. {}", t.with_timezone(&chrono::Local).format("%b %Y")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_prefers_the_still_frames_and_knows_no_date_zero() {
        let mut p = InvitePreviewView {
            community: "c".into(),
            name: "n".into(),
            icon: None,
            icon_poster: None,
            banner: None,
            banner_poster: None,
            banner_preset: None,
            description: String::new(),
            traits: Vec::new(),
            member_count: 1,
            online_count: 0,
            created_ms: 0,
            invite: dissent_core::InviteStatus::Live,
            already_member: false,
            boost_level: 0,
            boost_hosts: 0,
        };
        assert_eq!(picture_paths(&p), (None, None));
        p.icon = Some("icon.gif".into());
        p.banner = Some("banner.png".into());
        assert_eq!(picture_paths(&p), (Some("icon.gif"), Some("banner.png")));
        p.icon_poster = Some("icon.png".into());
        assert_eq!(picture_paths(&p).0, Some("icon.png"));
        assert_eq!(founded(0), None);
        assert!(founded(1_767_225_600_000).is_some_and(|s| s.starts_with("Est. ")));
    }
}
