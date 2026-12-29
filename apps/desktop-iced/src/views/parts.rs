//! The shell's pieces: the server rail, the Home and server sidebars, the channel tree and the user panel.

use dissent_core::{CommunitySummary, CommunityView, ConversationSummary, Presence, Status};
use dissent_ui_model::channel_layout::{self, Entry as LayoutEntry};
use dissent_ui_model::people::{count_label, live_call_line};
use dissent_ui_model::unread::channel_key;
use iced::widget::{button, column, container, mouse_area, row, text, Column, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};

use super::shell::{conv_key, now_ms, open_view, Act, Around, Ask, MenuFor, Msg, State};
use crate::store::Route;
use crate::ui::avatar::{hue_color, hue_of, initials};
use crate::ui::popover::{tip, TipPosition};
use crate::ui::tokens::*;
use crate::ui::{fonts, menu, pill, scroll, separator, style, Avatar, AvatarSize, Icon, ImageKind, Kit, Palette, Pill, Placement};

/// The entries a server shows now: its layout, or the two built-in groups.
pub fn layout_of(view: &CommunityView) -> Vec<LayoutEntry> {
    crate::areas::server::writes::layout_of(view)
}

/// The rail's left-edge markers: square on the left, round on the right.
const RIGHT_ROUND: iced::border::Radius = iced::border::Radius { top_left: 0.0, top_right: 4.0, bottom_right: 4.0, bottom_left: 0.0 };

fn picture<'a>(state: &'a State, path: Option<&str>) -> Option<&'a iced::widget::image::Handle> {
    state.images.get(ImageKind::Avatar, std::path::Path::new(path?))
}

fn surface(pick: fn(&Palette) -> Color) -> impl Fn(&Theme) -> container::Style {
    move |t| style::container::surface(Palette::of(t), pick(Palette::of(t)))
}

fn icon_button<'a>(kit: &Kit, icon: Icon, label: &'a str, on: Option<Msg>) -> Element<'a, Msg> {
    let b = button(container(kit.icons.themed(icon, ICON_SM, |p| p.muted)).center(Length::Fill))
        .width(HIT)
        .height(HIT)
        .padding(0)
        .style(style::button::icon)
        .on_press_maybe(on);
    tip(b, label, TipPosition::Top)
}

// ---------------------------------------------------------------------------------------------------------------
// Rail

pub fn rail<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let store = around.store;
    let open = store.open_community();
    let home_route = !matches!(store.route, Route::Server { .. });
    let convs = store.conversations.value().map_or(&[][..], |l| &l[..]);
    let dm_unread: u32 = convs.iter().filter(|c| !around.alerts.is_muted(&conv_key(c))).map(|c| c.unread).sum();

    let home = container(kit.icons.themed(Icon::MessageCircle, ICON_LG, move |p| if home_route { p.on_accent } else { p.text }))
        .center(RAIL_ITEM)
        .style(move |t| tile_style(Palette::of(t), home_route, None));
    let home = button(badged(home.into(), (dm_unread > 0).then(|| count_label(dm_unread))))
        .padding(0)
        .style(|_, _| button::Style::default())
        .on_press(Msg::Navigate(Route::Home));
    let mut list = Column::new().spacing(S2).align_x(Alignment::Center).push(with_pill(tip(home, "Direct Messages", TipPosition::Right), home_route, false));

    // People with unread messages, under Home.
    for c in convs.iter().filter(|c| c.unread > 0 && !around.alerts.is_muted(&conv_key(c))).take(3) {
        let name = shown_name(c);
        let route = conv_route(c);
        let a = Avatar::new(if c.kind == "group" { &c.id } else { &c.peer }, name).picture(picture(state, c.avatar.as_deref())).size(AvatarSize::Lg);
        let b = button(badged(a.into(), Some(count_label(c.unread)))).padding(0).style(|_, _| button::Style::default()).on_press(Msg::Navigate(route));
        list = list.push(tip(b, name, TipPosition::Right));
    }
    list = list.push(container(separator()).width(32));

    let snap = state.snapshot();
    let now = now_ms();
    if let Some(servers) = store.communities.value() {
        for c in servers.iter() {
            let selected = open == Some(c.id.as_str());
            let muted = snap.is_some_and(|s| s.server_muted(&c.id, now));
            let unread = !muted && snap.is_some_and(|s| s.server_unread(&c.id));
            let dragging = state.drag.as_ref().is_some_and(|d| d.over == c.id && d.id != c.id);
            list = list.push(with_pill(server_tile(state, kit, c, selected, dragging), selected, unread));
        }
    }
    let add = button(container(kit.icons.themed(Icon::Plus, ICON_LG, |p| p.success)).center(RAIL_ITEM).style(|t| tile_style(Palette::of(t), false, None)))
        .padding(0)
        .style(|_, _| button::Style::default())
        .on_press(Msg::Act(Act::Ask(Ask::AddServer)));
    list = list.push(tip(add, "Add a Server", TipPosition::Right));

    container(scroll(list).height(Length::Fill)).width(RAIL_W).height(Length::Fill).padding([S3, 0.0]).align_x(Alignment::Center).style(surface(|p| p.rail)).into()
}

