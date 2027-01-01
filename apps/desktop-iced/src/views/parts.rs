//! The shell's pieces: the server rail, the Home and server sidebars, the channel tree and the user panel.

use dissent_core::{CommunitySummary, CommunityView, ConversationSummary, Presence, Status};
use dissent_ui_model::channel_layout::{self, Entry as LayoutEntry};
use dissent_ui_model::people::{count_label, live_call_line};
use dissent_ui_model::unread::channel_key;
use iced::widget::text::Wrapping;
use iced::widget::{column, container, mouse_area, row, Column, Space};
use iced::{Alignment, Element, Length, Padding, Theme};

use super::shell::{conv_key, now_ms, open_view, Act, Around, Ask, MenuFor, Msg, State};
use crate::areas::people;
use crate::store::Route;
use crate::ui::atoms::{button_with, icon_button, label, lh, pill_tall, slider as kit_slider, surface, tip, unread_mark, ButtonKind, IconButton, Scale, Surface, TipPosition, Tone, Typeset, Weight};
use crate::ui::molecules::{avatar_group, collapsible_header, search_button, section_header, split_button as join_split, split_main, split_options, Face, ListRow};
use crate::ui::organisms::{header_bar_padded, rail as kit_rail, server_top::{self, on_banner as banner_behind}, ServerBanner};
use crate::ui::tokens::*;
use crate::ui::{atoms::{pill, scroll, separator}, organisms::menu, style, Avatar, AvatarSize, Icon, ImageKind, Kit, MenuMsg, Palette, Pill, Placement};

/// The owl mark (moved to the kit's atoms; onboarding still reaches it here).
pub use crate::ui::atoms::owl;

/// The entries a server shows now: its layout, or the two built-in groups.
pub fn layout_of(view: &CommunityView) -> Vec<LayoutEntry> {
    crate::areas::server::writes::layout_of(view)
}

fn picture<'a>(state: &'a State, path: Option<&str>) -> Option<&'a iced::widget::image::Handle> {
    state.images.get(ImageKind::Avatar, std::path::Path::new(path?))
}

// ---------------------------------------------------------------------------------------------------------------
// Rail

pub fn rail<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let store = around.store;
    let open = store.open_community();
    let home_route = !matches!(store.route, Route::Server { .. });
    let convs = store.conversations.value().map_or(&[][..], |l| &l[..]);
    let open_conv = super::shell::route_key(&store.route);
    // Unread conversations make the Home badge; the number is how many there are.
    let dm_unread = convs.iter().filter(|c| c.unread > 0 && !around.alerts.is_muted(&conv_key(c))).count() as u32;

    let home = kit_rail::home(owl(ICON_LG, move |p| if home_route { p.on_accent } else { p.brand }), home_route, Msg::Navigate(Route::Home));
    let mut items = vec![kit_rail::item(tip(home, "Direct Messages", TipPosition::Right), home_route, false, (dm_unread > 0).then(|| count_label(dm_unread)))];

    // Conversations with unread messages, under Home: five, then "+N". The open one never shows here.
    let unread: Vec<&ConversationSummary> =
        convs.iter().filter(|c| c.unread > 0 && !around.alerts.is_muted(&conv_key(c)) && open_conv.as_deref() != Some(conv_key(c).as_str())).collect();
    for c in unread.iter().take(UNREAD_DMS_SHOWN) {
        let name = shown_name(c);
        let face: Element<'a, Msg> = if c.kind == "group" { group_avatar(state, c, true) } else { Avatar::new(&c.peer, name).picture(picture(state, c.avatar.as_deref())).decoration(state.images.decoration_of(&c.peer, AvatarSize::Lg)).size(AvatarSize::Lg).into() };
        items.push(kit_rail::item(tip(kit_rail::face(face, Msg::Navigate(conv_route(c))), name, TipPosition::Right), false, false, Some(count_label(c.unread))));
    }
    if unread.len() > UNREAD_DMS_SHOWN {
        let more = kit_rail::more(format!("+{}", unread.len() - UNREAD_DMS_SHOWN), Msg::Navigate(Route::Home));
        items.push(kit_rail::item(tip(more, "More unread conversations", TipPosition::Right), false, false, None));
    }
    items.push(kit_rail::divider());

    let snap = state.snapshot();
    let now = now_ms();
    if let Some(servers) = store.communities.value() {
        for c in servers.iter() {
            let selected = open == Some(c.id.as_str());
            let muted = snap.is_some_and(|s| s.server_muted(&c.id, now));
            let unread = !muted && snap.is_some_and(|s| s.server_unread(&c.id));
            let dragging = state.drag.as_ref().is_some_and(|d| d.over == c.id && d.id != c.id);
            let mentions = (c.mentions > 0).then(|| count_label(c.mentions));
            items.push(kit_rail::item(server_tile(state, kit, c, dragging), selected, unread, mentions));
        }
    }
    let add = kit_rail::add(&kit.icons, Msg::Act(Act::Ask(Ask::AddServer)));
    items.push(kit_rail::item(tip(add, "Add a Server", TipPosition::Right), false, false, None));
    if let Some(version) = around.update {
        let get = kit_rail::update(&kit.icons, Msg::Act(Act::Ask(Ask::ViewUpdate)));
        let get = container(get).id(update_tile_id());
        items.push(kit_rail::item(tip(get, format!("Update available: v{}", version.trim_start_matches('v')), TipPosition::Right), false, false, None));
    }
    kit_rail::rail(items)
}

