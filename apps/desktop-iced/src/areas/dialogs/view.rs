//! Drawing the dialogs. Pure functions of the state.

use dissent_core::InviteStatus;
use dissent_ui_model::disclaimer::{self, Block};
use dissent_ui_model::links::{address_parts, short_rest};
use iced::widget::text::LineHeight;
use iced::widget::{button, checkbox, column, container, image, rich_text, row, span, stack, text, Space};
use iced::{Alignment, Background, Border, Element, Length, Padding};

use super::{Dialog, Kind, Msg, Nav, State, DISCLAIMER, SUMMARY, ZOOMS};
use crate::ui::avatar::{hue_color, hue_of, initials, Avatar, AvatarSize};
use crate::ui::icons::{Icon, Icons};
use crate::ui::modal::{btn, btn_icon};
use crate::ui::style::button::Button as B;
use crate::ui::{self, fonts, modal, style, tokens, Palette};

fn lh(px: f32) -> LineHeight {
    LineHeight::Absolute(px.into())
}

/// `text-sm text-muted-foreground`.
fn muted<'a>(t: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    text(t).size(tokens::FS_SM).line_height(lh(18.0)).style(style::text::muted).into()
}

/// `text-sm text-danger`.
fn danger<'a>(t: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    text(t).size(tokens::FS_SM).line_height(lh(18.0)).style(style::text::danger).into()
}

pub fn dialog<'a>(state: &'a State, d: &'a Dialog) -> Element<'a, Msg> {
    let icons = &state.icons;
    match &d.kind {
        Kind::External { href, claimed, hidden_ip, busy } => external(icons, href, claimed.as_deref(), *hidden_ip, *busy),
        Kind::Invite { preview, busy, error, .. } => invite(icons, preview.as_ref(), *busy, error.as_deref()),
        Kind::Contact { id, name, safety, is_contact, busy, error, .. } => contact(icons, id, name.as_deref(), safety.as_deref(), *is_contact, *busy, error.as_deref()),
        Kind::Disclaimer { gate, checked, busy, error, .. } => notice(&state.updated_line, *gate, *checked, *busy, error.as_deref()),
        Kind::Lightbox { pictures, index, zoom } => lightbox(state, pictures, *index, *zoom),
        Kind::Error { title, text: body } => modal::dialog(title)
            .close(icons, Msg::Close)
            .push(text(body).size(tokens::FS_UI).line_height(lh(20.0)))
            .action(btn("Close", Some(Msg::Close), B::Primary))
            .into(),
        Kind::About { version } => modal::dialog("About Dissent")
            .close(icons, Msg::Close)
            .push(text(format!("Version {version}")).size(tokens::FS_UI).line_height(lh(20.0)).style(style::text::strong))
            .push(muted("An open-source, decentralized place to talk. No servers, no accounts: your key is you."))
            .action(btn("Disclaimer", Some(Msg::ShowDisclaimer), B::Ghost))
            .action(btn("Close", Some(Msg::Close), B::Primary))
            .into(),
    }
}

