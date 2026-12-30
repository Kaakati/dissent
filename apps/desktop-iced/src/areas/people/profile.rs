//! A person's profile in a dialog (`components/profile/full-profile.tsx`, `profile-card.tsx`): the banner in their
//! colours, the avatar, the name and tag, the role in the open server, Member Since, mutual servers and friends, the
//! private note, the safety line and the actions (Message, Verify safety number, moderation). And the safety number
//! dialog (`components/dialogs/safety-dialog.tsx`).

use dissent_ui_model::moderation;
use dissent_ui_model::people::{self, Role};
use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{column, container, row, Column, Row};
use iced::{Alignment, Element, Length};

use super::look::{banner, card_style, Ink, ProfileLook};
use super::rows::{avatar, short_tag};
use super::{Act, Look, Msg, State};
use crate::ui::atoms::{btn_lg, button_with, input_themed, label, lh, surface, ButtonKind, Scale, Surface, Tone, Typeset, Weight};
use crate::ui::{atoms::{self, pill}, organisms, style, tokens, AvatarSize, Icon, Kit, Pill};

fn heading<'a>(ink: Ink, title: &'a str) -> Element<'a, Msg> {
    container(label(title.to_uppercase(), Scale::Caption).weight(Weight::Semibold).tone(Tone::Color(ink.muted))).padding([tokens::S3, 0.0]).into()
}

/// A button of the profile dialog: the danger or primary look, or on a themed profile a dark translucent fill.
fn action<'a>(kit: &'a Kit, ink: Ink, icon: Icon, caption: &'a str, msg: Msg, primary: bool, danger: bool) -> Element<'a, Msg> {
    let kind = if danger {
        ButtonKind::Danger
    } else if primary {
        ButtonKind::Primary
    } else if ink.themed {
        ButtonKind::Shade
    } else {
        ButtonKind::Secondary
    };
    button_with(row![kit.icons.themed(icon, tokens::ICON_SM, |p| p.on_accent), label(caption, Scale::Ui).weight(Weight::Semibold)].spacing(tokens::S2).align_y(Alignment::Center), kind)
        .padding([8.0, 14.0])
        .on_press(msg)
        .into()
}