/// The rail's update tile, for finding it in tests.
pub fn update_tile_id() -> iced::widget::Id {
    iced::widget::Id::new("rail-update")
}

/// How many unread conversations the rail shows before "+N".
const UNREAD_DMS_SHOWN: usize = 5;

fn server_tile<'a>(state: &'a State, kit: &'a Kit, c: &'a CommunitySummary, drop_here: bool) -> Element<'a, Msg> {
    let face = kit_rail::server_face(&c.id, &c.name, picture(state, c.icon.as_deref()), drop_here);
    let tile = mouse_area(face)
        .on_press(Msg::Press(c.id.clone()))
        .on_enter(Msg::Enter(c.id.clone()))
        .on_release(Msg::Release)
        .interaction(iced::mouse::Interaction::Pointer);
    let for_ = MenuFor::Server(c.id.clone());
    let id = c.id.clone();
    let tile = menu::context(tile, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Server(id.clone()), at), Msg::Menu);
    tip(tile, &c.name, TipPosition::Right)
}

/// A group conversation's picture: two members' avatars, one over the other (`GroupAvatar` in `sidebar.tsx`). 32 px
/// with 20 px faces in the sidebar; `large`, 48 px with 28 px faces on the rail.
pub fn group_avatar<'a>(state: &'a State, c: &'a ConversationSummary, large: bool) -> Element<'a, Msg> {
    let face = |m: &'a dissent_core::ConvMember| Face { seed: &m.root_id, name: &m.display_name, picture: picture(state, m.avatar.as_deref()) };
    let ring: fn(&Palette) -> iced::Color = if large { |p| p.rail } else { |p| p.sidebar };
    let mut members = c.members.iter();
    avatar_group([members.next().map(face), members.next().map(face)], large, ring)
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
            None => container(label("Loading…", Scale::Sm).tone(Tone::Faint)).padding(S4).height(Length::Fill).into(),
        },
        _ => home_sidebar(state, around, kit),
    }
}

/// The user panel's height: 58 px for the controls row, 60 more with the voice strip, plus its 1 px border.
pub fn panel_height(strip: bool, bar: bool) -> f32 {
    58.0 + 2.0 + if strip || bar { 60.0 } else { 0.0 }
}

/// A line of text that never wraps: cut to about `max` px with "…" (the web UI's `truncate`), and clipped past that.
fn one_line<'a>(s: &str, scale: Scale, max: f32) -> iced::widget::Text<'a, Theme> {
    label(ellipsize(s, scale.px(), max), scale).wrapping(Wrapping::None)
}

/// `s` shortened with "…" to fit about `max` px at `size` px (Google Sans averages a little over half an em a glyph).
pub fn ellipsize(s: &str, size: f32, max: f32) -> String {
    crate::ui::ellipsize(s, size, max)
}

/// A sidebar row's content, centred in the row's height.
fn row_content<'a>(content: impl Into<Element<'a, Msg>>, h: f32) -> Element<'a, Msg> {
    container(content).height(h).width(Length::Fill).align_y(Alignment::Center).clip(true).into()
}

fn nav_row<'a>(kit: &Kit, icon: Icon, label: &'a str, selected: bool, on: Msg) -> Element<'a, Msg> {
    nav_row_with(kit, icon, label, selected, on, None)
}

/// The sidebar's Transfers row, with "N active" while any run, are paused or wait (`ActiveBadge`).
fn transfers_row<'a>(kit: &Kit, active: usize) -> Element<'a, Msg> {
    let badge = (active > 0).then(|| pill_tall(format!("{active} active"), Pill::AccentTint));
    nav_row_with(kit, Icon::ArrowUpDown, "Transfers", false, Msg::Act(Act::Ask(Ask::Transfers)), badge)
}

/// The quick links (`QuickLink`): 40 px, a 20 px muted icon, the label, and an optional badge on the right.
fn nav_row_with<'a>(kit: &Kit, icon: Icon, name: &'a str, selected: bool, on: Msg, extra: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let name = label(name, Scale::Ui).weight(Weight::Medium).width(Length::Fill).wrapping(Wrapping::None);
    let mut r = ListRow::new(kit.icons.themed(icon, ICON, |p| p.muted), name, ButtonKind::Row { selected }).gap(S2).height(QUICK_H).on_press(on);
    if let Some(extra) = extra {
        r = r.trail(extra);
    }
    r.into()
}

