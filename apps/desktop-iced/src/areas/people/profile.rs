//! A person's profile in a dialog (`components/profile/full-profile.tsx`, `profile-card.tsx`): the banner in their
//! colours, the avatar, the name and tag, the role in the open server, Member Since, mutual servers and friends, the
//! private note, the safety line and the actions (Message, Verify safety number, moderation). And the safety number
//! dialog (`components/dialogs/safety-dialog.tsx`).

use dissent_ui_model::moderation;
use dissent_ui_model::people::{self, Role};
use iced::widget::{button, column, container, row, text, text_input, Column, Row};
use iced::{border, Alignment, Background, Color, Element, Length};

use super::rows::{avatar, short_tag};
use super::{Act, Look, Msg, State};
use crate::ui::avatar::{hue_color, hue_of};
use crate::ui::{fonts, modal, pill, style, tokens, AvatarSize, Icon, Kit, Palette, Pill};

fn heading<'a>(label: &'a str) -> Element<'a, Msg> {
    container(text(label.to_uppercase()).size(tokens::FS_CAPTION).font(fonts::SEMIBOLD).style(style::text::muted)).padding([tokens::S3, 0.0]).into()
}

fn action<'a>(kit: &'a Kit, icon: Icon, label: &'a str, msg: Msg, primary: bool, danger: bool) -> Element<'a, Msg> {
    let style = if danger {
        style::button::danger
    } else if primary {
        style::button::primary
    } else {
        style::button::secondary
    };
    button(row![kit.icons.view(icon, tokens::ICON_SM, Color::WHITE), text(label).size(tokens::FS_UI).font(fonts::SEMIBOLD)].spacing(tokens::S2).align_y(Alignment::Center))
        .padding([8.0, 14.0])
        .on_press(msg)
        .style(style)
        .into()
}

