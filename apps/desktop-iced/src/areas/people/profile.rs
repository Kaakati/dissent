//! A person's profile in a dialog (`components/profile/full-profile.tsx`, `profile-card.tsx`): the banner in their
//! colours, the avatar, the name and tag, the role in the open server, Member Since, mutual servers and friends, the
//! private note, the safety line and the actions (Message, Verify safety number, moderation). And the safety number
//! dialog (`components/dialogs/safety-dialog.tsx`).

use dissent_ui_model::moderation;
use dissent_ui_model::people::{self, Role};
use iced::widget::{button, column, container, row, text, text_input, Column, Row};
use iced::{border, Alignment, Background, Color, Element, Length};

use super::look::{banner, card_style, Ink, ProfileLook};
use super::rows::{avatar, short_tag};
use super::{Act, Look, Msg, State};
use crate::ui::{fonts, modal, pill, style, tokens, AvatarSize, Icon, Kit, Palette, Pill};

fn heading<'a>(ink: Ink, label: &'a str) -> Element<'a, Msg> {
    container(text(label.to_uppercase()).size(tokens::FS_CAPTION).font(fonts::SEMIBOLD).color(ink.muted)).padding([tokens::S3, 0.0]).into()
}

/// A dark translucent fill for the secondary and ghost buttons on a themed profile (`--elevated`, `--hover`).
fn themed_button(rest: f32, hover: f32) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, st| {
        let a = if matches!(st, button::Status::Hovered | button::Status::Pressed) { hover } else { rest };
        button::Style { background: (a > 0.0).then_some(Background::Color(Color { a, ..Color::BLACK })), text_color: Color::WHITE, border: border::rounded(tokens::R2), ..button::Style::default() }
    }
}

