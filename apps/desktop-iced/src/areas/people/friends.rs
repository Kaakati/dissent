//! The Friends page (`components/friends/friends-page.tsx`, `friend-rows.tsx`, `add-friend.tsx`): the tabs, the search,
//! the rows with their actions, the Add Friend form and the Active Now column.

use dissent_core::{ContactEntry, ConversationSummary, Presence};
use dissent_ui_model::people::{self, friends_tabs, matches_search, FriendsTab, PENDING_TIP};
use iced::widget::{button, column, container, mouse_area, row, text, text_input, Column, Space};
use iced::{Alignment, Background, Element, Length};

use super::rows::{avatar, presence_label, short_tag};
use super::{Act, Msg, State};
use crate::ui::popover::{tip, TipPosition};
use crate::ui::{fonts, menu, modal, pill, scroll, style, tokens, AvatarSize, Icon, ImageCache, Kit, Palette, Pill, Placement};

/// The id of the Add Friend field.
pub const ADD_INPUT: &str = "add-friend";

/// Where a friend is in a call right now, as the line under their name.
fn call_of(root_id: &str, conversations: &[ConversationSummary]) -> Option<String> {
    conversations.iter().find_map(|c| {
        let live = c.live_call.as_ref()?;
        let in_call = live.participants.iter().any(|p| p.root_id == root_id) || (live.scope == Some("dm") && c.kind == "dm" && c.peer == root_id);
        in_call.then(|| if c.kind == "group" { c.name.clone() } else { "a direct call".into() })
    })
}

fn presence(p: &ContactEntry) -> Presence {
    if p.status != Presence::Offline {
        p.status
    } else if p.online {
        Presence::Online
    } else {
        Presence::Offline
    }
}

/// The people a tab lists, filtered by the search.
pub fn listed(state: &State, tab: FriendsTab) -> Vec<(&ContactEntry, Option<bool>)> {
    let Some(c) = state.contacts.value() else { return Vec::new() };
    let q = state.query.trim().to_lowercase();
    let keep = |p: &&ContactEntry| matches_search(&p.display_name, &p.suffix, &q) || q.parse::<dissent_core::RootId>().is_ok_and(|r| r.to_string() == p.root_id);
    match tab {
        FriendsTab::Online => c.contacts.iter().filter(|p| presence(p) != Presence::Offline).filter(keep).map(|p| (p, None)).collect(),
        FriendsTab::All => c.contacts.iter().filter(keep).map(|p| (p, None)).collect(),
        FriendsTab::Pending => c.incoming.iter().filter(keep).map(|p| (p, Some(true))).chain(c.outgoing.iter().filter(keep).map(|p| (p, Some(false)))).collect(),
        FriendsTab::Blocked => c.blocked.iter().filter(keep).map(|p| (p, None)).collect(),
    }
}