fn tile_style(p: &Palette, selected: bool, hue: Option<Color>) -> container::Style {
    container::Style {
        background: Some(Background::Color(if selected { p.accent } else { hue.unwrap_or(p.chat) })),
        border: Border { radius: if selected { 16.0 } else { 24.0 }.into(), ..Border::default() },
        text_color: Some(if selected || hue.is_some() { p.on_accent } else { p.text }),
        ..container::Style::default()
    }
}

/// The white pill on the rail's left edge: tall for the open server, a dot for one with unread messages.
fn with_pill<'a>(tile: Element<'a, Msg>, selected: bool, unread: bool) -> Element<'a, Msg> {
    let h = if selected { 40.0 } else if unread { 8.0 } else { 0.0 };
    let bar = container(Space::new()).width(4).height(h).style(|t: &Theme| container::Style {
        background: Some(Background::Color(Palette::of(t).text_strong)),
        border: Border { radius: RIGHT_ROUND, ..Border::default() },
        ..container::Style::default()
    });
    row![bar, Space::new().width(S2), tile, Space::new().width(12)].align_y(Alignment::Center).into()
}

/// `tile` with a red count in its bottom-right corner.
fn badged<'a>(tile: Element<'a, Msg>, count: Option<String>) -> Element<'a, Msg> {
    match count {
        None => tile,
        Some(n) => iced::widget::stack![tile, container(pill(n, Pill::Count)).align_right(RAIL_ITEM).align_bottom(RAIL_ITEM)].into(),
    }
}

fn server_tile<'a>(state: &'a State, kit: &'a Kit, c: &'a CommunitySummary, selected: bool, drop_here: bool) -> Element<'a, Msg> {
    let face: Element<'a, Msg> = match picture(state, c.icon.as_deref()) {
        Some(h) => iced::widget::image(h.clone()).width(RAIL_ITEM).height(RAIL_ITEM).border_radius(if selected { 16.0 } else { 24.0 }).into(),
        None => {
            let hue = hue_color(hue_of(&c.id));
            container(text(initials(&c.name)).font(fonts::SEMIBOLD).size(FS_BODY))
                .center(RAIL_ITEM)
                .style(move |t| tile_style(Palette::of(t), selected, Some(hue)))
                .into()
        }
    };
    let face: Element<'a, Msg> = if drop_here {
        container(face).style(|t: &Theme| container::Style { border: Border { color: Palette::of(t).accent, width: 2.0, radius: 24.0.into() }, ..container::Style::default() }).into()
    } else {
        face
    };
    let mentions = (c.mentions > 0).then(|| count_label(c.mentions));
    let tile = mouse_area(badged(face, mentions))
        .on_press(Msg::Press(c.id.clone()))
        .on_enter(Msg::Enter(c.id.clone()))
        .on_release(Msg::Release)
        .interaction(iced::mouse::Interaction::Pointer);
    let for_ = MenuFor::Server(c.id.clone());
    let id = c.id.clone();
    let tile = menu::context(tile, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Server(id.clone()), at), Msg::Menu);
    tip(tile, &c.name, TipPosition::Right)
}

// ---------------------------------------------------------------------------------------------------------------
// Sidebar

fn shown_name(c: &ConversationSummary) -> &str {
    if c.kind == "group" && !c.name.is_empty() {
        &c.name
    } else if !c.display_name.is_empty() {
        &c.display_name
    } else {
        &c.name
    }
}