/// A quick link's height (`h-10`).
const QUICK_H: f32 = 40.0;

/// The top of the column (`HomeTop`, `ServerTop`): 56 px with a 1 px line under it.
fn column_top<'a>(content: Element<'a, Msg>) -> Element<'a, Msg> {
    header_bar_padded(content, None, [0.0, S2])
}

fn count_pill<'a>(n: u32, kind: Pill) -> Element<'a, Msg> {
    pill(count_label(n), kind)
}

fn home_sidebar<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let store = around.store;
    let find = search_button(
        "Find or start a conversation",
        Msg::Out(super::shell::Out::People(crate::areas::people::Msg::Switcher(crate::areas::people::switcher::SwitcherMsg::Open))),
    );
    let header = column_top(find);
    let incoming = around.people.contacts.value().map_or(0, |c| c.incoming.len()) as u32;
    let friends = nav_row_with(kit, Icon::Users, "Friends", store.route == Route::Home, Msg::Navigate(Route::Home), (incoming > 0).then(|| count_pill(incoming, Pill::Accent)));
    let links = nav_row(kit, Icon::Link, "Invite links", false, Msg::Act(Act::Ask(Ask::InviteLinks)));
    let transfers = transfers_row(kit, around.transfers);
    let saved = nav_row(kit, Icon::Bookmark, "Saved Messages", false, Msg::Act(Act::Ask(Ask::SavedMessages)));

    let plus = icon_button(&kit.icons, Icon::Plus, Some(Msg::OpenMenu(MenuFor::NewConversation, iced::Vector::ZERO)), ButtonKind::Ghost);
    let plus = menu::dropdown(tip(plus, "Create DM", TipPosition::Top), state.menu_for(&MenuFor::NewConversation), &kit.icons, Placement::BELOW, Msg::Menu);
    let heading = section_header("Direct Messages", true, Some(plus));

    let mut list = column![friends, links, transfers, saved, container(separator()).padding([S2, 0.0]), heading].spacing(2);
    let snap = state.snapshot();
    if let Some(convs) = store.conversations.value() {
        let mut ordered: Vec<&ConversationSummary> = convs.iter().collect();
        // Pinned first, in pin order; the rest as the engine sorts them (newest first).
        ordered.sort_by_key(|c| snap.and_then(|s| s.pinned.iter().position(|p| *p == conv_key(c))).unwrap_or(usize::MAX));
        for c in ordered {
            list = list.push(conversation_row(state, around, kit, c));
        }
        if convs.is_empty() {
            list = list.push(container(label("No conversations yet. Add a contact to start one.", Scale::Sm).tone(Tone::Muted)).padding(S2));
        }
    }
    column![header, scroll(list.padding(S2)).height(Length::Fill)].into()
}

/// The second line of a direct row for the presence states that have one worth saying (`PRESENCE_TEXT`).
fn presence_line(p: Presence) -> Option<&'static str> {
    match p {
        Presence::Idle => Some("Idle"),
        Presence::Dnd => Some("Do Not Disturb"),
        _ => None,
    }
}

/// The unread mark on a row's left edge (`UnreadDot`): 4 by 8, 8 px outside the row.
fn unread_dot<'a>() -> Element<'a, Msg> {
    unread_mark(8.0)
}

