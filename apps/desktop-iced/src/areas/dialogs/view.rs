//! Drawing the dialogs. Pure functions of the state.

use dissent_core::InviteStatus;
use dissent_ui_model::disclaimer::{self, Block};
use dissent_ui_model::links::{address_parts, short_rest};
use iced::widget::{column, container, image, rich_text, row, span, text};
use iced::{Alignment, Element, Length, Padding};

use super::{Dialog, Kind, Msg, Nav, State, DISCLAIMER, SUMMARY, ZOOMS};
use crate::ui::atoms::button::button_with;
use crate::ui::atoms::{self, lh, Avatar, AvatarSize};
use crate::ui::icons::{Icon, Icons};
use crate::ui::atoms::{btn, btn_icon};
use crate::ui::molecules::{bullet_list_with, callout_with, read_only_box, Bullets, CalloutKind, ReadOnly};
use crate::ui::style::button::Button as B;
use crate::ui::{self, fonts, organisms, style, tokens};

/// `text-sm text-muted-foreground`.
fn muted<'a>(t: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    atoms::muted(t).line_height(lh(18.0)).into()
}

/// `text-sm text-danger`.
fn danger<'a>(t: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    atoms::muted(t).line_height(lh(18.0)).style(style::text::danger).into()
}

pub fn dialog<'a>(state: &'a State, d: &'a Dialog) -> Element<'a, Msg> {
    let icons = &state.icons;
    match &d.kind {
        Kind::External { href, claimed, hidden_ip, busy } => external(icons, href, claimed.as_deref(), *hidden_ip, *busy),
        Kind::Invite { preview, busy, error, .. } => invite(icons, preview.as_ref(), *busy, error.as_deref()),
        Kind::Contact { id, name, safety, is_contact, busy, error, .. } => contact(icons, id, name.as_deref(), safety.as_deref(), *is_contact, *busy, error.as_deref()),
        Kind::Disclaimer { gate, checked, busy, error, .. } => notice(&state.updated_line, *gate, *checked, *busy, error.as_deref()),
        Kind::Lightbox { pictures, index, zoom } => lightbox(state, pictures, *index, *zoom),
        Kind::Error { title, text: body } => organisms::dialog(title)
            .close(icons, Msg::Close)
            .push(text(body).size(tokens::FS_UI).line_height(lh(20.0)))
            .action(btn("Close", Some(Msg::Close), B::Primary))
            .into(),
        Kind::About { version } => organisms::dialog("About Dissent")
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
    let mut d = organisms::dialog(title).close(icons, Msg::Close).inline();
    if let Some(claimed) = claimed {
        // `rounded-md border border-danger-text bg-danger-tint px-s-3 py-s-2 text-sm text-text-strong`, with the icon.
        let warning = rich_text([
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
            .width(Length::Fill);
        d = d.push(callout_with(icons, CalloutKind::Danger, warning));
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
    d = d.push(read_only_box(address, ReadOnly::Value));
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
    let d = organisms::dialog("Join server").close(icons, Msg::Close);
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
        .push(ui::organisms::server_card(icons, None, p, None));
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

/// `deep-link-dialog.tsx ContactBody`.
fn contact<'a>(icons: &Icons, id: &'a str, name: Option<&'a str>, safety: Option<&'a str>, is_contact: bool, busy: bool, error: Option<&'a str>) -> Element<'a, Msg> {
    let shown = name.unwrap_or("Unknown person");
    let mut d = organisms::dialog("Add contact")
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
    let full = read_only_box(ui::atoms::scroll(full.padding(Padding { top: tokens::S3, right: tokens::S4, bottom: tokens::S1, left: tokens::S4 })).height(Length::Fill), ReadOnly::Pane).height(306);
    let mut d = organisms::dialog(disclaimer::TITLE).description(updated).width(680.0);
    if gate {
        d = d.push(text("Before you start, please read how Dissent works and what you agree to.").size(tokens::FS_BODY).line_height(lh(22.0)).style(style::text::strong));
        // `list-disc pl-s-5 gap-s-1 text-ui`: the marker hangs in the 20 px indent.
        d = d.push(
            bullet_list_with(
                SUMMARY.iter().map(|line| text(*line).size(tokens::FS_UI).line_height(lh(20.0)).style(style::text::body).into()).collect(),
                20.0,
                Bullets { color: |p| p.text, size: 5.0, inset: 6.0, gap: tokens::S1 },
            ),
        );
    }
    d = d.push(full);
    if gate {
        d = d.push(
            atoms::field_checkbox(checked)
                .label("I have read and accept the Disclaimer and Limitation of Liability")
                .on_toggle(Msg::DisclaimerChecked)
                .spacing(tokens::S3)
                .text_size(tokens::FS_BODY)
                .text_line_height(lh(22.0)),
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
        Some(handle) => ui::atoms::scroll(container(image(handle.clone()).width(Length::Fixed(720.0 * scale))).center_x(Length::Shrink)).direction(iced::widget::scrollable::Direction::Both {
            vertical: Default::default(),
            horizontal: Default::default(),
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        None => container(muted("Loading…")).center(Length::Fill).into(),
    };
    let ghost = |label: &'a str, msg: Option<Msg>| -> Element<'a, Msg> { button_with(text(label).size(tokens::FS_UI).font(fonts::SEMIBOLD), B::Ghost).on_press_maybe(msg).padding([10.0, tokens::S5]).into() };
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