/// `external-link.tsx`: the optional mismatch warning, the address, the IP note, and a plain row of Copy link (left),
/// Cancel and Open.
fn external<'a>(icons: &Icons, href: &'a str, claimed: Option<&'a str>, hidden_ip: bool, busy: bool) -> Element<'a, Msg> {
    let title = if claimed.is_some() { "This link goes somewhere else" } else { "You’re about to open an external link" };
    let parts = address_parts(href);
    let host = parts.as_ref().map_or(href.to_string(), |p| p.host.clone());
    let mut d = modal::dialog(title).close(icons, Msg::Close).inline();
    if let Some(claimed) = claimed {
        // `rounded-md border border-danger-text bg-danger-tint px-s-3 py-s-2 text-sm text-text-strong`, with the icon.
        let warning = row![
            container(icons.themed(Icon::CircleAlert, 16.0, |p| p.danger_text)).padding(Padding { top: 1.0, ..Padding::ZERO }),
            rich_text([
                span("This link says "),
                span(claimed.to_string()).font(fonts::BOLD),
                span(" but goes to "),
                span(host.clone()).font(fonts::BOLD),
                span(". Open it only if you trust where it goes."),
            ])
            .on_link_click(iced::never)
            .size(tokens::FS_SM)
            .line_height(lh(18.0))
            .style(style::text::strong)
            .width(Length::Fill),
        ]
        .spacing(tokens::S2);
        d = d.push(container(warning).padding([tokens::S2, tokens::S3]).width(Length::Fill).style(|t: &iced::Theme| {
            let p = Palette::of(t);
            container::Style { background: Some(Background::Color(p.danger_tint)), border: Border { color: p.danger_text, width: 1.0, radius: tokens::R3.into() }, ..Default::default() }
        }));
    }
    // `rounded-md bg-panel px-s-3 py-s-2 font-mono text-sm text-muted-foreground`, the host strong.
    let address: Element<'a, Msg> = match parts {
        Some(p) => rich_text([
            span(p.scheme),
            span(p.host).font(iced::Font { weight: iced::font::Weight::Bold, ..fonts::MONO }),
            span(short_rest(&p.rest)),
        ])
        .on_link_click(iced::never)
        .font(fonts::MONO)
        .size(tokens::FS_SM)
        .line_height(lh(18.0))
        .style(style::text::muted)
        .into(),
        None => text(href).font(fonts::MONO).size(tokens::FS_SM).style(style::text::muted).into(),
    };
    d = d.push(container(address).padding([tokens::S2, tokens::S3]).width(Length::Fill).style(|t: &iced::Theme| {
        let p = Palette::of(t);
        container::Style { background: Some(Background::Color(p.panel)), border: Border { radius: tokens::R3.into(), ..Default::default() }, ..Default::default() }
    }));
    if hidden_ip {
        d = d.push(muted("Opens in your browser, outside Dissent’s IP protection: the site sees your IP address unless your browser hides it."));
    }
    d.lead(btn_icon(icons, Icon::Copy, "Copy link", Some(Msg::CopyLink), B::Ghost))
        .action(btn("Cancel", Some(Msg::Close), B::Ghost))
        .action(btn_icon(icons, Icon::ExternalLink, "Open", (!busy).then_some(Msg::OpenExternal), if claimed.is_some() { B::Danger } else { B::Primary }))
        .into()
}

/// `deep-link-dialog.tsx InviteBody`: the line, the server card (at most 360 px), the status, and a footer band.
fn invite<'a>(icons: &Icons, preview: Option<&'a Result<std::sync::Arc<dissent_core::InvitePreviewView>, String>>, busy: bool, error: Option<&'a str>) -> Element<'a, Msg> {
    let d = modal::dialog("Join server").close(icons, Msg::Close);
    let p = match preview {
        None => return d.push(muted("Looking up the server…")).into(),
        Some(Err(e)) => return d.push(danger(e.as_str())).action(btn("Cancel", Some(Msg::Close), B::Secondary)).into(),
        Some(Ok(p)) => p,
    };
    let mut d = d
        .push(
            rich_text([span("A link to join "), span(p.name.clone()).font(fonts::BOLD), span(". Nothing happens until you press a button here.")])
                .on_link_click(iced::never)
                .size(tokens::FS_SM)
                .line_height(lh(18.0))
                .style(style::text::muted),
        )
        .push(server_card(icons, p));
    let status = match p.invite {
        InviteStatus::Live => None,
        InviteStatus::Revoked => Some("revoked"),
        InviteStatus::Expired => Some("expired"),
        InviteStatus::Unknown => Some("unknown"),
    };
    if p.already_member {
        d = d.push(muted(format!("You're already a member of {}.", p.name)));
    } else if let Some(s) = status {
        d = d.push(danger(format!("This invite is {s}. Ask for a new one.")));
    }
    if let Some(e) = error {
        d = d.push(danger(e));
    }
    d = d.action(btn("Cancel", Some(Msg::Close), B::Secondary));
    if p.already_member {
        d.action(btn("Open server", Some(Msg::OpenServer), B::Primary)).into()
    } else {
        d.action(btn("Join server", (status.is_none() && !busy).then_some(Msg::Join), B::Primary)).into()
    }
}