pub fn friends_view<'a>(state: &'a State, kit: &'a Kit, images: &'a ImageCache, conversations: &'a [ConversationSummary]) -> Element<'a, Msg> {
    let blocked = state.contacts.value().map_or(0, |c| c.blocked.len());
    let incoming = state.contacts.value().map_or(0, |c| c.incoming.len());
    let dot = container(Space::new()).width(4).height(4).style(|t| {
        let p = Palette::of(t);
        container::Style { background: Some(Background::Color(p.faint)), border: iced::border::rounded(2), ..container::Style::default() }
    });
    let mut tabs = row![].spacing(tokens::S2).align_y(Alignment::Center);
    for tab in friends_tabs(blocked, state.tab) {
        let selected = tab == state.tab && !state.add_open;
        let label = text(tab.label()).size(tokens::FS_UI).font(fonts::MEDIUM);
        let content: Element<'a, Msg> = if tab == FriendsTab::Pending && incoming > 0 {
            row![label, pill(people::count_label(incoming as u32), Pill::Accent)].spacing(tokens::S2).align_y(Alignment::Center).into()
        } else {
            label.into()
        };
        tabs = tabs.push(button(container(content).center_y(36)).height(36).padding([0.0, tokens::S3]).on_press(Msg::Tab(tab)).style(style::button::tab(selected)));
    }
    let open = state.add_open;
    let add = button(container(text("Add Friend").size(tokens::FS_SM).font(fonts::SEMIBOLD)).center_y(36))
        .height(36)
        .padding([0.0, tokens::S4])
        .on_press(Msg::ToggleAdd(true))
        .style(move |t, st| {
            let p = Palette::of(t);
            let hovered = matches!(st, button::Status::Hovered | button::Status::Pressed);
            let (bg, fg) = if open { (p.accent_tint, p.accent_text) } else if hovered { (p.accent_hover, p.on_accent) } else { (p.accent, p.on_accent) };
            button::Style { background: Some(Background::Color(bg)), text_color: fg, border: iced::border::rounded(tokens::PILL), ..button::Style::default() }
        });
    let bar = row![
        kit.icons.themed(Icon::Users, tokens::ICON, |p| p.muted),
        text("Friends").size(tokens::FS_HEAD).font(fonts::SEMIBOLD).style(style::text::strong),
        container(dot).padding([0.0, tokens::S2]),
        tabs,
        container(add).padding(iced::Padding { left: tokens::S2, ..iced::Padding::ZERO }),
    ]
    .spacing(tokens::S2)
    .align_y(Alignment::Center);
    let header = column![container(bar).padding([0.0, tokens::S4]).height(tokens::HEADER_H - 1.0).align_y(Alignment::Center).width(Length::Fill), crate::ui::separator()];

    let main: Element<'a, Msg> = if state.add_open {
        scroll(container(add_friend(state, kit)).padding([tokens::S4, tokens::S6])).height(Length::Fill).into()
    } else {
        list(state, kit, images, conversations)
    };
    let body = row![container(main).width(Length::Fill).height(Length::Fill), active_now(state, images, conversations)];
    container(column![header, body].width(Length::Fill).height(Length::Fill))
        .style(|t| style::container::surface(Palette::of(t), Palette::of(t).chat))
        .into()
}

/// A list's heading (`Section`): small caps, 16 px above it and 8 below.
fn section<'a>(title: String) -> Element<'a, Msg> {
    container(text(title.to_uppercase()).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted)).padding(iced::Padding { top: tokens::S4, bottom: tokens::S2, ..iced::Padding::ZERO }).into()
}

fn list<'a>(state: &'a State, kit: &'a Kit, images: &'a ImageCache, conversations: &'a [ConversationSummary]) -> Element<'a, Msg> {
    let tab = state.tab;
    let people = listed(state, tab);
    let search = text_input("Search", &state.query).on_input(Msg::Query).padding([10.0, 12.0]).size(tokens::FS_UI).style(style::input::default);
    let mut col = Column::new().padding([tokens::S4, tokens::S6]).width(Length::Fill);
    col = col.push(search).push(Space::new().height(tokens::S4));
    if state.contacts.value().is_none() {
        return col.push(container(text("Loading…").style(style::text::muted)).padding(tokens::S4)).into();
    }
    if people.is_empty() {
        return col.push(empty_tab(kit, tab)).into();
    }
    let has_incoming = state.contacts.value().is_some_and(|c| !c.incoming.is_empty());
    if tab == FriendsTab::Pending && has_incoming {
        col = col.push(
            container(row![kit.icons.themed(Icon::Info, tokens::ICON, |p| p.accent_text), text(PENDING_TIP).size(tokens::FS_UI).style(style::text::muted).width(Length::Fill)].spacing(tokens::S2).align_y(Alignment::Center))
                .padding(tokens::S3)
                .width(Length::Fill)
                .style(|t| {
                    let p = Palette::of(t);
                    container::Style { background: Some(Background::Color(p.sidebar)), border: iced::border::rounded(tokens::R2), ..container::Style::default() }
                }),
        );
    }
    col = col.push(section(tab.section(people.len())));
    for (i, (p, incoming)) in people.into_iter().enumerate() {
        if i > 0 {
            col = col.push(container(Space::new()).width(Length::Fill).height(1).style(|t| style::container::surface(Palette::of(t), Palette::of(t).divider)));
        }
        col = col.push(person_row(state, kit, images, conversations, p, tab, incoming));
    }
    scroll(col).height(Length::Fill).into()
}

/// The empty tab (`Empty`): a large faint people icon, a title and a line, 64 px down.
fn empty_tab<'a>(kit: &'a Kit, tab: FriendsTab) -> Element<'a, Msg> {
    let (t, l) = tab.empty();
    container(
        column![
            kit.icons.themed(Icon::Users, 40.0, |p| p.faint),
            text(t).size(tokens::FS_BODY).font(fonts::SEMIBOLD).style(style::text::body),
            text(l).size(tokens::FS_SM).style(style::text::muted).center(),
        ]
        .spacing(6)
        .max_width(360)
        .align_x(Alignment::Center),
    )
    .padding(iced::Padding { top: 64.0, ..iced::Padding::ZERO })
    .center_x(Length::Fill)
    .into()
}

