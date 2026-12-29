//! The Friends page (`components/friends/friends-page.tsx`, `friend-rows.tsx`, `add-friend.tsx`): the tabs, the search,
//! the rows with their actions, the Add Friend form and the Active Now column.

use dissent_core::{ContactEntry, ConversationSummary, Presence};
use dissent_ui_model::people::{self, friends_tabs, matches_search, FriendsTab, PENDING_TIP};
use iced::widget::{button, column, container, row, text, text_input, Column, Space};
use iced::{Alignment, Element, Length};

use super::rows::{avatar, empty, icon_button, presence_label, short_tag};
use super::{Act, Msg, State};
use crate::ui::{fonts, menu, modal, pill, scroll, style, tokens, AvatarSize, Icon, ImageCache, Kit, Pill, Placement};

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
    let mut bar = row![
        kit.icons.themed(Icon::Users, tokens::ICON, |p| p.muted),
        text("Friends").size(tokens::FS_BODY).font(fonts::SEMIBOLD).style(style::text::strong),
        container(Space::new().width(1).height(tokens::S5)).style(|t| style::container::surface(crate::ui::Palette::of(t), crate::ui::Palette::of(t).divider)),
    ]
    .spacing(tokens::S3)
    .align_y(Alignment::Center);
    for tab in friends_tabs(blocked, state.tab) {
        let selected = tab == state.tab && !state.add_open;
        let label = text(tab.label()).size(tokens::FS_UI).font(fonts::MEDIUM);
        let content: Element<'a, Msg> = if tab == FriendsTab::Pending && incoming > 0 {
            row![label, pill(people::count_label(incoming as u32), Pill::Accent)].spacing(tokens::S2).align_y(Alignment::Center).into()
        } else {
            label.into()
        };
        bar = bar.push(button(content).padding([6.0, 12.0]).on_press(Msg::Tab(tab)).style(style::button::tab(selected)));
    }
    let open = state.add_open;
    bar = bar.push(
        button(text("Add Friend").size(tokens::FS_UI).font(fonts::SEMIBOLD))
            .padding([6.0, 12.0])
            .on_press(Msg::ToggleAdd(!state.add_open))
            .style(move |t, st| if open { style::button::tab(true)(t, st) } else { style::button::primary(t, st) }),
    );
    let header = container(bar).padding([0.0, tokens::S4]).height(tokens::HEADER_H).align_y(Alignment::Center).width(Length::Fill);

    let main: Element<'a, Msg> = if state.add_open { add_friend(state, kit) } else { list(state, kit, images, conversations) };
    let body = row![container(main).width(Length::Fill).height(Length::Fill), active_now(kit, images, conversations)];
    column![header, crate::ui::separator(), body].width(Length::Fill).height(Length::Fill).into()
}

fn list<'a>(state: &'a State, kit: &'a Kit, images: &'a ImageCache, conversations: &'a [ConversationSummary]) -> Element<'a, Msg> {
    let tab = state.tab;
    let people = listed(state, tab);
    let search = text_input("Search", &state.query).on_input(Msg::Query).padding([8.0, 12.0]).size(tokens::FS_UI).style(style::input::default);
    let mut col = Column::new().spacing(2).padding([tokens::S4, tokens::S5]).width(Length::Fill);
    col = col.push(search);
    if tab == FriendsTab::Pending && !people.is_empty() {
        col = col.push(container(text(PENDING_TIP).size(tokens::FS_SM).style(style::text::muted)).padding([tokens::S2, 0.0]));
    }
    if state.contacts.value().is_none() {
        return col.push(container(text("Loading…").style(style::text::muted)).padding(tokens::S4)).into();
    }
    if people.is_empty() {
        let (t, l) = tab.empty();
        return col.push(empty(t, l)).into();
    }
    col = col.push(
        container(text(tab.section(people.len()).to_uppercase()).size(tokens::FS_CAPTION).font(fonts::SEMIBOLD).style(style::text::muted)).padding([tokens::S3, 0.0]),
    );
    for (p, incoming) in people {
        col = col.push(person_row(state, kit, images, conversations, p, tab, incoming));
    }
    scroll(col).height(Length::Fill).into()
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
    let who = column![
        row![
            text(p.display_name.as_str()).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
            text(format!("·{}", short_tag(&p.root_id))).size(tokens::FS_SM).font(fonts::MONO).style(style::text::muted),
        ]
        .spacing(tokens::S1)
        .align_y(Alignment::Center),
        text(sub).size(tokens::FS_SM).style(style::text::muted),
    ]
    .spacing(2)
    .width(Length::Fill);
    let id = p.root_id.clone();
    let actions: Element<'a, Msg> = match (tab, incoming) {
        (FriendsTab::Blocked, _) => icon_button(kit, Icon::Undo2, "Unblock", Some(Msg::Act(Act::Unblock(id)))),
        (_, Some(true)) => row![
            icon_button(kit, Icon::Check, "Accept", Some(Msg::Act(Act::Accept(id.clone())))),
            icon_button(kit, Icon::X, "Ignore", Some(Msg::Act(Act::Decline(id)))),
        ]
        .spacing(tokens::S2)
        .into(),
        (_, Some(false)) => icon_button(kit, Icon::X, "Cancel", Some(Msg::Act(Act::Cancel(id)))),
        _ => {
            let more = vec![
                Act::Profile(id.clone()),
                Act::Verify(id.clone()),
                Act::CopyContactLink(id.clone()),
                Act::AskRemove { user: id.clone(), name: p.display_name.clone() },
                Act::AskBlock { user: id.clone(), name: p.display_name.clone() },
            ];
            let key = format!("friend:{id}");
            row![
                icon_button(kit, Icon::MessageCircle, "Message", Some(Msg::Act(Act::Message(id.clone())))),
                menu::dropdown(icon_button(kit, Icon::EllipsisVertical, "More", Some(Msg::OpenMenu(key.clone(), more, iced::Vector::ZERO))), state.menu_for(&key), &kit.icons, Placement::BELOW, Msg::Menu),
            ]
            .spacing(tokens::S2)
            .into()
        }
    };
    let line = row![avatar(images, &p.root_id, &p.display_name, p.avatar.as_deref(), AvatarSize::Md, Some(pres)), who, actions].spacing(tokens::S3).align_y(Alignment::Center);
    button(line).padding([tokens::S2, tokens::S2]).width(Length::Fill).on_press(Msg::Act(Act::Profile(p.root_id.clone()))).style(style::button::row(false)).into()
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

