//! Drawing the dialogs. Pure functions of the state.

use dissent_core::InviteStatus;
use dissent_ui_model::disclaimer::{self, Block};
use dissent_ui_model::links::{address_parts, short_rest};
use iced::widget::{button, checkbox, column, container, image, rich_text, row, span, text};
use iced::{Alignment, Element, Length};

use super::{Dialog, Kind, Msg, Nav, State, DISCLAIMER, SUMMARY, ZOOMS};
use crate::ui::avatar::{Avatar, AvatarSize};
use crate::ui::{self, fonts, modal, style, tokens};

fn button_of<'a>(label: &'a str, msg: Option<Msg>, s: fn(&iced::Theme, button::Status) -> button::Style) -> Element<'a, Msg> {
    button(text(label).size(tokens::FS_UI).font(fonts::SEMIBOLD)).on_press_maybe(msg).padding([10.0, tokens::S5]).style(s).into()
}

fn cancel<'a>() -> Element<'a, Msg> {
    button_of("Cancel", Some(Msg::Close), style::button::secondary)
}

fn muted<'a>(t: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    text(t).size(tokens::FS_SM).style(style::text::muted).into()
}

fn danger<'a>(t: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    text(t).size(tokens::FS_SM).style(style::text::danger).into()
}

pub fn dialog<'a>(state: &'a State, d: &'a Dialog) -> Element<'a, Msg> {
    match &d.kind {
        Kind::External { href, claimed, hidden_ip, busy } => external(href, claimed.as_deref(), *hidden_ip, *busy),
        Kind::Invite { preview, busy, error, .. } => invite(preview.as_ref(), *busy, error.as_deref()),
        Kind::Contact { id, name, safety, is_contact, busy, error, .. } => contact(id, name.as_deref(), safety.as_deref(), *is_contact, *busy, error.as_deref()),
        Kind::Disclaimer { gate, checked, busy, error, .. } => notice(&state.updated_line, *gate, *checked, *busy, error.as_deref()),
        Kind::Lightbox { pictures, index, zoom } => lightbox(state, pictures, *index, *zoom),
        Kind::Error { title, text: body } => modal::dialog(title).push(text(body).size(tokens::FS_UI)).action(button_of("Close", Some(Msg::Close), style::button::primary)).into(),
        Kind::About { version } => modal::dialog("About Dissent")
            .push(text(format!("Version {version}")).size(tokens::FS_UI).style(style::text::strong))
            .push(muted("An open-source, decentralized place to talk. No servers, no accounts: your key is you."))
            .action(button_of("Disclaimer", Some(Msg::ShowDisclaimer), style::button::ghost))
            .action(button_of("Close", Some(Msg::Close), style::button::primary))
            .into(),
    }
}

fn external<'a>(href: &'a str, claimed: Option<&'a str>, hidden_ip: bool, busy: bool) -> Element<'a, Msg> {
    let title = if claimed.is_some() { "This link goes somewhere else" } else { "You’re about to open an external link" };
    let parts = address_parts(href);
    let host = parts.as_ref().map_or(href.to_string(), |p| p.host.clone());
    let mut d = modal::dialog(title);
    if let Some(claimed) = claimed {
        d = d.push(
            container(rich_text([
                span("This link says "),
                span(claimed.to_string()).font(fonts::BOLD),
                span(" but goes to "),
                span(host.clone()).font(fonts::BOLD),
                span(". Open it only if you trust where it goes."),
            ]).on_link_click(iced::never)
            .size(tokens::FS_SM))
            .padding([tokens::S2, tokens::S3])
            .style(style::container::card),
        );
    }
    let address: Element<'a, Msg> = match parts {
        Some(p) => rich_text([
            span(p.scheme),
            span(p.host).font(fonts::BOLD),
            span(short_rest(&p.rest)),
        ])
        .on_link_click(iced::never)
        .size(tokens::FS_UI)
        .into(),
        None => text(href).size(tokens::FS_UI).into(),
    };
    d = d.push(container(address).padding([tokens::S2, tokens::S3]).width(Length::Fill).style(style::container::card));
    if hidden_ip {
        d = d.push(muted("Opens in your browser, outside Dissent’s IP protection: the site sees your IP address unless your browser hides it."));
    }
    d.action(button_of("Copy link", Some(Msg::CopyLink), style::button::ghost))
        .action(cancel())
        .action(button_of("Open", (!busy).then_some(Msg::OpenExternal), if claimed.is_some() { style::button::danger } else { style::button::primary }))
        .into()
}