fn action<'a>(kit: &'a Kit, ink: Ink, icon: Icon, label: &'a str, msg: Msg, primary: bool, danger: bool) -> Element<'a, Msg> {
    let themed = ink.themed && !primary && !danger;
    let fill = themed_button(0.34, 0.48);
    let style = move |t: &iced::Theme, st| {
        if danger {
            style::button::danger(t, st)
        } else if primary {
            style::button::primary(t, st)
        } else if themed {
            fill(t, st)
        } else {
            style::button::secondary(t, st)
        }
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

    // Their banner and, with profile colours, the dialog drawn in them (`surface: themeProps(view.theme)`).
    let shown = ProfileLook::of_user(view);
    let colors = shown.colors();
    let ink = Ink::new(kit.palette(), colors);
    let banner = banner(look.images, &shown, 96.0);
    let pic = avatar(look.images, &view.root_id, &view.display_name, view.avatar.as_deref(), AvatarSize::Xl, Some(view.status)).ring(if ink.themed { ink.ring } else { kit.palette().chat });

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
    body = body.push(text(view.display_name.as_str()).size(tokens::FS_HEAD).font(fonts::BOLD).color(ink.strong));
    body = body.push(text(format!("{}·{}", view.display_name, short_tag(user))).size(tokens::FS_SM).font(fonts::MONO).color(ink.muted));
    if let Some(h) = member.and_then(|m| m.handle.as_deref()) {
        body = body.push(text(format!("@{h}")).size(tokens::FS_SM).color(ink.muted));
    }
    body = body.push(container(tags).padding([tokens::S2, 0.0]));
    if let Some(since) = view.contact_since_ms.or(view.first_seen_ms) {
        body = body.push(heading(ink, "Member Since")).push(text(people::long_date(since, &chrono::Local)).size(tokens::FS_UI).color(ink.text));
    }
    body = body.push(heading(ink, "Mutual servers"));
    if view.mutual_communities.is_empty() {
        body = body.push(text("No mutual servers.").size(tokens::FS_SM).color(ink.muted));
    } else {
        for c in &view.mutual_communities {
            body = body.push(
                button(text(c.name.as_str()).size(tokens::FS_UI).color(ink.text))
                    .padding([4.0, 0.0])
                    .on_press(Msg::Out(super::Out::Open(crate::store::Route::Server { community: c.id.clone(), channel: None })))
                    .style(style::button::link),
            );
        }
    }
    body = body.push(heading(ink, "Mutual friends")).push(
        text(if view.mutual_friends.is_empty() { "No mutual friends.".to_string() } else { people::mutual_friends(view.mutual_friends.len()) })
            .size(tokens::FS_SM)
            .color(ink.muted),
    );
    // The address, with its QR code to scan and verify (`<AddressCard kind="user" label="Address" qr />`).
    if !state.profile_qr.text().is_empty() {
        let short = people::short_address(state.profile_qr.text());
        body = body.push(heading(ink, "Address")).push(
            row![
                text(short).size(tokens::FS_SM).font(fonts::MONO).color(ink.strong),
                button(kit.icons.view(Icon::Copy, tokens::ICON_SM, ink.muted))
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
                .push(text("Scan to verify this address").size(tokens::FS_SM).color(ink.muted));
        }
    }
    if !is_me {
        body = body.push(heading(ink, "Note"));
        if editing {
            body = body.push(
                row![
                    text_input("Only visible to you", note).on_input(Msg::NoteText).on_submit(Msg::SaveNote).padding([8.0, 10.0]).size(tokens::FS_UI).style(move |t, st| {
                        let mut s = style::input::default(t, st);
                        if ink.themed {
                            // `--input` and `--input-border` on a themed profile.
                            s.background = Background::Color(Color { a: 0.34, ..Color::BLACK });
                            s.border.color = Color { a: 0.28, ..Color::WHITE };
                            s.value = Color::WHITE;
                            s.placeholder = ink.muted;
                        }
                        s
                    }),
                    button(text("Save").size(tokens::FS_UI).font(fonts::SEMIBOLD)).padding([8.0, 12.0]).on_press(Msg::SaveNote).style(style::button::primary),
                    button(text("Cancel").size(tokens::FS_UI).color(ink.text)).padding([8.0, 12.0]).on_press(Msg::EditNote(false)).style(move |t, st| if ink.themed { themed_button(0.0, 0.22)(t, st) } else { style::button::ghost(t, st) }),
                ]
                .spacing(tokens::S2)
                .align_y(Alignment::Center),
            );
        } else {
            let shown = view.note.as_deref().filter(|n| !n.is_empty()).unwrap_or("Add a note (only visible to you)");
            body = body.push(button(text(shown).size(tokens::FS_SM).color(ink.text)).padding([4.0, 0.0]).on_press(Msg::EditNote(true)).style(style::button::link));
        }
        body = body.push(heading(ink, "Safety number")).push(
            text(people::safety_line(&view.display_name, view.verified_ms, view.key_changed_ms, |ms| people::short_date(ms, &chrono::Local)))
                .size(tokens::FS_SM)
                .color(ink.muted),
        );
    }

    let mut actions = Row::new().spacing(tokens::S2);
    if !is_me {
        actions = actions.push(action(kit, ink, Icon::MessageSquare, "Message", Msg::Act(Act::Message(user.to_string())), false, false));
        actions = actions.push(action(kit, ink, Icon::ShieldCheck, "Verify safety number", Msg::Act(Act::Verify(user.to_string())), true, false));
        if let (Some(c), Some(m)) = (look.community, member) {
            for a in moderation::actions(&c.my_role, &m.role, m.banned, is_me) {
                actions = actions.push(action(
                    kit,
                    ink,
                    if a.danger() { Icon::Ban } else { Icon::Shield },
                    a.label(),
                    Msg::Act(Act::Moderate { community: c.id.clone(), user: user.to_string(), action: a }),
                    false,
                    a.danger(),
                ));
            }
        }
    }
    let close = button(kit.icons.view(Icon::X, tokens::ICON, ink.muted)).padding(6).on_press(Msg::CloseDialog).style(style::button::icon);
    let card = column![
        iced::widget::stack![banner, container(close).align_right(Length::Fill).padding(tokens::S2)],
        container(pic).padding([tokens::S3, tokens::S5]),
        crate::ui::scroll(body).height(Length::Shrink),
        container(actions).padding(tokens::S5),
    ]
    .width(tokens::DIALOG_W);
    container(card)
        .style(move |t: &iced::Theme| {
            let base = style::container::dialog(t);
            match colors {
                Some(_) => card_style(Palette::of(t), colors, base.shadow),
                None => base,
            }
        })
        .into()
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
        .close(&kit.icons, Msg::CloseDialog)
        .push(text("Shown in place of the name, only on this device.").size(tokens::FS_SM).line_height(text::LineHeight::Absolute(19.into())).style(style::text::muted))
        .push(modal::input("Nickname", value).on_input(Msg::NicknameText).on_submit(Msg::SaveNickname))
        .action(modal::btn("Cancel", Some(Msg::CloseDialog), style::button::Button::Outline))
        .action(modal::btn("Save", Some(Msg::SaveNickname), style::button::Button::Primary))
        .into()
}

/// A small button of the profile card (`Button size="sm" className="flex-1"`): 32 px, 13 px text, sharing the row. On a
/// themed card a secondary one is a dark translucent fill.
fn card_action<'a>(kit: &'a Kit, ink: Ink, icon: Icon, label: &'a str, msg: Msg, primary: bool, danger: bool) -> Element<'a, Msg> {
    let fg = if primary || danger { Color::WHITE } else { ink.strong };
    let themed = ink.themed && !primary && !danger;
    button(
        container(row![kit.icons.view(icon, tokens::ICON_SM, fg), text(label).size(tokens::FS_SM).font(fonts::MEDIUM).wrapping(text::Wrapping::None)].spacing(6).align_y(Alignment::Center))
            .center_x(Length::Fill)
            .center_y(32),
    )
    .padding([0.0, tokens::S3])
    .height(32)
    .width(Length::Fill)
    .on_press(msg)
    .style(move |t, st| {
        if danger {
            style::button::danger(t, st)
        } else if primary {
            style::button::primary(t, st)
        } else if themed {
            let a = if matches!(st, button::Status::Hovered | button::Status::Pressed) { 0.48 } else { 0.34 };
            button::Style { background: Some(Background::Color(Color { a, ..Color::BLACK })), text_color: Color::WHITE, border: border::rounded(tokens::R2), ..button::Style::default() }
        } else {
            style::button::secondary(t, st)
        }
    })
    .into()
}

/// A text line of the card in one of its ink colours.
fn ink_text<'a>(s: impl text::IntoFragment<'a>, size: f32, color: Color) -> iced::widget::Text<'a> {
    text(s).size(size).color(color)
}