/// `server-card.tsx` in its invite variant: a 64 px banner strip, the 72 px rounded icon over its edge, the name, the
/// counts, the founding month, the boost, the description and the traits.
fn server_card<'a>(icons: &Icons, p: &'a dissent_core::InvitePreviewView) -> Element<'a, Msg> {
    use dissent_ui_model::server::{boost_label, BANNER_PRESETS};
    let rgb = |c: u32| iced::Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8);
    let banner_fill: Background = match p.banner_preset.and_then(|i| BANNER_PRESETS.get(i as usize)) {
        // A 135° gradient: from the top left to the bottom right.
        Some((_, a, b)) => Background::Gradient(iced::gradient::Linear::new(std::f32::consts::FRAC_PI_4 * 3.0).add_stop(0.0, rgb(*a)).add_stop(1.0, rgb(*b)).into()),
        None => Background::Color(hue_color(hue_of(&p.community))),
    };
    let banner = container(Space::new()).width(Length::Fill).height(64).style(move |_| container::Style { background: Some(banner_fill), ..Default::default() });

    let dot = |online: bool| {
        container(Space::new()).width(8).height(8).style(move |t: &iced::Theme| {
            let pal = Palette::of(t);
            container::Style { background: Some(Background::Color(if online { pal.success } else { pal.offline })), border: Border { radius: 4.0.into(), ..Default::default() }, ..Default::default() }
        })
    };
    let count = |online: bool, label: String| row![dot(online), text(label).size(tokens::FS_SM).line_height(lh(18.0)).style(style::text::muted)].spacing(6).align_y(Alignment::Center);
    let members = format!("{} {}", p.member_count, if p.member_count == 1 { "Member" } else { "Members" });
    let mut info = column![
        text(&p.name).size(tokens::FS_BODY).line_height(lh(22.0)).font(fonts::BOLD).style(style::text::strong),
        row![count(true, format!("{} Online", p.online_count)), count(false, members)].spacing(tokens::S3),
    ]
    .spacing(tokens::S1);
    if p.created_ms > 0 {
        if let Some(t) = chrono::DateTime::from_timestamp_millis(p.created_ms as i64) {
            info = info.push(text(format!("Est. {}", t.with_timezone(&chrono::Local).format("%b %Y"))).size(tokens::FS_CAPTION).line_height(lh(16.0)).style(style::text::muted));
        }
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
            container(text(label).size(tokens::FS_CAPTION).line_height(lh(16.0)).font(fonts::MEDIUM).style(style::text::strong))
                .padding([tokens::S1, 10.0])
                .style(|t: &iced::Theme| container::Style { background: Some(Background::Color(Palette::of(t).elevated)), border: Border { radius: tokens::PILL.into(), ..Default::default() }, ..Default::default() })
                .into()
        });
        info = info.push(container(row(chips).spacing(6).wrap()).padding(Padding { top: tokens::S1, ..Padding::ZERO }));
    }
    let body = container(info).padding(Padding { top: 48.0, right: tokens::S4, bottom: tokens::S4, left: tokens::S4 }).width(Length::Fill);

    // The icon: 72 px, 20 px corners, a 4 px ring in the card colour, centred 36 px over the banner's bottom edge.
    let hue = hue_color(hue_of(&p.community));
    let tile = container(text(initials(&p.name)).size(24).font(fonts::BOLD).color(iced::Color::WHITE))
        .center(72)
        .style(move |_| container::Style { background: Some(Background::Color(hue)), border: Border { radius: 20.0.into(), ..Default::default() }, ..Default::default() });
    let ring = container(tile).padding(4).style(|t: &iced::Theme| container::Style {
        background: Some(Background::Color(Palette::of(t).panel)),
        border: Border { radius: 24.0.into(), ..Default::default() },
        ..Default::default()
    });
    let tile = container(ring).padding(Padding { top: 24.0, left: tokens::S3, ..Padding::ZERO });

    container(stack![column![banner, body], tile])
        .width(Length::Fill)
        .max_width(360)
        .clip(true)
        .style(|t: &iced::Theme| {
            let pal = Palette::of(t);
            container::Style { background: Some(Background::Color(pal.panel)), border: Border { color: pal.border, width: 1.0, radius: 12.0.into() }, ..Default::default() }
        })
        .into()
}