pub fn profile_dialog<'a>(state: &'a State, look: Look<'a>, user: &'a str, community: Option<&'a str>, note: &'a str, editing: bool) -> Element<'a, Msg> {
    let kit = look.kit;
    let Some(view) = state.profile(user) else {
        return organisms::dialog("Profile").close(&kit.icons, Msg::CloseDialog).push(label("Loading…", Scale::Body).tone(Tone::Muted)).into();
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
    body = body.push(label(view.display_name.as_str(), Scale::Head).weight(Weight::Bold).tone(Tone::Color(ink.strong)));
    body = body.push(label(format!("{}·{}", view.display_name, short_tag(user)), Scale::Sm).weight(Weight::Mono).tone(Tone::Color(ink.muted)));
    if let Some(h) = member.and_then(|m| m.handle.as_deref()) {
        body = body.push(label(format!("@{h}"), Scale::Sm).tone(Tone::Color(ink.muted)));
    }
    body = body.push(container(tags).padding([tokens::S2, 0.0]));
    if let Some(since) = view.contact_since_ms.or(view.first_seen_ms) {
        body = body.push(heading(ink, "Member Since")).push(label(people::long_date(since, &chrono::Local), Scale::Ui).tone(Tone::Color(ink.text)));
    }
    body = body.push(heading(ink, "Mutual servers"));
    if view.mutual_communities.is_empty() {
        body = body.push(label("No mutual servers.", Scale::Sm).tone(Tone::Color(ink.muted)));
    } else {
        for c in &view.mutual_communities {
            body = body.push(
                button_with(label(c.name.as_str(), Scale::Ui).tone(Tone::Color(ink.text)), ButtonKind::Link)
                    .padding([4.0, 0.0])
                    .on_press(Msg::Out(super::Out::Open(crate::store::Route::Server { community: c.id.clone(), channel: None }))),
            );
        }
    }
    body = body.push(heading(ink, "Mutual friends")).push(
        label(if view.mutual_friends.is_empty() { "No mutual friends.".to_string() } else { people::mutual_friends(view.mutual_friends.len()) }, Scale::Sm)
            .tone(Tone::Color(ink.muted)),
    );
    // The address, with its QR code to scan and verify (`<AddressCard kind="user" label="Address" qr />`).
    if !state.profile_qr.text().is_empty() {
        let short = people::short_address(state.profile_qr.text());
        body = body.push(heading(ink, "Address")).push(
            row![
                label(short, Scale::Sm).weight(Weight::Mono).tone(Tone::Color(ink.strong)),
                button_with(kit.icons.view(Icon::Copy, tokens::ICON_SM, ink.muted), ButtonKind::Icon).padding(tokens::S1).on_press(Msg::Act(Act::CopyAddress(user.to_string()))),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center),
        );
        if let Some(qr) = state.profile_qr.view() {
            body = body
                .push(container(qr).padding([tokens::S2, 0.0]))
                .push(label("Scan to verify this address", Scale::Sm).tone(Tone::Color(ink.muted)));
        }
    }
    if !is_me {
        body = body.push(heading(ink, "Note"));
        if editing {
            body = body.push(
                row![
                    input_themed("Only visible to you", note, ink.themed)
                        .on_input(Msg::NoteText)
                        .on_submit(Msg::SaveNote)
                        .padding([8.0, 10.0])
                        .line_height(LineHeight::default()),
                    button_with(label("Save", Scale::Ui).weight(Weight::Semibold), ButtonKind::Primary).padding([8.0, tokens::S3]).on_press(Msg::SaveNote),
                    button_with(label("Cancel", Scale::Ui).tone(Tone::Color(ink.text)), if ink.themed { ButtonKind::ShadeGhost } else { ButtonKind::Ghost })
                        .padding([8.0, tokens::S3])
                        .on_press(Msg::EditNote(false)),
                ]
                .spacing(tokens::S2)
                .align_y(Alignment::Center),
            );
        } else {
            let shown = view.note.as_deref().filter(|n| !n.is_empty()).unwrap_or("Add a note (only visible to you)");
            body = body.push(button_with(label(shown, Scale::Sm).tone(Tone::Color(ink.text)), ButtonKind::Link).padding([4.0, 0.0]).on_press(Msg::EditNote(true)));
        }
        body = body.push(heading(ink, "Safety number")).push(
            label(people::safety_line(&view.display_name, view.verified_ms, view.key_changed_ms, |ms| people::short_date(ms, &chrono::Local)), Scale::Sm)
                .tone(Tone::Color(ink.muted)),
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
    let close = button_with(kit.icons.view(Icon::X, tokens::ICON, ink.muted), ButtonKind::Icon).padding(6).on_press(Msg::CloseDialog);
    let card = column![
        iced::widget::stack![banner, container(close).align_right(Length::Fill).padding(tokens::S2)],
        container(pic).padding([tokens::S3, tokens::S5]),
        crate::ui::atoms::scroll(body).height(Length::Shrink),
        container(actions).padding(tokens::S5),
    ]
    .width(tokens::DIALOG_W);
    match colors {
        Some(_) => surface(card, Surface::Fixed(card_style(kit.palette(), colors, kit.palette().shadow[2]))).into(),
        None => surface(card, Surface::Dialog).into(),
    }
}

pub fn safety_dialog<'a>(kit: &'a Kit, name: &'a str, key_changed: bool, number: Option<&'a Result<String, String>>) -> Element<'a, Msg> {
    let (title, line) = people::safety_copy(name, key_changed);
    let mut col = Column::new().spacing(tokens::S3);
    col = col.push(label(line, Scale::Sm).tone(Tone::Muted));
    match number {
        None => col = col.push(label("Working it out…", Scale::Body).tone(Tone::Muted)),
        Some(Err(e)) => col = col.push(label(e.as_str(), Scale::Body).tone(Tone::Danger)),
        Some(Ok(n)) => {
            let groups: Vec<&str> = n.split(' ').collect();
            for chunk in groups.chunks(4) {
                col = col.push(
                    Row::with_children(chunk.iter().map(|g| {
                        surface(label(g.to_string(), Scale::Body).weight(Weight::Mono).tone(Tone::Strong), Surface::Fill(|p| p.rail))
                            .center_x(Length::Fill)
                            .padding([10.0, 0.0])
                            .into()
                    }))
                    .spacing(tokens::S2),
                );
            }
        }
    }
    let header = label(title, Scale::Head).weight(Weight::Bold).tone(Tone::Strong);
    let buttons = row![
        button_with(label("Not now", Scale::Ui).weight(Weight::Medium), ButtonKind::Outline).padding([10.0, tokens::S5]).on_press(Msg::CloseDialog),
        btn_lg("They match", number.is_some_and(|n| n.is_ok()).then_some(Msg::SafetyMatch), ButtonKind::Primary),
    ]
    .spacing(tokens::S2);
    let _ = kit;
    surface(column![header, col, container(buttons).align_right(Length::Fill)].spacing(tokens::S4).padding(tokens::S5).width(tokens::DIALOG_W), Surface::Dialog)
        .into()
}

/// "Nickname for {name}" (`openNoteDialog(.., 'nickname')`): a name shown in place of theirs, only on this device. Empty
/// removes it.
pub fn nickname_dialog<'a>(kit: &'a Kit, title: &'a str, value: &'a str) -> Element<'a, Msg> {
    organisms::dialog(title)
        .close(&kit.icons, Msg::CloseDialog)
        .push(label("Shown in place of the name, only on this device.", Scale::Sm).line_height(lh(19.0)).tone(Tone::Muted))
        .push(atoms::input("Nickname", value).on_input(Msg::NicknameText).on_submit(Msg::SaveNickname))
        .action(atoms::btn("Cancel", Some(Msg::CloseDialog), style::button::Button::Outline))
        .action(atoms::btn("Save", Some(Msg::SaveNickname), style::button::Button::Primary))
        .into()
}