/// The compact profile card beside a clicked member (`ProfileCardBody` in `profile/profile-card.tsx`): the banner,
/// the 88 px avatar over its edge, the name and tag, the handle in this server, the role, relay hosting, mutual
/// friends and servers, then Message, Verify safety number and the moderation the viewer may use. A profile with its
/// own colours draws the card in them.
pub fn profile_card<'a>(state: &'a State, look: Look<'a>, user: &'a str, community: Option<&'a str>) -> Element<'a, Msg> {
    let kit = look.kit;
    let p = *kit.palette();
    let shown = state.profile(user).map(ProfileLook::of_user);
    let colors = shown.and_then(|l| l.colors());
    let ink = Ink::new(&p, colors);
    let frame = move |content: Element<'a, Msg>| -> Element<'a, Msg> { container(content).width(300).clip(true).style(move |_| card_style(&p, colors, p.shadow[1])).into() };
    let (Some(view), Some(shown)) = (state.profile(user), shown) else {
        return frame(container(text("Loading…").size(tokens::FS_SM).style(style::text::muted)).padding(tokens::S4).into());
    };
    let open = look.community.filter(|c| Some(c.id.as_str()) == community);
    let member = open.and_then(|c| c.members.iter().find(|m| m.root_id == user));
    let is_me = look.me == Some(user);

    let pic = avatar(look.images, &view.root_id, &view.display_name, view.avatar.as_deref(), AvatarSize::Xl, Some(view.status)).ring(ink.ring);
    let ringed = container(pic).padding(6).style(move |_| container::Style { background: Some(Background::Color(ink.ring)), border: border::rounded(50), ..container::Style::default() });

    let mut body = Column::new().padding(iced::Padding { top: 0.0, left: tokens::S4, right: tokens::S4, bottom: tokens::S4 });
    body = body.push(ink_text(view.display_name.as_str(), tokens::FS_HEAD, ink.strong).font(fonts::BOLD).line_height(text::LineHeight::Absolute(24.into())));
    body = body.push(
        container(ink_text(format!("{}·{}", view.display_name, short_tag(user)), tokens::FS_SM, ink.muted).font(fonts::MONO).line_height(text::LineHeight::Absolute(20.into())))
            .padding(iced::Padding { top: 2.0, ..iced::Padding::ZERO }),
    );
    let gap = |e: Element<'a, Msg>| -> Element<'a, Msg> { container(e).padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }).into() };
    if let (Some(h), Some(c)) = (member.and_then(|m| m.handle.as_deref()), open) {
        body = body.push(gap(ink_text(format!("@{h} in {}", c.name), tokens::FS_SM, ink.text).font(fonts::MEDIUM).into()));
    }
    let chip = move |content: Element<'a, Msg>| -> Element<'a, Msg> {
        container(content)
            .height(20)
            .align_y(Alignment::Center)
            .padding([0.0, tokens::S2])
            .style(move |_| container::Style { background: Some(Background::Color(ink.chip)), border: border::rounded(10), ..container::Style::default() })
            .into()
    };
    if let Some(m) = member {
        let role = Role::parse(&m.role);
        let label = match role {
            Role::Owner => Some(("Owner", p.role_owner)),
            Role::Admin => Some(("Admin", p.role_admin)),
            Role::Moderator => Some(("Moderator", p.role_mod)),
            _ => None,
        };
        if let Some((label, color)) = label {
            body = body.push(gap(row![chip(ink_text(label, tokens::FS_META, color).font(fonts::SEMIBOLD).into())].into()));
        }
    }
    if !view.hosts_for.is_empty() {
        let names = view.hosts_for.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
        let badge = chip(
            row![kit.icons.view(Icon::Radio, 12.0, ink.link), ink_text("Relay host", tokens::FS_META, ink.link).font(fonts::SEMIBOLD)].spacing(4).align_y(Alignment::Center).into(),
        );
        body = body.push(gap(row![badge, ink_text(format!("for {names}"), tokens::FS_META, ink.muted).wrapping(text::Wrapping::None)].spacing(6).align_y(Alignment::Center).into()));
    }
    let mut social = Row::new().spacing(tokens::S3).align_y(Alignment::Center);
    if !view.mutual_friends.is_empty() {
        let n = view.mutual_friends.len();
        social = social
            .push(
                row![kit.icons.view(Icon::Users, tokens::ICON_SM, ink.link), ink_text(format!("{n} Mutual Friend{}", if n == 1 { "" } else { "s" }), tokens::FS_SM, ink.link).font(fonts::MEDIUM)]
                    .spacing(tokens::S2)
                    .align_y(Alignment::Center),
            )
            .push(ink_text("•", tokens::FS_META, ink.muted));
    }
    social = social.push(ink_text(people::mutual_servers(view.mutual_communities.len()), tokens::FS_META, ink.muted));
    body = body.push(gap(social.into()));

    if !is_me {
        let mut actions = Row::new().spacing(tokens::S2);
        actions = actions.push(card_action(kit, ink, Icon::MessageSquare, "Message", Msg::Act(Act::Message(user.to_string())), true, false));
        actions = actions.push(card_action(kit, ink, Icon::ShieldCheck, "Verify safety number", Msg::Act(Act::Verify(user.to_string())), false, false));
        body = body.push(container(actions).padding(iced::Padding { top: tokens::S3, ..iced::Padding::ZERO }));
        if let (Some(c), Some(m)) = (open, member) {
            let mut more = Row::new().spacing(tokens::S2);
            let mut any = false;
            for a in moderation::actions(&c.my_role, &m.role, m.banned, is_me) {
                any = true;
                more = more.push(card_action(
                    kit,
                    ink,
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
        column![banner(look.images, &shown, 105.0), iced::widget::Space::new().height(88.0 + 6.0 - 40.0 + tokens::S2)],
        iced::widget::pin(ringed).x(tokens::S4 - 6.0).y(105.0 - 40.0 - 6.0),
    ];
    frame(column![top, body].into())
}