fn conversation_row<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, c: &'a ConversationSummary) -> Element<'a, Msg> {
    let key = conv_key(c);
    let route = conv_route(c);
    let selected = around.store.route == route;
    let muted = around.alerts.is_muted(&key);
    let pinned = state.snapshot().is_some_and(|s| s.pinned(&key));
    let name = shown_name(c);
    let group = c.kind == "group";
    let presence = if group { None } else { Some(c.status.unwrap_or(Presence::Offline)) };
    let avatar: Element<'a, Msg> = if group { group_avatar(state, c, false) } else { Avatar::new(&c.peer, name).picture(picture(state, c.avatar.as_deref())).decoration(state.images.decoration_of(&c.peer, AvatarSize::Md)).size(AvatarSize::Md).presence(presence).into() };
    let unread = c.unread > 0 && !selected;
    let strong = unread || selected;
    let live = c.live_call.as_ref();
    let sub: Option<String> = match live {
        Some(call) if call.scope == Some("dm") => Some("In a call with you".into()),
        Some(call) => Some(live_call_line(call.participants.len(), false)),
        None if group => Some(format!("{} {}", c.members.len(), if c.members.len() == 1 { "member" } else { "members" })),
        None => presence.and_then(presence_line).map(str::to_string).or_else(|| (!c.last_text.is_empty()).then(|| dissent_ui_model::markdown::markdown_plain(&c.last_text).lines().next().unwrap_or_default().to_string())),
    };
    // Room for the text: the sidebar less its padding, the avatar and the gaps, and any marks on the right.
    let marks = [pinned, muted, c.mentions > 0 || (c.unread > 0 && !muted)].iter().filter(|m| **m).count() as f32;
    let room = SIDEBAR_W - S2 * 4.0 - 32.0 - S3 - marks * 24.0;
    let title = one_line(name, Scale::Body, room).weight(if unread { Weight::Semibold } else { Weight::Medium }).line_height(lh(20.0)).tone(if strong { Tone::Strong } else { Tone::Muted });
    let mut lines = column![title];
    if let Some(s) = sub {
        let line = one_line(&s, Scale::Meta, room).line_height(lh(16.0));
        lines = lines.push(line.tone(if live.is_some() { Tone::Success } else { Tone::Muted }));
    }
    let mut r = ListRow::new(avatar, lines.width(Length::Fill), ButtonKind::Row { selected }).height(ROW_DM).on_press(Msg::Navigate(route));
    if c.mentions > 0 && !selected {
        r = r.trail(count_pill(c.mentions, Pill::Count));
    } else if c.unread > 0 && !selected && !muted {
        r = r.trail(count_pill(c.unread, Pill::Accent));
    }
    if pinned {
        r = r.trail(kit.icons.themed(Icon::Pin, ICON_SM, |p| p.muted));
    }
    if muted {
        r = r.trail(kit.icons.themed(Icon::BellOff, ICON_SM, |p| p.muted));
    }
    let b = r.into_button();
    let for_ = MenuFor::Conversation(key.clone());
    let el = menu::context(b, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Conversation(key.clone()), at), Msg::Menu);
    if unread {
        stack_dot(el, ROW_DM)
    } else {
        el
    }
}

/// `row_el` with the unread mark 8 px outside its left edge, drawn over the list's padding.
fn stack_dot<'a>(row_el: Element<'a, Msg>, h: f32) -> Element<'a, Msg> {
    let dot = container(unread_dot()).height(h).align_y(Alignment::Center);
    iced::widget::stack![row_el, iced::widget::pin(dot).x(-S2)].into()
}

fn server_sidebar<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, view: &'a CommunityView, channel: Option<&str>) -> Element<'a, Msg> {
    let cid = view.id.clone();
    let y = state.sidebar_y(&cid);
    // An animated banner shows its still frame, since the native app draws no GIF motion.
    let picture_path = view.banner_poster.as_deref().or(view.banner.as_deref());
    let banner = (picture_path.is_some() || view.banner_preset.is_some()).then(|| ServerBanner {
        picture: picture_path.and_then(|p| state.images.get(ImageKind::Picture, std::path::Path::new(p))),
        preset: view.banner_preset,
        community: view.id.as_str(),
    });
    let on_banner = banner_behind(banner.is_some(), y);
    let (name_tone, chevron): (Tone, fn(&Palette) -> iced::Color) = if on_banner { (Tone::Of(|p| p.on_accent), |p| p.on_accent) } else { (Tone::Strong, |p| p.muted) };
    let title = row![
        one_line(view.name.as_str(), Scale::Body, SIDEBAR_W - S2 * 4.0 - ICON_SM - S2).weight(Weight::Semibold).tone(name_tone).width(Length::Fill),
        kit.icons.themed(Icon::ChevronDown, ICON_SM, chevron)
    ]
    .spacing(S2)
    .align_y(Alignment::Center);
    let kind = if on_banner { ButtonKind::ShadeGhost } else { ButtonKind::Row { selected: false } };
    let head = button_with(row_content(title, 40.0), kind)
        .width(Length::Fill)
        .height(40)
        .padding([0.0, S2])
        .on_press(Msg::OpenMenu(MenuFor::Header(cid.clone()), iced::Vector::ZERO));
    let head = menu::dropdown(tip(head, "Server options", TipPosition::Bottom), state.menu_for(&MenuFor::Header(cid.clone())), &kit.icons, Placement::Side { side: crate::ui::Side::Below, align: crate::ui::Align::Center, gap: 4.0 }, Msg::Menu);

    let invite = nav_row(kit, Icon::UserPlus, "Invite people", false, Msg::Act(Act::Ask(Ask::Invite(cid.clone()))));
    let files = nav_row(kit, Icon::FolderOpen, "Files", false, Msg::Act(Act::Ask(Ask::Files(cid.clone()))));
    let transfers = transfers_row(kit, around.transfers);
    let tree = channel_tree(state, around, kit, view, channel);
    let list_for = MenuFor::ChannelList(cid.clone());
    let c2 = cid.clone();
    let body = menu::context(
        container(column![invite, files, transfers, container(separator()).padding([S2, 0.0]), tree].spacing(2).padding(S2)).width(Length::Fill),
        state.menu_for(&list_for),
        &kit.icons,
        move |at| Msg::OpenMenu(MenuFor::ChannelList(c2.clone()), at),
        Msg::Menu,
    );
    let c3 = cid.clone();
    let list = scroll(body).height(Length::Fill).on_scroll(move |v| Msg::SidebarScrolled(c3.clone(), v.absolute_offset().y));
    column![server_top::server_top(banner, head, y), list].into()
}