pub fn profile_dialog<'a>(state: &'a State, look: Look<'a>, user: &'a str, community: Option<&'a str>, note: &'a str, editing: bool) -> Element<'a, Msg> {
    let kit = look.kit;
    let Some(view) = state.profile(user) else {
        return modal::dialog("Profile").close(&kit.icons, Msg::CloseDialog).push(text("Loading…").style(style::text::muted)).into();
    };
    let member = look.community.filter(|c| Some(c.id.as_str()) == community).and_then(|c| c.members.iter().find(|m| m.root_id == user));
    let me = look.me.unwrap_or("");
    let is_me = me == user;

    let hue = hue_of(user);
    let banner = container(text("")).width(Length::Fill).height(96).style(move |_| container::Style {
        background: Some(Background::Color(Color { a: 0.85, ..hue_color(hue) })),
        border: border::rounded(border::top(tokens::R2)),
        ..Default::default()
    });
    let pic = avatar(look.images, &view.root_id, &view.display_name, view.avatar.as_deref(), AvatarSize::Xl, Some(view.status)).ring(kit.palette().chat);

    let mut tags = Row::new().spacing(tokens::S1);
    if let Some(m) = member {
        if let Some(label) = Role::parse(&m.role).pill() {
            tags = tags.push(pill(label, Pill::AccentTint));
        }
        if m.relay_host {
            tags = tags.push(pill("Relay host", Pill::Neutral));
        }
    }
    if view.is_contact {
        tags = tags.push(pill("Contact", Pill::Neutral));
    }
    if view.verified_ms.is_some() && view.key_changed_ms.is_none() {
        tags = tags.push(pill("Verified", Pill::Success));
    }

    let mut body = Column::new().spacing(2).padding([0.0, tokens::S5]);
    body = body.push(text(view.display_name.as_str()).size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong));
    body = body.push(text(format!("{}·{}", view.display_name, short_tag(user))).size(tokens::FS_SM).font(fonts::MONO).style(style::text::muted));
    if let Some(h) = member.and_then(|m| m.handle.as_deref()) {
        body = body.push(text(format!("@{h}")).size(tokens::FS_SM).style(style::text::muted));
    }
    body = body.push(container(tags).padding([tokens::S2, 0.0]));
    if let Some(since) = view.contact_since_ms.or(view.first_seen_ms) {
        body = body.push(heading("Member Since")).push(text(people::long_date(since, &chrono::Local)).size(tokens::FS_UI).style(style::text::body));
    }
    body = body.push(heading("Mutual servers"));
    if view.mutual_communities.is_empty() {
        body = body.push(text("No mutual servers.").size(tokens::FS_SM).style(style::text::muted));
    } else {
        for c in &view.mutual_communities {
            body = body.push(
                button(text(c.name.as_str()).size(tokens::FS_UI).style(style::text::body))
                    .padding([4.0, 0.0])
                    .on_press(Msg::Out(super::Out::Open(crate::store::Route::Server { community: c.id.clone(), channel: None })))
                    .style(style::button::link),
            );
        }
    }
    body = body.push(heading("Mutual friends")).push(
        text(if view.mutual_friends.is_empty() { "No mutual friends.".to_string() } else { people::mutual_friends(view.mutual_friends.len()) })
            .size(tokens::FS_SM)
            .style(style::text::muted),
    );
    // The address, with its QR code to scan and verify (`<AddressCard kind="user" label="Address" qr />`).
    if !state.profile_qr.text().is_empty() {
        let short = people::short_address(state.profile_qr.text());
        body = body.push(heading("Address")).push(
            row![
                text(short).size(tokens::FS_SM).font(fonts::MONO).style(style::text::strong),
                button(kit.icons.themed(Icon::Copy, tokens::ICON_SM, |p: &Palette| p.muted))
                    .padding(4)
                    .on_press(Msg::Act(Act::CopyAddress(user.to_string())))
                    .style(style::button::icon),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center),
        );
        if let Some(qr) = state.profile_qr.view() {
            body = body
                .push(container(qr).padding([tokens::S2, 0.0]))
                .push(text("Scan to verify this address").size(tokens::FS_SM).style(style::text::muted));
        }
    }
    if !is_me {
        body = body.push(heading("Note"));
        if editing {
            body = body.push(
                row![
                    text_input("Only visible to you", note).on_input(Msg::NoteText).on_submit(Msg::SaveNote).padding([8.0, 10.0]).size(tokens::FS_UI).style(style::input::default),
                    button(text("Save").size(tokens::FS_UI).font(fonts::SEMIBOLD)).padding([8.0, 12.0]).on_press(Msg::SaveNote).style(style::button::primary),
                    button(text("Cancel").size(tokens::FS_UI)).padding([8.0, 12.0]).on_press(Msg::EditNote(false)).style(style::button::ghost),
                ]
                .spacing(tokens::S2)
                .align_y(Alignment::Center),
            );
        } else {
            let shown = view.note.as_deref().filter(|n| !n.is_empty()).unwrap_or("Add a note (only visible to you)");
            body = body.push(button(text(shown).size(tokens::FS_SM).style(style::text::body)).padding([4.0, 0.0]).on_press(Msg::EditNote(true)).style(style::button::link));
        }
        body = body.push(heading("Safety number")).push(
            text(people::safety_line(&view.display_name, view.verified_ms, view.key_changed_ms, |ms| people::short_date(ms, &chrono::Local)))
                .size(tokens::FS_SM)
                .style(style::text::muted),
        );
    }

    let mut actions = Row::new().spacing(tokens::S2);
    if !is_me {
        actions = actions.push(action(kit, Icon::MessageSquare, "Message", Msg::Act(Act::Message(user.to_string())), false, false));
        actions = actions.push(action(kit, Icon::ShieldCheck, "Verify safety number", Msg::Act(Act::Verify(user.to_string())), true, false));
        if let (Some(c), Some(m)) = (look.community, member) {
            for a in moderation::actions(&c.my_role, &m.role, m.banned, is_me) {
                actions = actions.push(action(
                    kit,
                    if a.danger() { Icon::Ban } else { Icon::Shield },
                    a.label(),
                    Msg::Act(Act::Moderate { community: c.id.clone(), user: user.to_string(), action: a }),
                    false,
                    a.danger(),
                ));
            }
        }
    }
    let close = button(kit.icons.themed(Icon::X, tokens::ICON, |p: &Palette| p.muted)).padding(6).on_press(Msg::CloseDialog).style(style::button::icon);
    let card = column![
        iced::widget::stack![banner, container(close).align_right(Length::Fill).padding(tokens::S2)],
        container(pic).padding([tokens::S3, tokens::S5]),
        crate::ui::scroll(body).height(Length::Shrink),
        container(actions).padding(tokens::S5),
    ]
    .width(tokens::DIALOG_W);
    container(card).style(style::container::dialog).into()
}