/// A round 36 px action on a friend row, on the sidebar's colour (`RoundButton`).
fn round_button<'a>(kit: &'a Kit, icon: Icon, label: &'a str, msg: Msg) -> Element<'a, Msg> {
    let b = button(container(kit.icons.themed(icon, 18.0, |p| p.text)).center(36)).width(36).height(36).padding(0).on_press(msg).style(|t, st| {
        let p = Palette::of(t);
        let hovered = matches!(st, button::Status::Hovered | button::Status::Pressed);
        button::Style { background: Some(Background::Color(if hovered { p.elevated_hover } else { p.sidebar })), border: iced::border::rounded(18), ..button::Style::default() }
    });
    tip(b, label, TipPosition::Top)
}

/// A small text button on a request row (`Button size="sm"`): 36 px.
fn small_button<'a>(label: &'a str, msg: Msg, kind: fn(&iced::Theme, button::Status) -> button::Style) -> Element<'a, Msg> {
    button(container(text(label).size(tokens::FS_SM).font(fonts::SEMIBOLD)).center_y(36)).height(36).padding([0.0, tokens::S3]).on_press(msg).style(kind).into()
}

fn accept_style(t: &iced::Theme, st: button::Status) -> button::Style {
    let p = Palette::of(t);
    let hovered = matches!(st, button::Status::Hovered | button::Status::Pressed);
    let mut c = p.success;
    if hovered {
        c.a = 0.9;
    }
    button::Style { background: Some(Background::Color(c)), text_color: p.on_accent, border: iced::border::rounded(tokens::R2), ..button::Style::default() }
}

fn person_row<'a>(
    state: &'a State,
    kit: &'a Kit,
    images: &'a ImageCache,
    conversations: &'a [ConversationSummary],
    p: &'a ContactEntry,
    tab: FriendsTab,
    incoming: Option<bool>,
) -> Element<'a, Msg> {
    let pres = presence(p);
    let sub: String = match (tab, incoming) {
        (FriendsTab::Blocked, _) => "Blocked".into(),
        (_, Some(inc)) => people::request_line(inc, pres != Presence::Offline).into(),
        _ => call_of(&p.root_id, conversations).map_or_else(|| presence_label(pres).to_string(), |w| format!("In a call · {w}")),
    };
    let hovered = state.hovered.as_deref() == Some(p.root_id.as_str());
    let mut name_line = row![text(p.display_name.as_str()).size(tokens::FS_BODY).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None).style(style::text::strong)].spacing(tokens::S1).align_y(Alignment::End);
    if hovered {
        name_line = name_line.push(text(format!("·{}", short_tag(&p.root_id))).size(tokens::FS_META).font(fonts::MONO).style(style::text::muted));
    }
    let who = column![name_line, text(sub).size(tokens::FS_META).style(style::text::muted)].width(Length::Fill);
    let id = p.root_id.clone();
    let actions: Element<'a, Msg> = match (tab, incoming) {
        (FriendsTab::Blocked, _) => small_button("Unblock", Msg::Act(Act::Unblock(id)), style::button::secondary),
        (_, Some(true)) => row![small_button("Accept", Msg::Act(Act::Accept(id.clone())), accept_style), small_button("Ignore", Msg::Act(Act::Decline(id)), style::button::secondary)].spacing(tokens::S2).into(),
        (_, Some(false)) => small_button("Cancel", Msg::Act(Act::Cancel(id)), style::button::secondary),
        _ => {
            let more = vec![
                Act::Profile(id.clone()),
                Act::Verify(id.clone()),
                Act::CopyContactLink(id.clone()),
                Act::AskRemove { user: id.clone(), name: p.display_name.clone() },
                Act::AskBlock { user: id.clone(), name: p.display_name.clone() },
            ];
            let key = format!("friend:{id}");
            let open_menu = state.menu_for(&key).is_some();
            if hovered || open_menu {
                row![
                    round_button(kit, Icon::MessageCircle, "Message", Msg::Act(Act::Message(id.clone()))),
                    menu::dropdown(round_button(kit, Icon::EllipsisVertical, "More", Msg::OpenMenu(key.clone(), more, iced::Vector::ZERO)), state.menu_for(&key), &kit.icons, Placement::BELOW, Msg::Menu),
                ]
                .spacing(tokens::S2)
                .into()
            } else {
                Space::new().height(36).into()
            }
        }
    };
    let line = row![avatar(images, &p.root_id, &p.display_name, p.avatar.as_deref(), AvatarSize::Md, Some(if tab == FriendsTab::Blocked { Presence::Offline } else { pres })), who, actions]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
    let open = if incoming.is_some() || tab == FriendsTab::Blocked { None } else { Some(Msg::Act(Act::Message(p.root_id.clone()))) };
    let b = button(container(line).center_y(56))
        .padding(iced::Padding { left: tokens::S3, right: tokens::S2, ..iced::Padding::ZERO })
        .width(Length::Fill)
        .on_press_maybe(open)
        .style(move |t, st| {
            let p = Palette::of(t);
            let hover = hovered || matches!(st, button::Status::Hovered | button::Status::Pressed);
            button::Style { background: hover.then_some(Background::Color(p.hover)), text_color: p.text, ..button::Style::default() }
        });
    mouse_area(b).on_enter(Msg::Hover(p.root_id.clone(), true)).on_exit(Msg::Hover(p.root_id.clone(), false)).into()
}