fn channel_tree<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, view: &'a CommunityView, selected: Option<&str>) -> Element<'a, Msg> {
    let snap = state.snapshot();
    let hide_muted = snap.is_some_and(|s| s.prefs(&view.id).hide_muted_channels);
    let mut col = Column::new().spacing(2);
    if view.channels.is_empty() {
        return container(label("No channels yet.", Scale::Sm).tone(Tone::Muted)).padding(S2).into();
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
        col.push(channel_row(state, around, kit, view, ch, selected == Some(ch.id.as_str()), unread, muted))
    };
    let mut first = true;
    for e in &entries {
        match e {
            LayoutEntry::Channel(id) => col = push_channel(col, id),
            LayoutEntry::Category(cat) => {
                let collapsed = around.alerts.is_collapsed(&view.id, &cat.id) || cat.collapsed;
                if !first {
                    col = col.push(Space::new().height(S2 - 2.0));
                }
                col = col.push(category_row(state, kit, view, &cat.id, &cat.name, collapsed));
                for id in &cat.channels {
                    // A collapsed category still shows its open channel.
                    if !collapsed || selected == Some(id.as_str()) {
                        col = push_channel(col, id);
                    }
                }
            }
        }
        first = false;
    }
    col.into()
}

/// A category's header: 32 px, a 12 px chevron and the name in small caps, and "+" for those who may add channels.
fn category_row<'a>(state: &'a State, kit: &'a Kit, view: &'a CommunityView, id: &str, name: &str, collapsed: bool) -> Element<'a, Msg> {
    let action = view.can_manage_channels.then(|| {
        let voice = id == channel_layout::VIRTUAL_VOICE;
        let category = (!channel_layout::is_local(id)).then(|| id.to_string());
        let add = icon_button(&kit.icons, Icon::Plus, Some(Msg::Act(Act::Ask(Ask::CreateChannel { community: view.id.clone(), voice, category }))), ButtonKind::Ghost);
        tip(add, "Create Channel", TipPosition::Top)
    });
    let r = collapsible_header(&kit.icons, name, collapsed, Msg::ToggleCategory { community: view.id.clone(), category: id.to_string(), collapsed: !collapsed }, action);
    let for_ = MenuFor::Category(view.id.clone(), id.to_string());
    let (c, k) = (view.id.clone(), id.to_string());
    menu::context(r, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Category(c.clone(), k.clone()), at), Msg::Menu)
}

fn people_msg(m: people::Msg) -> Msg {
    Msg::Out(super::shell::Out::People(m))
}