/// A small button of the profile card (`Button size="sm" className="flex-1"`): 32 px, 13 px text, sharing the row. On a
/// themed card a secondary one is a dark translucent fill.
fn card_action<'a>(kit: &'a Kit, ink: Ink, icon: Icon, caption: &'a str, msg: Msg, primary: bool, danger: bool) -> Element<'a, Msg> {
    let fg = if primary || danger { kit.palette().on_accent } else { ink.strong };
    let kind = if danger {
        ButtonKind::Danger
    } else if primary {
        ButtonKind::Primary
    } else if ink.themed {
        ButtonKind::Shade
    } else {
        ButtonKind::Secondary
    };
    button_with(
        container(row![kit.icons.view(icon, tokens::ICON_SM, fg), label(caption, Scale::Sm).weight(Weight::Medium).wrapping(Wrapping::None)].spacing(6).align_y(Alignment::Center))
            .center_x(Length::Fill)
            .center_y(tokens::HIT),
        kind,
    )
    .padding([0.0, tokens::S3])
    .height(tokens::HIT)
    .width(Length::Fill)
    .on_press(msg)
    .into()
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
    let frame = move |content: Element<'a, Msg>| -> Element<'a, Msg> { surface(content, Surface::Fixed(card_style(&p, colors, p.shadow[1]))).width(300).clip(true).into() };
    let (Some(view), Some(shown)) = (state.profile(user), shown) else {
        return frame(container(label("Loading…", Scale::Sm).tone(Tone::Muted)).padding(tokens::S4).into());
    };
    let open = look.community.filter(|c| Some(c.id.as_str()) == community);
    let member = open.and_then(|c| c.members.iter().find(|m| m.root_id == user));
    let is_me = look.me == Some(user);

    let pic = avatar(look.images, &view.root_id, &view.display_name, view.avatar.as_deref(), AvatarSize::Xl, Some(view.status)).ring(ink.ring);
    let ringed = surface(pic, Surface::PatchColor(ink.ring, 50.0)).padding(6);

    let mut body = Column::new().padding(iced::Padding { top: 0.0, left: tokens::S4, right: tokens::S4, bottom: tokens::S4 });
    body = body.push(label(view.display_name.as_str(), Scale::Head).weight(Weight::Bold).tone(Tone::Color(ink.strong)).line_height(lh(24.0)));
    body = body.push(
        container(label(format!("{}·{}", view.display_name, short_tag(user)), Scale::Sm).weight(Weight::Mono).tone(Tone::Color(ink.muted)).line_height(lh(20.0)))
            .padding(iced::Padding { top: 2.0, ..iced::Padding::ZERO }),
    );
    let gap = |e: Element<'a, Msg>| -> Element<'a, Msg> { container(e).padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }).into() };
    if let (Some(h), Some(c)) = (member.and_then(|m| m.handle.as_deref()), open) {
        body = body.push(gap(label(format!("@{h} in {}", c.name), Scale::Sm).weight(Weight::Medium).tone(Tone::Color(ink.text)).into()));
    }
    let chip = move |content: Element<'a, Msg>| -> Element<'a, Msg> {
        surface(content, Surface::PatchColor(ink.chip, 10.0))
            .height(20)
            .align_y(Alignment::Center)
            .padding([0.0, tokens::S2])
            .into()
    };
    if let Some(m) = member {
        let role = Role::parse(&m.role);
        let tag = match role {
            Role::Owner => Some(("Owner", p.role_owner)),
            Role::Admin => Some(("Admin", p.role_admin)),
            Role::Moderator => Some(("Moderator", p.role_mod)),
            _ => None,
        };
        if let Some((name, color)) = tag {
            body = body.push(gap(row![chip(label(name, Scale::Meta).weight(Weight::Semibold).tone(Tone::Color(color)).into())].into()));
        }
    }
    if !view.hosts_for.is_empty() {
        let names = view.hosts_for.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
        let badge = chip(
            row![kit.icons.view(Icon::Radio, 12.0, ink.link), label("Relay host", Scale::Meta).weight(Weight::Semibold).tone(Tone::Color(ink.link))].spacing(4).align_y(Alignment::Center).into(),
        );
        body = body.push(gap(row![badge, label(format!("for {names}"), Scale::Meta).tone(Tone::Color(ink.muted)).wrapping(Wrapping::None)].spacing(6).align_y(Alignment::Center).into()));
    }
    let mut social = Row::new().spacing(tokens::S3).align_y(Alignment::Center);
    if !view.mutual_friends.is_empty() {
        let n = view.mutual_friends.len();
        social = social
            .push(
                row![kit.icons.view(Icon::Users, tokens::ICON_SM, ink.link), label(format!("{n} Mutual Friend{}", if n == 1 { "" } else { "s" }), Scale::Sm).weight(Weight::Medium).tone(Tone::Color(ink.link))]
                    .spacing(tokens::S2)
                    .align_y(Alignment::Center),
            )
            .push(label("•", Scale::Meta).tone(Tone::Color(ink.muted)));
    }
    social = social.push(label(people::mutual_servers(view.mutual_communities.len()), Scale::Meta).tone(Tone::Color(ink.muted)));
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