/// The Add Friend form: a contact link or an address, and your own link to share.
fn add_friend<'a>(state: &'a State, kit: &'a Kit) -> Element<'a, Msg> {
    let _ = kit;
    let input = text_input("dissent://contact/…", &state.add_text)
        .id(ADD_INPUT)
        .on_input(Msg::AddText)
        .on_submit(Msg::AddSubmit)
        .padding([10.0, 12.0])
        .size(tokens::FS_UI)
        .style(style::input::default);
    let send = button(text("Send Friend Request").size(tokens::FS_UI).font(fonts::SEMIBOLD))
        .padding([10.0, 16.0])
        .on_press_maybe((!state.add_text.trim().is_empty() && !state.adding).then_some(Msg::AddSubmit))
        .style(style::button::primary);
    let mut col = column![
        text("Add Friend").size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong),
        text("Paste their contact link or address. They see your request and can accept it.").size(tokens::FS_SM).style(style::text::muted),
        row![input, send].spacing(tokens::S2).align_y(Alignment::Center),
    ]
    .spacing(tokens::S3)
    .padding([tokens::S5, tokens::S6]);
    if let Some(s) = &state.add_status {
        col = col.push(text(s.as_str()).size(tokens::FS_SM).style(if state.adding { style::text::muted } else { style::text::danger }));
    }
    col = col.push(crate::ui::separator()).push(share_yours(state));
    col.into()
}

fn share_yours(state: &State) -> Element<'_, Msg> {
    let link = state.contact_link.value().map_or("…", |l| l.as_str());
    column![
        text("Share yours").size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
        text(link).size(tokens::FS_SM).font(fonts::MONO).style(style::text::body),
        button(text("Copy contact link").size(tokens::FS_UI).font(fonts::MEDIUM))
            .padding([8.0, 14.0])
            .on_press_maybe(state.contact_link.value().map(|l| Msg::Copied(Ok(l.to_string()))))
            .style(style::button::secondary),
    ]
    .spacing(tokens::S2)
    .into()
}

/// The Add contact dialog (the "+" by Direct Messages; `openAddContactDialog`): a line of text, the field, the status
/// line, and one button. The field is a three-row text box, as the web UI's textarea.
pub fn add_dialog<'a>(state: &'a State, kit: &'a Kit) -> Element<'a, Msg> {
    let input = iced::widget::text_editor(&state.add_box)
        .placeholder("dsu1… or dissent://contact/…")
        .on_action(Msg::AddEdit)
        .size(tokens::FS_BODY)
        .line_height(lh(22.0))
        .padding([10.0, 12.0])
        .height(88)
        .style(style::input::editor);
    let mut d = modal::dialog("Add contact")
        .close(&kit.icons, Msg::CloseDialog)
        .push(text("Paste their address to start a direct conversation. A contact link works too.").size(tokens::FS_SM).line_height(lh(19.0)).style(style::text::muted))
        .push(input);
    if let Some(s) = &state.add_status {
        d = d.push(text(s.as_str()).size(tokens::FS_SM).style(if state.adding { style::text::muted } else { style::text::danger }));
    }
    let ready = !state.adding;
    d.action(modal::btn_icon(&kit.icons, Icon::UserPlus, "Add contact", ready.then_some(Msg::AddSubmit), style::button::Button::Primary)).into()
}