/// The Add contact dialog (the "+" by Direct Messages): the same form as a dialog.
pub fn add_dialog<'a>(state: &'a State, kit: &'a Kit) -> Element<'a, Msg> {
    let input = text_input("dissent://contact/…", &state.add_text)
        .id(ADD_INPUT)
        .on_input(Msg::AddText)
        .on_submit(Msg::AddSubmit)
        .padding([10.0, 12.0])
        .size(tokens::FS_UI)
        .style(style::input::default);
    let mut d = modal::dialog("Add Friend")
        .description("Paste their contact link or address.")
        .close(&kit.icons, Msg::CloseDialog)
        .push(input);
    if let Some(s) = &state.add_status {
        d = d.push(text(s.as_str()).size(tokens::FS_SM).style(if state.adding { style::text::muted } else { style::text::danger }));
    }
    d = d.push(share_yours(state));
    d.action(button(text("Cancel").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([10.0, 20.0]).on_press(Msg::CloseDialog).style(style::button::ghost))
        .action(
            button(text("Send Friend Request").size(tokens::FS_UI).font(fonts::SEMIBOLD))
                .padding([10.0, 20.0])
                .on_press_maybe((!state.add_text.trim().is_empty() && !state.adding).then_some(Msg::AddSubmit))
                .style(style::button::primary),
        )
        .into()
}

/// Friends in a call right now.
fn active_now<'a>(kit: &'a Kit, images: &'a ImageCache, conversations: &'a [ConversationSummary]) -> Element<'a, Msg> {
    let _ = kit;
    let mut col = Column::new().spacing(tokens::S3).padding(tokens::S4).width(tokens::RIGHT_WIDE_W).height(Length::Fill);
    col = col.push(text("Active Now").size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong));
    let live: Vec<&ConversationSummary> = conversations.iter().filter(|c| c.live_call.is_some()).collect();
    if live.is_empty() {
        col = col.push(
            column![
                text("It’s quiet for now…").size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
                text("When a friend starts a call, it shows here.").size(tokens::FS_SM).style(style::text::muted),
            ]
            .spacing(tokens::S1)
            .align_x(Alignment::Center),
        );
    }
    for c in live {
        let n = c.live_call.as_ref().map_or(0, |l| l.participants.len());
        let name = if c.kind == "group" { c.name.as_str() } else { c.display_name.as_str() };
        let seed = if c.kind == "group" { c.id.as_str() } else { c.peer.as_str() };
        let target = if c.kind == "group" { crate::store::Route::Group { id: c.id.clone() } } else { crate::store::Route::Dm { peer: c.peer.clone() } };
        col = col.push(
            button(
                row![
                    avatar(images, seed, name, c.avatar.as_deref(), AvatarSize::Md, None),
                    column![
                        text(name).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
                        text(people::live_call_line(n, false)).size(tokens::FS_SM).style(style::text::muted),
                    ]
                ]
                .spacing(tokens::S3)
                .align_y(Alignment::Center),
            )
            .padding(tokens::S3)
            .width(Length::Fill)
            .on_press(Msg::Out(super::Out::Open(target)))
            .style(style::button::secondary),
        );
    }
    container(col).style(|t| style::container::surface(crate::ui::Palette::of(t), crate::ui::Palette::of(t).chat)).into()
}

/// "My contact link" (`openContactDialog`): the link that lets someone message you without a shared server, its QR
/// code (scanning it adds you; it shows once the link has loaded), and your address.
pub fn contact_dialog<'a>(state: &'a State, look: super::Look<'a>) -> Element<'a, Msg> {
    let link = state.contact_link.value().map(|l| l.as_str());
    let field = |label: &'a str, value: Option<&'a str>, copy: Option<Msg>| -> Element<'a, Msg> {
        column![
            text(label).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted),
            row![
                text_input("Loading…", value.unwrap_or("")).font(fonts::MONO).size(tokens::FS_SM).padding([10.0, 12.0]).width(Length::Fill).style(style::input::default),
                button(text("Copy").size(tokens::FS_UI).font(fonts::MEDIUM)).padding([10.0, 16.0]).on_press_maybe(copy).style(style::button::outline),
            ]
            .spacing(tokens::S2)
            .align_y(Alignment::Center),
        ]
        .spacing(tokens::S1)
        .into()
    };
    let mut d = modal::dialog("My contact link")
        .description("Share this so someone can message you directly, even without a shared server.")
        .close(&look.kit.icons, Msg::CloseDialog)
        .push(field("Contact link", link, link.map(|l| Msg::Copied(Ok(l.to_string())))));
    if let Some(qr) = state.contact_qr.view() {
        d = d.push(qr);
    }
    if let Some(me) = look.me {
        d = d.push(field("Your address", Some(me), Some(Msg::Act(Act::CopyAddress(me.to_string())))));
    }
    d.action(button(text("Done").size(tokens::FS_UI).font(fonts::SEMIBOLD)).padding([10.0, 20.0]).on_press(Msg::CloseDialog).style(style::button::primary)).into()
}