fn conv_route(c: &ConversationSummary) -> Route {
    if c.kind == "group" {
        Route::Group { id: c.id.clone() }
    } else {
        Route::Dm { peer: c.peer.clone() }
    }
}

/// The sidebar's body: the Home list or the open server's channel tree.
pub fn sidebar_body<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    match &around.store.route {
        Route::Server { community, channel } => match open_view(around.store, community) {
            Some(view) => server_sidebar(state, around, kit, view, channel.as_deref()),
            None => container(text("Loading…").size(FS_SM).style(style::text::faint)).padding(S4).height(Length::Fill).into(),
        },
        _ => home_sidebar(state, around, kit),
    }
}

/// The sidebar column: its body, the call bar (when another area draws one), and the user panel.
pub fn sidebar_frame<'a, M: 'a>(body: Element<'a, M>, call_bar: Option<Element<'a, M>>, panel: Element<'a, M>) -> Element<'a, M> {
    let mut col = column![container(body).height(Length::Fill)];
    if let Some(bar) = call_bar {
        col = col.push(container(bar).width(Length::Fill).style(surface(|p| p.panel))).push(separator());
    }
    container(col.push(panel)).width(SIDEBAR_W).height(Length::Fill).style(surface(|p| p.sidebar)).into()
}

fn nav_row<'a>(kit: &Kit, icon: Icon, label: &'a str, selected: bool, on: Msg) -> Element<'a, Msg> {
    nav_row_with(kit, icon, label, selected, on, None)
}

/// The sidebar's Transfers row, with "N active" while any run, are paused or wait (`ActiveBadge`).
fn transfers_row<'a>(kit: &Kit, active: usize) -> Element<'a, Msg> {
    let badge = (active > 0).then(|| {
        container(text(format!("{active} active")).size(FS_TINY).font(fonts::SEMIBOLD).style(|t: &iced::Theme| text::Style { color: Some(Palette::of(t).accent_text) }))
            .height(18)
            .padding([0.0, 6.0])
            .align_y(Alignment::Center)
            .style(|t: &iced::Theme| container::Style {
                background: Some(Background::Color(Palette::of(t).accent_tint)),
                border: iced::border::rounded(9),
                ..Default::default()
            })
            .into()
    });
    nav_row_with(kit, Icon::ArrowUpDown, "Transfers", false, Msg::Act(Act::Ask(Ask::Transfers)), badge)
}

fn nav_row_with<'a>(kit: &Kit, icon: Icon, label: &'a str, selected: bool, on: Msg, extra: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut content = row![kit.icons.themed(icon, ICON, |p| p.muted), text(label).size(FS_UI).font(fonts::MEDIUM)].spacing(S3).align_y(Alignment::Center);
    if let Some(extra) = extra {
        content = content.push(Space::new().width(Length::Fill)).push(extra);
    }
    button(content)
        .width(Length::Fill)
        .height(ROW_DM)
        .padding([0.0, S2])
        .style(style::button::row(selected))
        .on_press(on)
        .into()
}