pub fn safety_dialog<'a>(kit: &'a Kit, name: &'a str, key_changed: bool, number: Option<&'a Result<String, String>>) -> Element<'a, Msg> {
    let (title, line) = people::safety_copy(name, key_changed);
    let mut col = Column::new().spacing(tokens::S3);
    col = col.push(text(line).size(tokens::FS_SM).style(style::text::muted));
    match number {
        None => col = col.push(text("Working it out…").style(style::text::muted)),
        Some(Err(e)) => col = col.push(text(e.as_str()).style(style::text::danger)),
        Some(Ok(n)) => {
            let groups: Vec<&str> = n.split(' ').collect();
            for chunk in groups.chunks(4) {
                col = col.push(
                    Row::with_children(chunk.iter().map(|g| {
                        container(text(g.to_string()).font(fonts::MONO).size(tokens::FS_BODY).style(style::text::strong))
                            .center_x(Length::Fill)
                            .padding([10.0, 0.0])
                            .style(|t| style::container::surface(Palette::of(t), Palette::of(t).rail))
                            .into()
                    }))
                    .spacing(tokens::S2),
                );
            }
        }
    }
    let header = text(title).size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong);
    let buttons = row![
        button(text("Not now").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([10.0, 20.0]).on_press(Msg::CloseDialog).style(style::button::outline),
        button(text("They match").size(tokens::FS_UI).font(fonts::SEMIBOLD))
            .padding([10.0, 20.0])
            .on_press_maybe(number.is_some_and(|n| n.is_ok()).then_some(Msg::SafetyMatch))
            .style(style::button::primary),
    ]
    .spacing(tokens::S2);
    let _ = kit;
    container(column![header, col, container(buttons).align_right(Length::Fill)].spacing(tokens::S4).padding(tokens::S5).width(tokens::DIALOG_W))
        .style(style::container::dialog)
        .into()
}

/// "Nickname for {name}" (`openNoteDialog(.., 'nickname')`): a name shown in place of theirs, only on this device. Empty
/// removes it.
pub fn nickname_dialog<'a>(kit: &'a Kit, title: &'a str, value: &'a str) -> Element<'a, Msg> {
    modal::dialog(title)
        .description("Shown in place of the name, only on this device.")
        .close(&kit.icons, Msg::CloseDialog)
        .push(
            text_input("Nickname", value)
                .on_input(Msg::NicknameText)
                .on_submit(Msg::SaveNickname)
                .padding([10.0, 12.0])
                .size(tokens::FS_UI)
                .style(style::input::default),
        )
        .action(button(text("Cancel").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([10.0, 20.0]).on_press(Msg::CloseDialog).style(style::button::ghost))
        .action(button(text("Save").size(tokens::FS_UI).font(fonts::SEMIBOLD)).padding([10.0, 20.0]).on_press(Msg::SaveNickname).style(style::button::primary))
        .into()
}