fn lh(px: f32) -> text::LineHeight {
    text::LineHeight::Absolute(px.into())
}

/// Active Now (`FriendsAside`), a card in the right column: friends in a call first, then the rest who are online, or
/// a quiet note when nobody is.
fn active_now<'a>(state: &'a State, images: &'a ImageCache, conversations: &'a [ConversationSummary]) -> Element<'a, Msg> {
    let mut col = Column::new().spacing(tokens::S4).padding(tokens::S4).width(Length::Fill);
    col = col.push(text("Active Now").size(17).font(fonts::BOLD).line_height(text::LineHeight::Absolute(24.into())).style(style::text::strong));
    let contacts = state.contacts.value().map_or(&[][..], |c| &c.contacts[..]);
    let in_call = contacts.iter().filter_map(|p| call_of(&p.root_id, conversations).map(|w| (p, format!("In a call · {w}"))));
    let online = contacts.iter().filter(|p| presence(p) != Presence::Offline && call_of(&p.root_id, conversations).is_none()).map(|p| (p, presence_label(presence(p)).to_string()));
    let cards: Vec<(&ContactEntry, String)> = in_call.chain(online).collect();
    let card_style = |t: &iced::Theme, st: button::Status| {
        let p = Palette::of(t);
        let hovered = matches!(st, button::Status::Hovered | button::Status::Pressed);
        button::Style { background: Some(Background::Color(if hovered { p.elevated } else { p.sidebar })), text_color: p.text, border: iced::border::rounded(tokens::R2), ..button::Style::default() }
    };
    if cards.is_empty() {
        col = col.push(
            container(
                column![
                    text("It’s quiet for now…").size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
                    text("When a friend joins a call or comes online, they’ll show up here.").size(tokens::FS_META).style(style::text::muted).center(),
                ]
                .spacing(tokens::S1)
                .align_x(Alignment::Center),
            )
            .padding(tokens::S4)
            .width(Length::Fill)
            .style(|t| {
                let p = Palette::of(t);
                container::Style { background: Some(Background::Color(p.sidebar)), border: iced::border::rounded(tokens::R2), ..container::Style::default() }
            }),
        );
    } else {
        let mut list = Column::new().spacing(tokens::S1);
        for (p, sub) in cards {
            list = list.push(
                button(
                    container(
                        row![
                            avatar(images, &p.root_id, &p.display_name, p.avatar.as_deref(), AvatarSize::Md, Some(presence(p))),
                            column![
                                text(p.display_name.as_str()).size(tokens::FS_UI).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None).style(style::text::strong),
                                text(sub).size(tokens::FS_META).wrapping(text::Wrapping::None).line_height(text::LineHeight::Absolute(16.into())).style(style::text::muted),
                            ]
                            .width(Length::Fill)
                        ]
                        .spacing(tokens::S3)
                        .align_y(Alignment::Center),
                    )
                    .center_y(40)
                    .clip(true),
                )
                .padding(tokens::S2)
                .width(Length::Fill)
                .on_press(Msg::Act(Act::Message(p.root_id.clone())))
                .style(card_style),
            );
        }
        col = col.push(list);
    }
    right_card(scroll(col).height(Length::Fill).into(), tokens::RIGHT_WIDE_W)
}

/// The right column's card (`RightPanel`): rounded, bordered, on the panel colour, 8 px in from the window's right and
/// bottom edges and 8 px below the header. `width` is the column's, margins included.
pub fn right_card<'a>(content: Element<'a, Msg>, width: f32) -> Element<'a, Msg> {
    container(container(content).width(Length::Fill).height(Length::Fill).clip(true).style(|t| {
        let p = Palette::of(t);
        container::Style { background: Some(Background::Color(p.panel)), border: iced::border::Border { color: p.border, width: 1.0, radius: tokens::R2.into() }, ..container::Style::default() }
    }))
    .width(width)
    .height(Length::Fill)
    .padding(iced::Padding { top: tokens::S2, right: tokens::S2, bottom: tokens::S2, left: 0.0 })
    .into()
}