fn home_sidebar<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let store = around.store;
    let find = button(text("Find or start a conversation").size(FS_SM))
        .width(Length::Fill)
        .padding([6.0, S2])
        .style(|t, s| {
            let p = Palette::of(t);
            let mut st = style::button::secondary(t, s);
            st.background = Some(Background::Color(p.rail));
            st.text_color = p.muted;
            st
        })
        .on_press(Msg::Out(super::shell::Out::People(crate::areas::people::Msg::Switcher(crate::areas::people::switcher::SwitcherMsg::Open))));
    let header = container(find).height(HEADER_H).padding([0.0, S3]).align_y(Alignment::Center);
    let friends = nav_row(kit, Icon::Users, "Friends", store.route == Route::Home, Msg::Navigate(Route::Home));
    let links = nav_row(kit, Icon::Link, "Invite links", false, Msg::Act(Act::Ask(Ask::InviteLinks)));
    let transfers = transfers_row(kit, around.transfers);
    let saved = nav_row(kit, Icon::Bookmark, "Saved Messages", false, Msg::Act(Act::Ask(Ask::SavedMessages)));

    let plus = button(kit.icons.themed(Icon::Plus, ICON_SM, |p| p.muted)).padding(2).style(style::button::icon).on_press(Msg::OpenMenu(MenuFor::NewConversation, iced::Vector::ZERO));
    let plus = menu::dropdown(tip(plus, "Create DM", TipPosition::Top), state.menu_for(&MenuFor::NewConversation), &kit.icons, Placement::BELOW, Msg::Menu);
    let heading = row![text("DIRECT MESSAGES").size(FS_CAPTION).font(fonts::SEMIBOLD).style(style::text::muted).width(Length::Fill), plus]
        .align_y(Alignment::Center)
        .padding([S2, S2]);

    let mut list = Column::new().spacing(2);
    let snap = state.snapshot();
    if let Some(convs) = store.conversations.value() {
        let mut ordered: Vec<&ConversationSummary> = convs.iter().collect();
        // Pinned first, in pin order; the rest as the engine sorts them (newest first).
        ordered.sort_by_key(|c| snap.and_then(|s| s.pinned.iter().position(|p| *p == conv_key(c))).unwrap_or(usize::MAX));
        for c in ordered {
            list = list.push(conversation_row(state, around, kit, c));
        }
        if convs.is_empty() {
            list = list.push(container(text("No conversations yet.").size(FS_SM).style(style::text::faint)).padding(S2));
        }
    }
    let body = column![friends, links, transfers, saved, heading, list].spacing(2).padding([0.0, S2]);
    column![header, separator(), scroll(body).height(Length::Fill)].into()
}

fn conversation_row<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, c: &'a ConversationSummary) -> Element<'a, Msg> {
    let key = conv_key(c);
    let route = conv_route(c);
    let selected = around.store.route == route;
    let muted = around.alerts.is_muted(&key);
    let pinned = state.snapshot().is_some_and(|s| s.pinned(&key));
    let name = shown_name(c);
    let group = c.kind == "group";
    let seed = if group { c.id.as_str() } else { c.peer.as_str() };
    let presence = if group { None } else { Some(c.status.unwrap_or(Presence::Offline)) };
    let avatar = Avatar::new(seed, name).picture(picture(state, c.avatar.as_deref())).size(AvatarSize::Md).presence(presence);
    let unread = c.unread > 0 && !muted;
    let title = text(name).size(FS_UI).font(if unread { fonts::SEMIBOLD } else { fonts::MEDIUM }).style(if unread || selected { style::text::strong } else { style::text::muted });
    let sub: Option<String> = match &c.live_call {
        Some(call) => Some(live_call_line(call.participants.len(), false)),
        None if group => Some(format!("{} members", c.members.len() + 1)),
        None => (!c.last_text.is_empty()).then(|| c.last_text.lines().next().unwrap_or_default().chars().take(40).collect()),
    };
    let mut lines = column![title];
    if let Some(s) = sub {
        lines = lines.push(text(s).size(FS_CAPTION).style(style::text::faint));
    }
    let mut r = row![avatar, lines.width(Length::Fill)].spacing(S3).align_y(Alignment::Center);
    if pinned {
        r = r.push(kit.icons.themed(Icon::Pin, ICON_SM, |p| p.faint));
    }
    if muted {
        r = r.push(kit.icons.themed(Icon::BellOff, ICON_SM, |p| p.faint));
    }
    if c.mentions > 0 && !muted {
        r = r.push(pill(count_label(c.mentions), Pill::Count));
    } else if unread {
        r = r.push(pill(count_label(c.unread), Pill::Count));
    }
    let close_key = key.clone();
    let close = button(kit.icons.themed(Icon::X, ICON_SM, |p| p.faint)).padding(2).style(style::button::icon).on_press(Msg::Act(if group {
        Act::People(crate::areas::people::Act::AskLeaveGroup { id: c.id.clone(), name: name.to_string() })
    } else {
        Act::CloseConversation(close_key)
    }));
    let r = r.push(tip(close, if group { "Leave group" } else { "Close DM" }, TipPosition::Top));
    let b = button(r).width(Length::Fill).height(ROW_DM).padding([0.0, S2]).style(style::button::row(selected)).on_press(Msg::Navigate(route));
    let for_ = MenuFor::Conversation(key.clone());
    menu::context(b, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Conversation(key.clone()), at), Msg::Menu)
}