/// A voice participant's row with the profile card beside it while it is open on them (`profile-card.tsx`, opened
/// from the row as the member list does). The card is the people area's, drawn here; its messages go there.
fn voice_card<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, row: Element<'a, Msg>, user: &'a str, community: &'a str) -> Element<'a, Msg> {
    let open = around.people.card.as_ref().is_some_and(|c| c.voice && c.user == user && c.community.as_deref() == Some(community));
    if !open {
        return row;
    }
    let look = people::Look {
        kit,
        images: &state.images,
        conversations: around.store.conversations.value().map_or(&[][..], |l| &l[..]),
        communities: around.store.communities.value().map_or(&[][..], |l| &l[..]),
        community: around.store.community(),
        me: around.store.me.value().map(|m| m.root_id.as_str()),
    };
    let card = people::profile_card(around.people, look, user, Some(community)).map(people_msg);
    crate::ui::anchored::Anchored::new(row)
        .panel(Some(card))
        .placement(Placement::Side { side: crate::ui::Side::Right, align: crate::ui::Align::Start, gap: S4 })
        .on_dismiss(people_msg(people::Msg::ShowCard(None)))
        .on_key(|key, _| matches!(key, iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)).then_some(people_msg(people::Msg::ShowCard(None))))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn channel_row<'a>(
    state: &'a State,
    around: Around<'a>,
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
    let name = label(ch.name.as_str(), Scale::Ui)
        .weight(if unread { Weight::Semibold } else { Weight::Medium })
        .wrapping(Wrapping::None)
        .tone(if strong { Tone::Strong } else { Tone::Muted })
        .width(Length::Fill);
    let mut r = ListRow::new(kit.icons.themed(icon, ICON, |p| p.muted), name, ButtonKind::Row { selected }).gap(S2).height(ROW_CHANNEL);
    if muted {
        r = r.trail(kit.icons.themed(Icon::BellOff, ICON_SM, |p| p.muted));
    }
    if ch.mentions > 0 && !muted {
        r = r.trail(count_pill(ch.mentions, Pill::Count));
    }
    let on = if ch.voice {
        Msg::Act(Act::Ask(Ask::JoinVoice { community: view.id.clone(), channel: ch.id.clone() }))
    } else {
        Msg::Navigate(Route::Server { community: view.id.clone(), channel: Some(ch.id.clone()) })
    };
    let b = r.on_press(on).into_button();
    let for_ = MenuFor::Channel(view.id.clone(), ch.id.clone());
    let (c, k) = (view.id.clone(), ch.id.clone());
    let row_el = menu::context(b, state.menu_for(&for_), &kit.icons, move |at| Msg::OpenMenu(MenuFor::Channel(c.clone(), k.clone()), at), Msg::Menu);
    let row_el = if unread && !selected { stack_dot(row_el, ROW_CHANNEL) } else { row_el };
    if !ch.voice {
        return row_el;
    }
    // Who is in the voice channel: 30 px rows, 22 px avatars, indented 36 px.
    let people = view.voice_channels.iter().find(|v| v.id == ch.id).map_or(&[][..], |v| &v.participants[..]);
    let mut col = column![row_el].spacing(2);
    for p in people {
        let picture_path = view.members.iter().find(|m| m.root_id == p.root_id).and_then(|m| m.avatar.as_deref());
        let face = Avatar::new(&p.root_id, &p.display_name).picture(picture(state, picture_path)).decoration(state.images.decoration_of(&p.root_id, AvatarSize::Sm)).size(AvatarSize::Sm).speaking(p.speaking);
        let name = label(p.display_name.as_str(), Scale::Sm).weight(Weight::Medium).wrapping(Wrapping::None).width(Length::Fill);
        let mut r = ListRow::new(face, name, ButtonKind::Row { selected: false })
            .gap(S2)
            .height(30.0)
            .padding(Padding { top: 0.0, right: S2, bottom: 0.0, left: 36.0 })
            .on_press(people_msg(people::Msg::ShowCard(Some(people::Card::voice(p.root_id.clone(), view.id.clone())))));
        if p.muted {
            r = r.trail(kit.icons.themed(Icon::MicOff, 14.0, |p| p.faint));
        }
        if p.deafened {
            r = r.trail(kit.icons.themed(Icon::Headphones, 14.0, |p| p.danger_text));
        }
        let row_btn = r.into_button();
        col = col.push(voice_card(state, around, kit, row_btn.into(), &p.root_id, &view.id));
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

/// Your profile as a card above the panel (`ProfileMenu`): the banner, the avatar over its edge, your name and tag,
/// then Edit Profile and your status on the grouped panel. The column's rows line up with the menu's entries (the
/// header slot, Edit Profile, status), so the status choices open beside the status row.
fn status_card<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, m: &'a crate::ui::Menu<Act>, presence: Presence, name: &'a str) -> Element<'a, Msg> {
    use crate::areas::people::look::{banner, card_style, Ink, ProfileLook};
    let me = around.store.me.value();
    let root = me.map_or("", |m| m.root_id.as_str());
    let look = me.map(|m| ProfileLook::of_me(m)).unwrap_or(ProfileLook { seed: root, ..ProfileLook::default() });
    let p = *kit.palette();
    let colors = look.colors();
    let ink = Ink::new(&p, colors);
    let pic = Avatar::new(root, name).picture(picture(state, me.and_then(|m| m.avatar.as_deref()))).decoration(state.images.decoration_of(root, AvatarSize::Xl)).size(AvatarSize::Xl).presence(Some(presence)).ring(ink.ring);
    let ringed = surface(pic, Surface::PatchColor(ink.ring, 46.0)).padding(6);
    let tag = me.map(|m| format!("{}·{}", m.display_name, crate::areas::people::rows::short_tag(&m.root_id))).unwrap_or_default();
    let who = column![
        label(name, Scale::Head).weight(Weight::Bold).line_height(lh(24.0)).color(ink.strong),
        label(tag, Scale::Sm).weight(Weight::Mono).line_height(lh(20.0)).color(ink.muted),
    ]
    .spacing(2)
    .padding(iced::Padding { top: S2, left: S3, right: S3, bottom: S3 });
    // The avatar overlaps the banner by 40 px: `-mt-10` on an 88 px picture with its 6 px ring.
    let top = iced::widget::stack![
        column![banner(&state.images, &look, 105.0), Space::new().height(92.0 - 40.0 - 6.0), who],
        iced::widget::pin(ringed).x(S3 - 6.0).y(105.0 - 40.0 - 6.0),
    ];
    let mut rows = menu::rows(m, 0, &kit.icons, Msg::Menu).into_iter();
    let _slot = rows.next();
    let grouped = |row: Element<'a, Msg>, first: bool| -> Element<'a, Msg> {
        let (t, b) = if first { (R2, 0.0) } else { (0.0, R2) };
        let inner = surface(row, Surface::PatchCorners(ink.panel, iced::border::Radius { top_left: t, top_right: t, bottom_left: b, bottom_right: b }))
            .padding(iced::Padding { top: if first { 4.0 } else { 0.0 }, bottom: if first { 0.0 } else { 4.0 }, left: 4.0, right: 4.0 });
        container(inner).padding(iced::Padding { left: S3, right: S3, bottom: if first { 0.0 } else { S3 }, top: 0.0 }).into()
    };
    let mut col = column![top];
    if let Some(edit) = rows.next() {
        col = col.push(grouped(edit, true));
    }
    if let Some(status) = rows.next() {
        col = col.push(grouped(status, false));
    }
    let menu_style = style::container::menu(&crate::ui::palette::theme(p.mode));
    let look_style = match colors {
        Some(_) => card_style(&p, colors, menu_style.shadow),
        None => menu_style,
    };
    surface(col, Surface::Fixed(look_style)).width(300).clip(true).into()
}