/// `deep-link-dialog.tsx ContactBody`.
fn contact<'a>(icons: &Icons, id: &'a str, name: Option<&'a str>, safety: Option<&'a str>, is_contact: bool, busy: bool, error: Option<&'a str>) -> Element<'a, Msg> {
    let shown = name.unwrap_or("Unknown person");
    let mut d = modal::dialog("Add contact")
        .close(icons, Msg::Close)
        .push(
            row![
                Avatar::new(id, shown).size(AvatarSize::Lg),
                column![
                    text(name.unwrap_or("Looking them up…")).size(tokens::FS_BODY).line_height(lh(22.0)).font(fonts::SEMIBOLD).style(style::text::strong),
                    muted(if is_contact { "Already a contact" } else { "Not a contact yet" }),
                ]
            ]
            .spacing(tokens::S3)
            .align_y(Alignment::Center),
        )
        .push(text("Safety number").size(tokens::FS_CAPTION).line_height(lh(16.0)).style(style::text::muted))
        .push(text(safety.unwrap_or("…")).size(tokens::FS_SM).line_height(lh(18.0)).font(fonts::MONO).style(style::text::body));
    if let Some(e) = error {
        d = d.push(danger(e));
    }
    d = d.action(btn("Cancel", Some(Msg::Close), B::Secondary));
    if is_contact {
        d.action(btn("Message", Some(Msg::MessageContact), B::Primary)).into()
    } else {
        d.action(btn("Send contact request", (!busy).then_some(Msg::SendRequest), B::Primary)).into()
    }
}