fn server_sidebar<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, view: &'a CommunityView, channel: Option<&str>) -> Element<'a, Msg> {
    let cid = view.id.clone();
    let open = state.menu_for(&MenuFor::Header(cid.clone())).is_some();
    let chevron = if open { Icon::X } else { Icon::ChevronDown };
    let head = button(
        row![text(view.name.as_str()).size(FS_BODY).font(fonts::SEMIBOLD).style(style::text::strong).width(Length::Fill), kit.icons.themed(chevron, ICON_SM, |p| p.text)]
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(HEADER_H)
    .padding([0.0, S4])
    .style(|t, s| {
        let mut st = style::button::ghost(t, s);
        st.border.radius = 0.0.into();
        st
    })
    .on_press(Msg::OpenMenu(MenuFor::Header(cid.clone()), iced::Vector::ZERO));
    let head = menu::dropdown(head, state.menu_for(&MenuFor::Header(cid.clone())), &kit.icons, Placement::Side { side: crate::ui::Side::Below, align: crate::ui::Align::Center, gap: 4.0 }, Msg::Menu);

    let invite = nav_row(kit, Icon::UserPlus, "Invite people", false, Msg::Act(Act::Ask(Ask::Invite(cid.clone()))));
    let files = nav_row(kit, Icon::Folder, "Files", false, Msg::Act(Act::Ask(Ask::Files(cid.clone()))));
    let transfers = transfers_row(kit, around.transfers);
    let tree = channel_tree(state, around, kit, view, channel);
    let list_for = MenuFor::ChannelList(cid.clone());
    let c2 = cid.clone();
    let body = menu::context(
        container(column![invite, files, transfers, separator(), tree].spacing(2).padding([S2, S2])).width(Length::Fill),
        state.menu_for(&list_for),
        &kit.icons,
        move |at| Msg::OpenMenu(MenuFor::ChannelList(c2.clone()), at),
        Msg::Menu,
    );
    column![head, separator(), scroll(body).height(Length::Fill)].into()
}

fn channel_tree<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, view: &'a CommunityView, selected: Option<&str>) -> Element<'a, Msg> {
    let snap = state.snapshot();
    let hide_muted = snap.is_some_and(|s| s.prefs(&view.id).hide_muted_channels);
    let mut col = Column::new().spacing(2);
    if view.channels.is_empty() {
        return container(text("No channels yet.").size(FS_SM).style(style::text::faint)).padding(S2).into();
    }
    let entries = layout_of(view);
    let push_channel = |col: Column<'a, Msg>, id: &str| -> Column<'a, Msg> {
        let Some(ch) = view.channels.iter().find(|c| c.id == id) else { return col };
        let key = channel_key(&view.id, &ch.id);
        let muted = around.alerts.is_muted(&key);
        if muted && hide_muted && selected != Some(ch.id.as_str()) {
            return col;
        }
        let unread = !muted && snap.is_some_and(|s| s.unread.contains(&key));
        col.push(channel_row(state, kit, view, ch, selected == Some(ch.id.as_str()), unread, muted))
    };
    for e in &entries {
        match e {
            LayoutEntry::Channel(id) => col = push_channel(col, id),
            LayoutEntry::Category(cat) => {
                let collapsed = around.alerts.is_collapsed(&view.id, &cat.id) || cat.collapsed;
                col = col.push(category_row(state, kit, view, &cat.id, &cat.name, collapsed));
                for id in &cat.channels {
                    // A collapsed category still shows its open channel.
                    if !collapsed || selected == Some(id.as_str()) {
                        col = push_channel(col, id);
                    }
                }
            }
        }
    }
    col.into()
}

fn category_row<'a>(state: &'a State, kit: &'a Kit, view: &'a CommunityView, id: &str, name: &str, collapsed: bool) -> Element<'a, Msg> {
    let chevron = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
    let label = row![kit.icons.themed(chevron, 12.0, |p| p.muted), text(name.to_uppercase()).size(FS_CAPTION).font(fonts::SEMIBOLD).style(style::text::muted).width(Length::Fill)]
        .spacing(S1)
        .align_y(Alignment::Center);
    let toggle = button(label)
        .width(Length::Fill)
        .padding([S1, 2.0])
        .style(|_, _| button::Style::default())
        .on_press(Msg::ToggleCategory { community: view.id.clone(), category: id.to_string(), collapsed: !collapsed });
    let mut r = row![toggle].align_y(Alignment::Center).padding(iced::Padding { top: S3, ..iced::Padding::ZERO });
    if view.can_manage_channels {
        let voice = id == channel_layout::VIRTUAL_VOICE;
        let category = (!channel_layout::is_local(id)).then(|| id.to_string());
        let add = button(kit.icons.themed(Icon::Plus, ICON_SM, |p| p.muted))
            .padding(2)
            .style(style::button::icon)
            .on_press(Msg::Act(Act::Ask(Ask::CreateChannel { community: view.id.clone(), voice, category })));
        r = r.push(tip(add, "Create Channel", TipPosition::Top));
    }
    let for_ = MenuFor::Category(view.id.clone(), id.to_string());
    let (c, k) = (view.id.clone(), id.to_string());
    menu::context(r, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Category(c.clone(), k.clone()), at), Msg::Menu)
}