/// Room for your name on the user panel: its 306 px less the padding, the avatar and the controls.
pub const PANEL_NAME_W: f32 = 100.0;

/// A split button on the user panel: the control (32 px, 20 px icon) flush with its 16 px options chevron.
fn split_button<'a>(state: &'a State, kit: &'a Kit, icon: Icon, label: &'a str, on: Option<Msg>, pressed: bool, input: bool) -> Element<'a, Msg> {
    let options = if input { "Microphone options" } else { "Output options" };
    let main = split_main(&kit.icons, icon, pressed, on);
    let chevron = split_options(&kit.icons, Msg::DeviceMenu(input));
    let for_ = if input { MenuFor::Mic } else { MenuFor::Output };
    let chevron: Element<'a, Msg> = match (state.menu_for(&for_), &state.voice) {
        (Some(m), Some(v)) => {
            let mut panels = menu::panels(m, &kit.icons, Msg::Menu);
            panels[0].0 = device_panel(kit, m, if input { v.settings.input_volume } else { v.settings.output_volume }, input);
            crate::ui::anchored::Anchored::new(tip(chevron, options, TipPosition::Top))
                .panels(panels)
                .placement(Placement::Side { side: crate::ui::Side::Above, align: crate::ui::Align::Start, gap: 6.0 })
                .on_dismiss(Msg::Menu(MenuMsg::Dismiss))
                .on_key(|key, modifiers| crate::ui::organisms::menu::Nav::from_key(key, modifiers).map(|n| Msg::Menu(MenuMsg::Key(n))))
                .into()
        }
        _ => tip(chevron, options, TipPosition::Top),
    };
    join_split(tip(main, label, TipPosition::Top), chevron)
}

/// A device menu's panel (`voice-menus.tsx`): its rows, with the volume slider (`SliderRow` in `menu-items.tsx`: the
/// label and the percentage over a 0 to 200 range) in the empty header slot.
fn device_panel<'a>(kit: &'a Kit, m: &'a crate::ui::Menu<Act>, volume: u32, input: bool) -> Element<'a, Msg> {
    let name = if input { "Input Volume" } else { "Output Volume" };
    let rows = menu::rows(m, 0, &kit.icons, Msg::Menu).into_iter().zip(m.level(0)).map(|(row, entry)| match entry {
        crate::ui::Entry::Header(h) if h.is_empty() => column![
            container(row![label(name, Scale::Ui).weight(Weight::Medium).width(Length::Fill), label(format!("{volume}%"), Scale::Meta).weight(Weight::Mono).tone(Tone::Muted)].align_y(Alignment::End))
                .padding(iced::Padding { top: 6.0, left: S2, right: S2, bottom: 0.0 }),
            container(
                kit_slider(0..=dissent_app::voice_settings::MAX_VOLUME, volume, move |v| Msg::Volume(input, v)).on_release(Msg::VolumeDone).width(Length::Fill)
            )
            .padding(iced::Padding { top: 4.0, left: S2, right: S2, bottom: S2 }),
        ]
        .into(),
        _ => row,
    });
    surface(column(rows), Surface::Menu).width(crate::ui::tokens::MENU_W).padding(crate::ui::tokens::MENU_PAD).into()
}