fn invite<'a>(preview: Option<&'a Result<std::sync::Arc<dissent_core::InvitePreviewView>, String>>, busy: bool, error: Option<&'a str>) -> Element<'a, Msg> {
    let d = modal::dialog("Join server");
    let p = match preview {
        None => return d.push(muted("Looking up the server…")).action(cancel()).into(),
        Some(Err(e)) => return d.push(danger(e.as_str())).action(cancel()).into(),
        Some(Ok(p)) => p,
    };
    let mut d = d
        .push(rich_text([span("A link to join "), span(p.name.clone()).font(fonts::BOLD), span(". Nothing happens until you press a button here.")]).on_link_click(iced::never).size(tokens::FS_SM))
        .push(
            container(
                column![
                    text(&p.name).size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong),
                    muted(format!("{} online · {} members", p.online_count, p.member_count)),
                    text(&p.description).size(tokens::FS_SM),
                ]
                .spacing(tokens::S1),
            )
            .padding(tokens::S4)
            .width(360)
            .style(style::container::card),
        );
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
    d = d.action(cancel());
    if p.already_member {
        d.action(button_of("Open server", Some(Msg::OpenServer), style::button::primary)).into()
    } else {
        d.action(button_of("Join server", (status.is_none() && !busy).then_some(Msg::Join), style::button::primary)).into()
    }
}

fn contact<'a>(id: &'a str, name: Option<&'a str>, safety: Option<&'a str>, is_contact: bool, busy: bool, error: Option<&'a str>) -> Element<'a, Msg> {
    let shown = name.unwrap_or("Unknown person");
    let mut d = modal::dialog("Add contact")
        .push(
            row![
                Avatar::new(id, shown).size(AvatarSize::Lg),
                column![
                    text(name.unwrap_or("Looking them up…")).size(tokens::FS_BODY).font(fonts::SEMIBOLD).style(style::text::strong),
                    muted(if is_contact { "Already a contact" } else { "Not a contact yet" }),
                ]
            ]
            .spacing(tokens::S3)
            .align_y(Alignment::Center),
        )
        .push(text("Safety number").size(tokens::FS_CAPTION).style(style::text::muted))
        .push(text(safety.unwrap_or("…")).size(tokens::FS_SM).font(iced::Font::MONOSPACE));
    if let Some(e) = error {
        d = d.push(danger(e));
    }
    d = d.action(cancel());
    if is_contact {
        d.action(button_of("Message", Some(Msg::MessageContact), style::button::primary)).into()
    } else {
        d.action(button_of("Send contact request", (!busy).then_some(Msg::SendRequest), style::button::primary)).into()
    }
}

fn notice<'a>(updated: &'a str, gate: bool, checked: bool, busy: bool, error: Option<&'a str>) -> Element<'a, Msg> {
    // Built once per draw from the shipped text; it is a few kilobytes.
    let mut full = column![].spacing(tokens::S2);
    for b in disclaimer::blocks(DISCLAIMER) {
        full = full.push(match b {
            Block::Heading(h) => Element::from(text(h).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong)),
            Block::Paragraph(p) => text(p).size(tokens::FS_SM).into(),
        });
    }
    let full = container(ui::scroll(full.padding([tokens::S3, tokens::S4])).height(260)).style(style::container::card);
    let mut d = modal::dialog(disclaimer::TITLE).description(updated).wide();
    if gate {
        d = d.push(text("Before you start, please read how Dissent works and what you agree to.").size(tokens::FS_BODY).style(style::text::strong));
        d = d.push(column(SUMMARY.map(|line| text(format!("•  {line}")).size(tokens::FS_UI).into())).spacing(tokens::S1));
    }
    d = d.push(full);
    if gate {
        d = d.push(
            checkbox(checked)
                .label("I have read and accept the Disclaimer and Limitation of Liability")
                .on_toggle(Msg::DisclaimerChecked)
                .text_size(tokens::FS_BODY)
                .style(style::checkbox::default),
        );
        if let Some(e) = error {
            d = d.push(danger(e));
        }
        d.action(button_of("Quit", Some(Msg::Quit), style::button::ghost))
            .action(button_of("Continue", (checked && !busy).then_some(Msg::AcceptDisclaimer), style::button::primary))
            .into()
    } else {
        d.action(button_of("Close", Some(Msg::Close), style::button::primary)).into()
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
    let ghost = |label: &'a str, msg: Option<Msg>| button_of(label, msg, style::button::ghost);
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