fn channel_row<'a>(
    state: &'a State,
    kit: &'a Kit,
    view: &'a CommunityView,
    ch: &'a dissent_core::ChannelInfo,
    selected: bool,
    unread: bool,
    muted: bool,
) -> Element<'a, Msg> {
    let icon = if ch.voice {
        Icon::Volume2
    } else if ch.private {
        Icon::Lock
    } else {
        Icon::Hash
    };
    let strong = selected || unread;
    let mut r = row![
        kit.icons.themed(icon, ICON_SM + 2.0, move |p| if strong { p.text_strong } else { p.faint }),
        text(ch.name.as_str()).size(FS_UI).font(if unread { fonts::SEMIBOLD } else { fonts::MEDIUM }).style(if strong { style::text::strong } else { style::text::muted }).width(Length::Fill)
    ]
    .spacing(S2)
    .align_y(Alignment::Center);
    if muted {
        r = r.push(kit.icons.themed(Icon::BellOff, ICON_SM, |p| p.faint));
    }
    if ch.mentions > 0 && !muted {
        r = r.push(pill(count_label(ch.mentions), Pill::Count));
    }
    let on = if ch.voice {
        Msg::Act(Act::Ask(Ask::JoinVoice { community: view.id.clone(), channel: ch.id.clone() }))
    } else {
        Msg::Navigate(Route::Server { community: view.id.clone(), channel: Some(ch.id.clone()) })
    };
    let b = button(r).width(Length::Fill).height(ROW_CHANNEL).padding([0.0, S2]).style(style::button::row(selected)).on_press(on);
    // The unread dot on the left edge.
    let b: Element<'a, Msg> = if unread && !selected {
        let dot = container(Space::new()).width(4).height(8).style(|t: &Theme| container::Style {
            background: Some(Background::Color(Palette::of(t).text_strong)),
            border: Border { radius: RIGHT_ROUND, ..Border::default() },
            ..container::Style::default()
        });
        iced::widget::stack![b, container(dot).height(ROW_CHANNEL).align_y(Alignment::Center)].into()
    } else {
        b.into()
    };
    let for_ = MenuFor::Channel(view.id.clone(), ch.id.clone());
    let (c, k) = (view.id.clone(), ch.id.clone());
    let row_el = menu::context(b, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Channel(c.clone(), k.clone()), at), Msg::Menu);
    if !ch.voice {
        return row_el;
    }
    // Who is in the voice channel.
    let people = view.voice_channels.iter().find(|v| v.id == ch.id).map_or(&[][..], |v| &v.participants[..]);
    let mut col = column![row_el];
    for p in people {
        let picture_path = view.members.iter().find(|m| m.root_id == p.root_id).and_then(|m| m.avatar.as_deref());
        let mut r = row![Avatar::new(&p.root_id, &p.display_name).picture(picture(state, picture_path)).size(AvatarSize::Xs).speaking(p.speaking), text(p.display_name.as_str()).size(FS_SM).style(style::text::muted).width(Length::Fill)]
            .spacing(S2)
            .align_y(Alignment::Center);
        if p.muted {
            r = r.push(kit.icons.themed(Icon::MicOff, ICON_SM, |p| p.faint));
        }
        if p.deafened {
            r = r.push(kit.icons.themed(Icon::Headphones, ICON_SM, |p| p.danger));
        }
        col = col.push(
            button(r)
                .width(Length::Fill)
                .padding(iced::Padding { top: 2.0, right: S2, bottom: 2.0, left: S8 })
                .style(style::button::row(false))
                .on_press(Msg::Out(super::shell::Out::People(crate::areas::people::Msg::ShowProfile { user: p.root_id.clone(), community: Some(view.id.clone()) }))),
        );
    }
    col.into()
}