/// The user panel (`user-bar.tsx`): a rounded card with the voice strip while in a call, then your avatar, name and
/// status, the mic and headphone split buttons and settings. `strip` draws the shell's own "Voice connected" line; off
/// when the calls area draws its call bar, which `bar` carries instead.
pub fn user_panel<'a, M: 'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, strip: bool, bar: Option<Element<'a, M>>, wrap: fn(Msg) -> M) -> Element<'a, M> {
    let snap = state.snapshot();
    let call = snap.and_then(|s| s.call.as_ref());
    let status = snap.and_then(|s| s.status).map_or(Status::Online, |(s, _)| s);
    let mut col: Column<'a, M> = Column::new();
    if let Some(bar) = bar {
        col = col.push(bar).push(separator());
    } else if let Some(c) = call.filter(|_| strip) {
        let place = match (&c.channel_name, &c.community_name) {
            (Some(ch), Some(server)) => format!("#{ch} · {server}"),
            (Some(ch), None) => ch.clone(),
            _ => "Call".to_string(),
        };
        let disconnect = IconButton::new(&kit.icons, Icon::PhoneOff, ButtonKind::Icon).glyph(&kit.icons, Icon::PhoneOff, ICON, |p| p.danger_text).on_press(Msg::Disconnect);
        let strip: Element<'a, Msg> = row![
            column![
                label("Voice connected", Scale::Sm).weight(Weight::Semibold).tone(Tone::Success),
                one_line(&place, Scale::Meta, 220.0).tone(Tone::Muted)
            ]
            .width(Length::Fill),
            tip(disconnect, "Disconnect", TipPosition::Top),
        ]
        .spacing(S2)
        .align_y(Alignment::Center)
        .height(60)
        .padding(iced::Padding { left: S4, right: S2, ..iced::Padding::ZERO })
        .into();
        col = col.push(strip.map(wrap)).push(separator());
    }
    let me = around.store.me.value();
    let (root, name): (&str, &str) = me.map_or(("", ""), |m| (m.root_id.as_str(), m.display_name.as_str()));
    let shown = if name.is_empty() { "Set a display name" } else { name };
    let avatar = Avatar::new(root, shown).picture(picture(state, me.and_then(|m| m.avatar.as_deref()))).decoration(state.images.decoration_of(root, AvatarSize::Md)).size(AvatarSize::Md).presence(Some(presence_of(status))).ring(kit.palette().panel);
    let line = if call.is_some() { "In a call" } else { status_word(status) };
    let who = button_with(
        container(
            row![
                avatar,
                column![
                    one_line(shown, Scale::Body, PANEL_NAME_W).weight(Weight::Semibold).line_height(lh(19.0)).tone(Tone::Strong),
                    one_line(line, Scale::Meta, PANEL_NAME_W).line_height(lh(16.0)).tone(Tone::Muted)
                ]
            ]
            .spacing(S2)
            .align_y(Alignment::Center),
        )
        .height(44)
        .align_y(Alignment::Center)
        .clip(true),
        ButtonKind::Row { selected: false },
    )
    .width(Length::Fill)
    .height(44)
    .padding([0.0, 6.0])
    .on_press(Msg::OpenMenu(MenuFor::Status, iced::Vector::ZERO));
    let who: Element<'a, Msg> = match state.menu_for(&MenuFor::Status) {
        Some(m) => {
            let mut panels = menu::panels(m, &kit.icons, Msg::Menu);
            panels[0].0 = status_card(state, around, kit, m, presence_of(status), shown);
            crate::ui::anchored::Anchored::new(who)
                .panels(panels)
                .placement(Placement::Side { side: crate::ui::Side::Above, align: crate::ui::Align::Start, gap: 14.0 })
                .on_dismiss(Msg::Menu(MenuMsg::Dismiss))
                .on_key(|key, modifiers| crate::ui::organisms::menu::Nav::from_key(key, modifiers).map(|n| Msg::Menu(MenuMsg::Key(n))))
                .into()
        }
        None => who.into(),
    };
    let (mic_icon, mic_label) = match call {
        Some(c) if c.muted => (Icon::MicOff, "Unmute"),
        _ => (Icon::Mic, "Mute"),
    };
    let deaf_label = match call {
        Some(c) if c.deafened => "Undeafen",
        _ => "Deafen",
    };
    let has_call = call.is_some();
    let settings = IconButton::new(&kit.icons, Icon::Settings, ButtonKind::Icon).glyph(&kit.icons, Icon::Settings, ICON, |p| p.text).on_press(Msg::Act(Act::Ask(Ask::UserSettings)));
    let controls: Element<'a, Msg> = row![
        who,
        split_button(state, kit, mic_icon, mic_label, has_call.then_some(Msg::ToggleMute), call.is_some_and(|c| c.muted), true),
        split_button(state, kit, Icon::Headphones, deaf_label, has_call.then_some(Msg::ToggleDeafen), call.is_some_and(|c| c.deafened), false),
        tip(settings, "User Settings", TipPosition::Top),
    ]
    .spacing(S1)
    .align_y(Alignment::Center)
    .height(58)
    .padding(iced::Padding { left: 10.0, right: S2, ..iced::Padding::ZERO })
    .into();
    col = col.push(controls.map(wrap));
    surface(col, Surface::Raised).width(Length::Fill).padding(1).into()
}