/// A small button of the profile card (`Button size="sm" className="flex-1"`): 32 px, 13 px text, sharing the row.
fn card_action<'a>(kit: &'a Kit, icon: Icon, label: &'a str, msg: Msg, primary: bool, danger: bool) -> Element<'a, Msg> {
    let style = if danger {
        style::button::danger
    } else if primary {
        style::button::primary
    } else {
        style::button::secondary
    };
    let fg = if primary || danger { Color::WHITE } else { kit.palette().text };
    button(
        container(row![kit.icons.view(icon, tokens::ICON_SM, fg), text(label).size(tokens::FS_SM).font(fonts::MEDIUM).wrapping(text::Wrapping::None)].spacing(6).align_y(Alignment::Center))
            .center_x(Length::Fill)
            .center_y(32),
    )
    .padding([0.0, tokens::S3])
    .height(32)
    .width(Length::Fill)
    .on_press(msg)
    .style(style)
    .into()
}

/// The compact profile card beside a clicked member (`ProfileCardBody` in `profile/profile-card.tsx`): the banner,
/// the 88 px avatar over its edge, the name and tag, the handle in this server, the role, relay hosting, mutual
/// friends and servers, then Message, Verify safety number and the moderation the viewer may use.
pub fn profile_card<'a>(state: &'a State, look: Look<'a>, user: &'a str, community: Option<&'a str>) -> Element<'a, Msg> {
    let kit = look.kit;
    let frame = |content: Element<'a, Msg>| -> Element<'a, Msg> {
        container(content)
            .width(300)
            .clip(true)
            .style(|t: &iced::Theme| {
                let p = Palette::of(t);
                container::Style { background: Some(Background::Color(p.ink)), border: border::rounded(tokens::R2), shadow: p.shadow[1], ..container::Style::default() }
            })
            .into()
    };
    let Some(view) = state.profile(user) else {
        return frame(container(text("Loading…").size(tokens::FS_SM).style(style::text::muted)).padding(tokens::S4).into());
    };
    let open = look.community.filter(|c| Some(c.id.as_str()) == community);
    let member = open.and_then(|c| c.members.iter().find(|m| m.root_id == user));
    let is_me = look.me == Some(user);

    let banner = container(iced::widget::Space::new()).width(Length::Fill).height(105).style(move |_| container::Style {
        background: Some(super::rows::banner_background(user)),
        border: border::rounded(border::top(tokens::R2)),
        ..Default::default()
    });
    let pic = avatar(look.images, &view.root_id, &view.display_name, view.avatar.as_deref(), AvatarSize::Xl, Some(view.status));
    let ringed = container(pic).padding(6).style(|t: &iced::Theme| container::Style { background: Some(Background::Color(Palette::of(t).ink)), border: border::rounded(50), ..container::Style::default() });

    let mut body = Column::new().padding(iced::Padding { top: 0.0, left: tokens::S4, right: tokens::S4, bottom: tokens::S4 });
    body = body.push(text(view.display_name.as_str()).size(tokens::FS_HEAD).font(fonts::BOLD).line_height(text::LineHeight::Absolute(24.into())).style(style::text::strong));
    body = body.push(
        container(text(format!("{}·{}", view.display_name, short_tag(user))).size(tokens::FS_SM).font(fonts::MONO).line_height(text::LineHeight::Absolute(20.into())).style(style::text::muted))
            .padding(iced::Padding { top: 2.0, ..iced::Padding::ZERO }),
    );
    let gap = |e: Element<'a, Msg>| -> Element<'a, Msg> { container(e).padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }).into() };
    if let (Some(h), Some(c)) = (member.and_then(|m| m.handle.as_deref()), open) {
        body = body.push(gap(text(format!("@{h} in {}", c.name)).size(tokens::FS_SM).font(fonts::MEDIUM).style(style::text::body).into()));
    }
    let chip = |content: Element<'a, Msg>| -> Element<'a, Msg> {
        container(content)
            .height(20)
            .align_y(Alignment::Center)
            .padding([0.0, tokens::S2])
            .style(|t: &iced::Theme| container::Style { background: Some(Background::Color(Palette::of(t).border_strong)), border: border::rounded(10), ..container::Style::default() })
            .into()
    };
    if let Some(m) = member {
        let role = Role::parse(&m.role);
        let color = move |t: &iced::Theme| {
            let p = Palette::of(t);
            text::Style {
                color: Some(match role {
                    Role::Owner => p.role_owner,
                    Role::Admin => p.role_admin,
                    _ => p.role_mod,
                }),
            }
        };
        let label = match role {
            Role::Owner => Some("Owner"),
            Role::Admin => Some("Admin"),
            Role::Moderator => Some("Moderator"),
            _ => None,
        };
        if let Some(label) = label {
            body = body.push(gap(row![chip(text(label).size(tokens::FS_META).font(fonts::SEMIBOLD).style(color).into())].into()));
        }
    }
    if !view.hosts_for.is_empty() {
        let names = view.hosts_for.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
        let badge = chip(
            row![kit.icons.themed(Icon::Radio, 12.0, |p: &Palette| p.link), text("Relay host").size(tokens::FS_META).font(fonts::SEMIBOLD).style(|t: &iced::Theme| text::Style { color: Some(Palette::of(t).link) })]
                .spacing(4)
                .align_y(Alignment::Center)
                .into(),
        );
        body = body.push(gap(
            row![badge, text(format!("for {names}")).size(tokens::FS_META).wrapping(text::Wrapping::None).style(style::text::muted)].spacing(6).align_y(Alignment::Center).into(),
        ));
    }
    let mut social = Row::new().spacing(tokens::S3).align_y(Alignment::Center);
    if !view.mutual_friends.is_empty() {
        let n = view.mutual_friends.len();
        social = social
            .push(
                row![
                    kit.icons.themed(Icon::Users, tokens::ICON_SM, |p: &Palette| p.link),
                    text(format!("{n} Mutual Friend{}", if n == 1 { "" } else { "s" })).size(tokens::FS_SM).font(fonts::MEDIUM).style(|t: &iced::Theme| text::Style { color: Some(Palette::of(t).link) }),
                ]
                .spacing(tokens::S2)
                .align_y(Alignment::Center),
            )
            .push(text("•").size(tokens::FS_META).style(style::text::muted));
    }
    social = social.push(text(people::mutual_servers(view.mutual_communities.len())).size(tokens::FS_META).style(style::text::muted));
    body = body.push(gap(social.into()));

    if !is_me {
        let mut actions = Row::new().spacing(tokens::S2);
        actions = actions.push(card_action(kit, Icon::MessageSquare, "Message", Msg::Act(Act::Message(user.to_string())), true, false));
        actions = actions.push(card_action(kit, Icon::ShieldCheck, "Verify safety number", Msg::Act(Act::Verify(user.to_string())), false, false));
        body = body.push(container(actions).padding(iced::Padding { top: tokens::S3, ..iced::Padding::ZERO }));
        if let (Some(c), Some(m)) = (open, member) {
            let mut more = Row::new().spacing(tokens::S2);
            let mut any = false;
            for a in moderation::actions(&c.my_role, &m.role, m.banned, is_me) {
                any = true;
                more = more.push(card_action(
                    kit,
                    if a.danger() { Icon::Ban } else { Icon::Shield },
                    a.label(),
                    Msg::Act(Act::Moderate { community: c.id.clone(), user: user.to_string(), action: a }),
                    false,
                    a.danger(),
                ));
            }
            if any {
                body = body.push(container(more).padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }));
            }
        }
    }
    // `-mt-10` on the 88 px picture and its 6 px ring: it overlaps the banner by 40 px, the name 8 px below it.
    let top = iced::widget::stack![
        column![banner, iced::widget::Space::new().height(88.0 + 6.0 - 40.0 + tokens::S2)],
        iced::widget::pin(ringed).x(tokens::S4 - 6.0).y(105.0 - 40.0 - 6.0),
    ];
    frame(column![top, body].into())
}