// ---------------------------------------------------------------------------------------------------------------
// User panel

fn presence_of(s: Status) -> Presence {
    match s {
        Status::Online => Presence::Online,
        Status::Idle => Presence::Idle,
        Status::Dnd => Presence::Dnd,
        Status::Invisible => Presence::Offline,
    }
}

fn status_word(s: Status) -> &'static str {
    match s {
        Status::Online => "Online",
        Status::Idle => "Idle",
        Status::Dnd => "Do Not Disturb",
        Status::Invisible => "Invisible",
    }
}

/// The user panel. `strip` draws the shell's own "Voice Connected" line; off when the calls area draws its call bar.
pub fn user_panel<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, strip: bool) -> Element<'a, Msg> {
    let snap = state.snapshot();
    let call = snap.and_then(|s| s.call.as_ref());
    let status = snap.and_then(|s| s.status).map_or(Status::Online, |(s, _)| s);
    let mut col = Column::new();
    if let Some(c) = call.filter(|_| strip) {
        let place = match (&c.channel_name, &c.community_name) {
            (Some(ch), Some(server)) => format!("{ch} / {server}"),
            (Some(ch), None) => ch.clone(),
            _ => "Call".to_string(),
        };
        let strip = row![
            column![text("Voice Connected").size(FS_SM).font(fonts::SEMIBOLD).style(style::text::success), text(place).size(FS_CAPTION).style(style::text::muted)].width(Length::Fill),
            icon_button(kit, Icon::PhoneOff, "Disconnect", Some(Msg::Disconnect)),
        ]
        .align_y(Alignment::Center)
        .padding([S2, S2]);
        col = col.push(strip).push(separator());
    }
    let me = around.store.me.value();
    let (root, name): (&str, &str) = me.map_or(("", ""), |m| (m.root_id.as_str(), m.display_name.as_str()));
    let shown = if name.is_empty() { "Set a display name" } else { name };
    let avatar = Avatar::new(root, shown).picture(picture(state, me.and_then(|m| m.avatar.as_deref()))).size(AvatarSize::Sm).presence(Some(presence_of(status))).ring(kit.palette().panel);
    let line = if call.is_some() { "In a call" } else { status_word(status) };
    let who = button(row![avatar, column![text(shown).size(FS_SM).font(fonts::SEMIBOLD).style(style::text::strong), text(line).size(FS_CAPTION).style(style::text::muted)]].spacing(S2).align_y(Alignment::Center))
        .width(Length::Fill)
        .padding([S1, S1])
        .style(style::button::ghost)
        .on_press(Msg::OpenMenu(MenuFor::Status, iced::Vector::ZERO));
    let who = menu::dropdown(who, state.menu_for(&MenuFor::Status), &kit.icons, Placement::Side { side: crate::ui::Side::Above, align: crate::ui::Align::Start, gap: 8.0 }, Msg::Menu);
    let (mic_icon, mic_label) = match call {
        Some(c) if c.muted => (Icon::MicOff, "Unmute"),
        Some(_) => (Icon::Mic, "Mute"),
        None => (Icon::Mic, "Join a call to use your microphone"),
    };
    let deaf_label = match call {
        Some(c) if c.deafened => "Undeafen",
        Some(_) => "Deafen",
        None => "Join a call to deafen",
    };
    let has_call = call.is_some();
    let buttons = row![
        icon_button(kit, mic_icon, mic_label, has_call.then_some(Msg::ToggleMute)),
        icon_button(kit, Icon::Headphones, deaf_label, has_call.then_some(Msg::ToggleDeafen)),
        icon_button(kit, Icon::Settings, "User Settings", Some(Msg::Act(Act::Ask(Ask::UserSettings)))),
    ];
    col = col.push(row![who, buttons].align_y(Alignment::Center).padding([S2, S2]));
    container(col).width(Length::Fill).style(surface(|p| p.panel)).into()
}