/// `disclaimer.tsx`: 680 px, no close button. The gate adds the lead line, the summary list, the acceptance box and
/// Quit / Continue; read only, it has the full text and Close.
fn notice<'a>(updated: &'a str, gate: bool, checked: bool, busy: bool, error: Option<&'a str>) -> Element<'a, Msg> {
    // `FullText`: `max-h-[34vh] rounded-md border bg-sidebar px-s-4 py-s-3 text-sm leading-[19px]`; headings are
    // `mt-s-4 mb-s-1 text-ui font-semibold`, paragraphs `mb-s-2` (the margins collapse, so 16 px above a heading). Built once per draw from the shipped text.
    let mut full = column![];
    for (i, b) in disclaimer::blocks(DISCLAIMER).into_iter().enumerate() {
        full = full.push(match b {
            Block::Heading(h) => Element::from(
                container(text(h).size(tokens::FS_UI).line_height(lh(20.0)).font(fonts::SEMIBOLD).style(style::text::strong))
                    .padding(Padding { top: if i == 0 { 0.0 } else { tokens::S2 }, bottom: tokens::S1, ..Padding::ZERO }),
            ),
            Block::Paragraph(p) => container(text(p).size(tokens::FS_SM).line_height(lh(19.0)).style(style::text::body)).padding(Padding { bottom: tokens::S2, ..Padding::ZERO }).into(),
        });
    }
    let full = container(ui::scroll(full.padding(Padding { top: tokens::S3, right: tokens::S4, bottom: tokens::S1, left: tokens::S4 })).height(Length::Fill))
        .height(306)
        .width(Length::Fill)
        .style(|t: &iced::Theme| {
            let p = Palette::of(t);
            container::Style { background: Some(Background::Color(p.sidebar)), text_color: Some(p.text), border: Border { color: p.border, width: 1.0, radius: tokens::R3.into() }, ..Default::default() }
        });
    let mut d = modal::dialog(disclaimer::TITLE).description(updated).width(680.0);
    if gate {
        d = d.push(text("Before you start, please read how Dissent works and what you agree to.").size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::strong));
        // `list-disc pl-s-5 gap-s-1 text-ui`: the marker hangs in the 20 px indent.
        d = d.push(
            column(SUMMARY.map(|line| {
                row![
                    container(container(Space::new()).width(5).height(5).style(|t: &iced::Theme| container::Style {
                        background: Some(Background::Color(Palette::of(t).text)),
                        border: Border { radius: 3.0.into(), ..Default::default() },
                        ..Default::default()
                    }))
                    .width(tokens::S5)
                    .height(20)
                    .padding(Padding { left: 6.0, ..Padding::ZERO })
                    .center_y(20),
                    text(line).size(tokens::FS_UI).line_height(lh(20.0)).style(style::text::body).width(Length::Fill),
                ]
                .into()
            }))
            .spacing(tokens::S1),
        );
    }
    d = d.push(full);
    if gate {
        d = d.push(
            checkbox(checked)
                .label("I have read and accept the Disclaimer and Limitation of Liability")
                .on_toggle(Msg::DisclaimerChecked)
                .size(20)
                .spacing(tokens::S3)
                .text_size(tokens::FS_BODY)
                .text_line_height(lh(22.0))
                .style(style::checkbox::field),
        );
        if let Some(e) = error {
            d = d.push(danger(e));
        }
        d.action(btn("Quit", Some(Msg::Quit), B::Ghost)).action(btn("Continue", (checked && !busy).then_some(Msg::AcceptDisclaimer), B::Primary)).into()
    } else {
        d.action(btn("Close", Some(Msg::Close), B::Primary)).into()
    }
}

fn lightbox<'a>(state: &'a State, pictures: &'a [super::Picture], index: usize, zoom: usize) -> Element<'a, Msg> {
    let p = &pictures[index];
    let scale = ZOOMS[zoom];
    let picture: Element<'a, Msg> = match state.picture(&p.path) {
        Some(handle) => ui::scroll(container(image(handle.clone()).width(Length::Fixed(720.0 * scale))).center_x(Length::Shrink)).direction(iced::widget::scrollable::Direction::Both {
            vertical: Default::default(),
            horizontal: Default::default(),
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        None => container(muted("Loading…")).center(Length::Fill).into(),
    };
    let ghost = |label: &'a str, msg: Option<Msg>| -> Element<'a, Msg> { button(text(label).size(tokens::FS_UI).font(fonts::SEMIBOLD)).on_press_maybe(msg).padding([10.0, tokens::S5]).style(style::button::ghost).into() };
    let many = pictures.len() > 1;
    let bar = row![
        text(&p.name).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong).width(Length::Fill),
        text(if many { format!("{} of {}", index + 1, pictures.len()) } else { String::new() }).size(tokens::FS_SM).style(style::text::muted),
        ghost("Previous", many.then_some(Msg::Nav(Nav::Prev))),
        ghost("Next", many.then_some(Msg::Nav(Nav::Next))),
        ghost("−", (zoom > 0).then_some(Msg::Nav(Nav::ZoomOut))),
        text(format!("{}%", (scale * 100.0) as u32)).size(tokens::FS_SM),
        ghost("+", (zoom + 1 < ZOOMS.len()).then_some(Msg::Nav(Nav::ZoomIn))),
        ghost("Save", Some(Msg::SavePicture)),
        ghost("Close", Some(Msg::Close)),
    ]
    .spacing(tokens::S2)
    .align_y(Alignment::Center);
    container(column![bar, picture].spacing(tokens::S3))
        .padding(tokens::S4)
        .width(Length::Fixed(960.0))
        .height(Length::Fixed(720.0))
        .style(style::container::dialog)
        .into()
}