/// "My contact link" (`openContactDialog`): the link read-only in mono with Copy beside it, its QR code (scanning it
/// adds you; it shows once the link has loaded), and your address (`AddressCard`). No footer.
pub fn contact_dialog<'a>(state: &'a State, look: super::Look<'a>) -> Element<'a, Msg> {
    let link = state.contact_link.value().map(|l| l.as_str());
    let field = modal::input("Creating link…", link.unwrap_or(""))
        .font(fonts::MONO)
        .size(tokens::FS_META)
        .width(Length::Fill)
        // Read-only, not disabled: the link reads at full strength.
        .style(|t, st| style::input::default(t, if st == text_input::Status::Disabled { text_input::Status::Active } else { st }));
    let copy = modal::btn_icon(&look.kit.icons, Icon::Copy, "Copy", link.map(|l| Msg::Copied(Ok(l.to_string()))), style::button::Button::Primary);
    let mut d = modal::dialog("My contact link")
        .close(&look.kit.icons, Msg::CloseDialog)
        .push(text("Share this so someone can message you directly, even without a shared server.").size(tokens::FS_SM).line_height(lh(19.0)).style(style::text::muted))
        .push(row![field, copy].spacing(tokens::S2).align_y(Alignment::Center));
    if let Some(qr) = state.contact_qr.view() {
        d = d.push(qr);
    }
    if let Some(me) = look.me {
        let short = if me.chars().count() > 16 { format!("{}…{}", me.chars().take(8).collect::<String>(), me.chars().skip(me.chars().count() - 6).collect::<String>()) } else { me.to_string() };
        let copy_me = button(look.kit.icons.themed(Icon::Copy, 16.0, |p| p.muted)).padding(4).on_press(Msg::Act(Act::CopyAddress(me.to_string()))).style(style::button::icon);
        d = d.push(
            row![
                text("Your address").size(tokens::FS_BODY).style(style::text::muted),
                text(short).font(fonts::MONO).size(tokens::FS_UI).style(style::text::strong),
                tip(copy_me, "Copy address", TipPosition::Top),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center)
            .padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }),
        );
    }
    d.into()
}

/// Screenshots of the people dialogs for comparing with the web UI, in `target/ui-shots/dialogs/`:
/// `cargo test -p dissent-desktop-iced --lib people::friends::shots -- --ignored`.
#[cfg(test)]
mod shots {
    use std::sync::Arc;

    use super::super::{Look, State};
    use crate::ui::{modal, ImageCache, Kit, Layer, Mode};

    fn shot(content: iced::Element<'_, super::Msg>, name: &str) {
        let settings = iced_test::core::Settings {
            fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
            default_font: crate::ui::fonts::SANS,
            ..Default::default()
        };
        let base = iced::widget::container(iced::widget::Space::new())
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(|t: &iced::Theme| iced::widget::container::Style { background: Some(crate::ui::Palette::of(t).chat.into()), ..Default::default() });
        let mut ui = iced_test::Simulator::with_size(settings, (1600.0, 900.0), modal::host(base, vec![Layer::new(content, None)]));
        let snap = ui.snapshot(&crate::ui::palette::theme(Mode::Dark)).expect("snapshot");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/dialogs");
        std::fs::create_dir_all(&dir).expect("shot dir");
        let _ = std::fs::remove_file(dir.join(format!("iced-{name}-wgpu.png")));
        snap.matches_image(dir.join(format!("iced-{name}.png"))).expect("write the snapshot");
    }

    #[test]
    #[ignore = "writes screenshots"]
    fn people_dialogs() {
        let kit = Kit::new(Mode::Dark);
        let images = ImageCache::new();
        let mut state = State::default();
        shot(super::add_dialog(&state, &kit), "add-contact");
        shot(super::super::profile::nickname_dialog(&kit, "Nickname for Maya", ""), "nickname");
        let link = "dissent://contact/dsu1d4arwuf5wqexxmt9v9kxjcm9qqqqqqqqqqqq".to_string();
        let (_task, handle) = iced::Task::<()>::none().abortable();
        let generation = state.contact_link.begin(handle);
        state.contact_link.finish(generation, Arc::new(link.clone()));
        state.contact_qr.set(&link);
        let me = "dsu1d4arwuf5wqexxmt9v9kxjcm9uxt372";
        let look = Look { kit: &kit, images: &images, conversations: &[], communities: &[], community: None, me: Some(me) };
        shot(super::contact_dialog(&state, look), "my-contact");
    }
}
