//! The shell's pieces: the server rail, the Home and server sidebars, the channel tree and the user panel.

use dissent_core::{CommunitySummary, CommunityView, ConversationSummary, Presence, Status};
use dissent_ui_model::channel_layout::{self, Entry as LayoutEntry};
use dissent_ui_model::people::{count_label, live_call_line};
use dissent_ui_model::unread::channel_key;
use iced::widget::{button, column, container, mouse_area, row, text, Column, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};

use super::shell::{conv_key, now_ms, open_view, Act, Around, Ask, MenuFor, Msg, State};
use crate::areas::people;
use crate::store::Route;
use crate::ui::avatar::{hue_color, hue_of, initials};
use crate::ui::popover::{tip, TipPosition};
use crate::ui::tokens::*;
use crate::ui::{fonts, menu, pill, scroll, separator, style, Avatar, AvatarSize, Icon, ImageKind, Kit, MenuMsg, Palette, Pill, Placement};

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

// ---------------------------------------------------------------------------------------------------------------
// Rail

/// The Dissent owl (`components/owl-mark.tsx`), drawn in the colour it is tinted with; the eyes and beak are cut out.
const OWL_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="140 242 973 784" fill="currentColor"><path fill-rule="evenodd" d="M626 392C560 340 470 305 380 305C300 305 255 280 230 242C218 300 225 360 248 395L203 393C212 420 225 448 240 468C180 530 140 620 140 697L170 688C156 720 156 760 158 780C160 925 380 1030 626 1026C872 1026 1092 925 1095 780C1097 760 1097 720 1085 688L1113 697C1113 620 1072 530 1014 468C1027 448 1040 420 1050 393L1005 395C1028 360 1035 300 1025 243C1000 280 950 305 870 305C780 305 690 340 626 392ZM314 657A116 116 0 1 0 546 657A116 116 0 1 0 314 657ZM708 657A116 116 0 1 0 940 657A116 116 0 1 0 708 657ZM552 754L698 754L624 878Z"/></svg>"#;

/// The owl's handle, parsed once.
static OWL: std::sync::LazyLock<iced::widget::svg::Handle> = std::sync::LazyLock::new(|| iced::widget::svg::Handle::from_memory(OWL_SVG));

/// The owl mark at `size` px, tinted by `color` from the palette.
pub fn owl<'a>(size: f32, color: impl Fn(&Palette) -> Color + 'a) -> iced::widget::Svg<'a, Theme> {
    iced::widget::svg(OWL.clone()).width(size).height(size).style(move |t, _| iced::widget::svg::Style { color: Some(color(Palette::of(t))) })
}

/// `--rail-gap`: the space between rail items.
const RAIL_GAP: f32 = 8.0;
/// The rail's tiles: `rounded-2xl`, selected or not.
const TILE_R: f32 = 16.0;
/// The rail's bottom padding, which keeps the last item clear of the floating user panel (`pb-[82px]`).
const RAIL_BOTTOM: f32 = 82.0;

pub fn rail<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let store = around.store;
    let open = store.open_community();
    let home_route = !matches!(store.route, Route::Server { .. });
    let convs = store.conversations.value().map_or(&[][..], |l| &l[..]);
    let open_conv = super::shell::route_key(&store.route);
    // Unread conversations make the Home badge; the number is how many there are.
    let dm_unread = convs.iter().filter(|c| c.unread > 0 && !around.alerts.is_muted(&conv_key(c))).count() as u32;

    let home = button(
        container(owl(ICON_LG, move |p| if home_route { p.on_accent } else { p.brand }))
            .center(RAIL_ITEM)
            .style(move |t| tile_style(Palette::of(t), if home_route { Palette::of(t).accent } else { Palette::of(t).chat })),
    )
    .padding(0)
    .style(|_, _| button::Style::default())
    .on_press(Msg::Navigate(Route::Home));
    let home = rail_item(tip(home, "Direct Messages", TipPosition::Right), home_route, false, (dm_unread > 0).then(|| count_label(dm_unread)));
    let mut list = Column::new().spacing(RAIL_GAP - (RAIL_SLOT - RAIL_ITEM)).align_x(Alignment::Center).push(home);

    // Conversations with unread messages, under Home: five, then "+N". The open one never shows here.
    let unread: Vec<&ConversationSummary> =
        convs.iter().filter(|c| c.unread > 0 && !around.alerts.is_muted(&conv_key(c)) && open_conv.as_deref() != Some(conv_key(c).as_str())).collect();
    for c in unread.iter().take(UNREAD_DMS_SHOWN) {
        let name = shown_name(c);
        let face: Element<'a, Msg> = if c.kind == "group" { group_avatar(state, c, true) } else { Avatar::new(&c.peer, name).picture(picture(state, c.avatar.as_deref())).size(AvatarSize::Lg).into() };
        let b = button(container(face).center(RAIL_ITEM)).padding(0).style(|_, _| button::Style::default()).on_press(Msg::Navigate(conv_route(c)));
        list = list.push(rail_item(tip(b, name, TipPosition::Right), false, false, Some(count_label(c.unread))));
    }
    if unread.len() > UNREAD_DMS_SHOWN {
        let more = button(container(text(format!("+{}", unread.len() - UNREAD_DMS_SHOWN)).size(FS_UI).font(fonts::BOLD)).center(RAIL_ITEM))
            .padding(0)
            .style(|t, s| {
                let p = Palette::of(t);
                let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(Background::Color(if hovered { p.accent } else { p.chat })),
                    text_color: if hovered { p.on_accent } else { p.text_strong },
                    border: iced::border::rounded(RAIL_ITEM / 2.0),
                    ..button::Style::default()
                }
            })
            .on_press(Msg::Navigate(Route::Home));
        list = list.push(rail_item(tip(more, "More unread conversations", TipPosition::Right), false, false, None));
    }
    let line = container(Space::new()).width(32).height(2).style(|t: &Theme| container::Style {
        background: Some(Background::Color(Palette::of(t).chat)),
        border: iced::border::rounded(1),
        ..container::Style::default()
    });
    list = list.push(container(line).padding(iced::Padding { bottom: RAIL_SLOT - RAIL_ITEM, ..iced::Padding::ZERO }));

    let snap = state.snapshot();
    let now = now_ms();
    if let Some(servers) = store.communities.value() {
        for c in servers.iter() {
            let selected = open == Some(c.id.as_str());
            let muted = snap.is_some_and(|s| s.server_muted(&c.id, now));
            let unread = !muted && snap.is_some_and(|s| s.server_unread(&c.id));
            let dragging = state.drag.as_ref().is_some_and(|d| d.over == c.id && d.id != c.id);
            let mentions = (c.mentions > 0).then(|| count_label(c.mentions));
            list = list.push(rail_item(server_tile(state, kit, c, dragging), selected, unread, mentions));
        }
    }
    let add = button(container(kit.icons.themed(Icon::Plus, ICON_LG, |p| p.accent_text)).center(RAIL_ITEM))
        .padding(0)
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style { background: Some(Background::Color(if hovered { p.accent } else { p.chat })), border: iced::border::rounded(TILE_R), ..button::Style::default() }
        })
        .on_press(Msg::Act(Act::Ask(Ask::AddServer)));
    list = list.push(rail_item(tip(add, "Add a Server", TipPosition::Right), false, false, None));

    container(scroll(list.padding(iced::Padding { top: S1, bottom: RAIL_BOTTOM, ..iced::Padding::ZERO })).height(Length::Fill))
        .width(RAIL_W)
        .height(Length::Fill)
        .style(surface(|p| p.rail))
        .into()
}

/// How many unread conversations the rail shows before "+N".
const UNREAD_DMS_SHOWN: usize = 5;

fn tile_style(p: &Palette, fill: Color) -> container::Style {
    container::Style { background: Some(Background::Color(fill)), border: Border { radius: TILE_R.into(), ..Border::default() }, text_color: Some(p.on_accent), ..container::Style::default() }
}

/// A rail slot's height: the 48 px item and the 4 px its badge hangs below it. The rail's gap is 4 px less to match.
const RAIL_SLOT: f32 = RAIL_ITEM + 4.0;

/// One rail slot, 72 by 48 (`.rail-item`): the tile in the middle, the white pill on the left edge (40 px for the open
/// place, 8 px for unread), and the count badge at the tile's bottom-right corner, ringed in the rail's colour.
fn rail_item<'a>(tile: Element<'a, Msg>, selected: bool, unread: bool, count: Option<String>) -> Element<'a, Msg> {
    let h = if selected { 40.0 } else if unread { 8.0 } else { 0.0 };
    let mut layers: Vec<Element<'a, Msg>> = vec![container(container(tile).center_x(RAIL_W).height(RAIL_ITEM)).height(RAIL_SLOT).into()];
    if h > 0.0 {
        let bar = container(Space::new()).width(4).height(h).style(|t: &Theme| container::Style {
            background: Some(Background::Color(Palette::of(t).text_strong)),
            border: Border { radius: RIGHT_ROUND, ..Border::default() },
            ..container::Style::default()
        });
        layers.push(container(bar).height(RAIL_ITEM).align_y(Alignment::Center).into());
    }
    if let Some(n) = count {
        let badge = container(pill(n, Pill::Accent)).padding(2).style(|t: &Theme| container::Style {
            background: Some(Background::Color(Palette::of(t).rail)),
            border: iced::border::rounded(10),
            ..container::Style::default()
        });
        // `right-2 -bottom-0.5`: 8 px in from the slot's right edge, 2 px below it; the ring adds 2 px each way.
        layers.push(container(badge).width(RAIL_W - 6.0).height(RAIL_SLOT).align_right(Length::Fill).align_bottom(Length::Fill).into());
    }
    iced::widget::Stack::with_children(layers).into()
}

fn server_tile<'a>(state: &'a State, kit: &'a Kit, c: &'a CommunitySummary, drop_here: bool) -> Element<'a, Msg> {
    let hue = hue_color(hue_of(&c.id));
    let initials_face = container(text(initials(&c.name)).font(fonts::SEMIBOLD).size(15).line_height(1.0)).center(RAIL_ITEM).style(move |t| tile_style(Palette::of(t), hue));
    let face: Element<'a, Msg> = match picture(state, c.icon.as_deref()) {
        Some(h) => iced::widget::stack![initials_face, iced::widget::image(h.clone()).width(RAIL_ITEM).height(RAIL_ITEM).content_fit(iced::ContentFit::Cover).border_radius(TILE_R)].into(),
        None => initials_face.into(),
    };
    let face: Element<'a, Msg> = if drop_here {
        container(face).style(|t: &Theme| container::Style { border: Border { color: Palette::of(t).accent, width: 2.0, radius: TILE_R.into() }, ..container::Style::default() }).into()
    } else {
        face
    };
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
    let (box_px, face_px, font, ring) = if large { (48.0, 28.0, 9.0, 2.0) } else { (32.0, 20.0, 7.0, 2.0) };
    let face = |m: &'a dissent_core::ConvMember| -> Element<'a, Msg> {
        let fill = hue_color(hue_of(&m.root_id));
        match picture(state, m.avatar.as_deref()) {
            Some(h) => iced::widget::image(h.clone()).width(face_px).height(face_px).content_fit(iced::ContentFit::Cover).border_radius(face_px / 2.0).into(),
            None => container(text(initials(&m.display_name)).size(font).font(fonts::SEMIBOLD).color(Color::WHITE).line_height(1.0))
                .center(face_px)
                .style(move |_| container::Style { background: Some(Background::Color(fill)), border: iced::border::rounded(face_px / 2.0), ..container::Style::default() })
                .into(),
        }
    };
    // A fixed base, with the faces pinned over it: a layer in a fixed-size stack would be stretched to its size.
    let mut layers: Vec<Element<'a, Msg>> = vec![Space::new().width(box_px).height(box_px).into()];
    let mut members = c.members.iter();
    if let Some(a) = members.next() {
        layers.push(iced::widget::pin(face(a)).into());
    }
    if let Some(b) = members.next() {
        let ringed = container(face(b)).padding(ring).style(move |t: &Theme| {
            let p = Palette::of(t);
            container::Style { background: Some(Background::Color(if large { p.rail } else { p.sidebar })), border: iced::border::rounded(face_px), ..container::Style::default() }
        });
        let at = box_px - face_px - ring;
        layers.push(iced::widget::pin(ringed).x(at).y(at).into());
    }
    iced::widget::Stack::with_children(layers).into()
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

/// The sidebar column (`<aside>` in `sidebar.tsx`): its body, then room for the floating user panel, which the shell
/// draws over the rail and the sidebar (see [`floating_panel`]). The list ends a gap above the panel.
pub fn sidebar_frame<'a, M: 'a>(body: Element<'a, M>, panel_h: f32) -> Element<'a, M> {
    let col = column![container(body).height(Length::Fill), Space::new().height(panel_h + S2 * 2.0)];
    let edge = container(Space::new()).width(1).height(Length::Fill).style(surface(|p| p.divider));
    container(row![edge, col.width(Length::Fill)]).width(SIDEBAR_W).height(Length::Fill).style(surface(|p| p.sidebar)).into()
}

/// The user panel's height: 58 px for the controls row, 60 more with the voice strip, plus its 1 px border.
pub fn panel_height(strip: bool, bar: bool) -> f32 {
    58.0 + 2.0 + if strip || bar { 60.0 } else { 0.0 }
}

/// The user panel floating over the bottom of the rail and the sidebar (`absolute bottom-s-2 left-s-2 w-[306px]`).
pub fn floating_panel<'a, M: 'a>(panel: Element<'a, M>) -> Element<'a, M> {
    column![Space::new().height(Length::Fill), row![Space::new().width(S2), container(panel).width(306)], Space::new().height(S2)].into()
}

/// A line of text that never wraps: cut to about `max` px with "…" (the web UI's `truncate`), and clipped past that.
fn one_line<'a>(s: &str, size: f32, max: f32) -> iced::widget::Text<'a, Theme> {
    text(ellipsize(s, size, max)).size(size).wrapping(text::Wrapping::None)
}

/// `s` shortened with "…" to fit about `max` px at `size` px (Google Sans averages a little over half an em a glyph).
pub fn ellipsize(s: &str, size: f32, max: f32) -> String {
    let per = size * 0.54;
    let fits = (max / per).floor() as usize;
    if s.chars().count() <= fits || fits < 2 {
        return s.to_string();
    }
    let mut out: String = s.chars().take(fits.saturating_sub(1)).collect::<String>().trim_end().to_string();
    out.push('…');
    out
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

/// The quick links (`QuickLink`): 40 px, a 20 px muted icon, the label, and an optional badge on the right.
fn nav_row_with<'a>(kit: &Kit, icon: Icon, label: &'a str, selected: bool, on: Msg, extra: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut content = row![kit.icons.themed(icon, ICON, |p| p.muted), text(label).size(FS_UI).font(fonts::MEDIUM).width(Length::Fill).wrapping(text::Wrapping::None)]
        .spacing(S2)
        .align_y(Alignment::Center);
    if let Some(extra) = extra {
        content = content.push(extra);
    }
    button(row_content(content, QUICK_H)).width(Length::Fill).height(QUICK_H).padding([0.0, S2]).style(style::button::row(selected)).on_press(on).into()
}

/// A quick link's height (`h-10`).
const QUICK_H: f32 = 40.0;

/// The top of the column (`HomeTop`, `ServerTop`): 56 px with a 1 px line under it.
fn column_top<'a>(content: Element<'a, Msg>) -> Element<'a, Msg> {
    column![container(content).height(HEADER_H - 1.0).padding([0.0, S2]).align_y(Alignment::Center), separator()].into()
}

/// A section heading (`SectionHead`): 32 px; the channel sections in small caps, Direct Messages in title case.
fn section_head<'a>(title: String, plain: bool, action: Option<Element<'a, Msg>>) -> Element<'a, Msg> {
    let label: Element<'a, Msg> = if plain {
        text(title).size(FS_SM).style(style::text::muted).width(Length::Fill).into()
    } else {
        text(title.to_uppercase()).size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted).width(Length::Fill).into()
    };
    let mut r = row![label].align_y(Alignment::Center).height(32).padding(iced::Padding { left: S2, ..iced::Padding::ZERO });
    if let Some(a) = action {
        r = r.push(a);
    }
    r.into()
}

/// A 32 px ghost icon button with a 16 px icon (`Button variant="ghost" size="icon"`).
fn ghost_icon<'a>(kit: &Kit, icon: Icon, on: Msg) -> button::Button<'a, Msg> {
    button(container(kit.icons.themed(icon, ICON_SM, |p| p.muted)).center(HIT)).width(HIT).height(HIT).padding(0).style(style::button::ghost).on_press(on)
}

fn count_pill<'a>(n: u32, kind: Pill) -> Element<'a, Msg> {
    pill(count_label(n), kind)
}

fn home_sidebar<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let store = around.store;
    let find = button(container(text("Find or start a conversation").size(FS_SM).font(fonts::MEDIUM).wrapping(text::Wrapping::None)).center(Length::Fill).clip(true))
        .width(Length::Fill)
        .height(40)
        .padding([0.0, S2])
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(p.rail)),
                text_color: if hovered { p.text } else { p.muted },
                border: Border { color: p.border, width: 1.0, radius: R2.into() },
                ..button::Style::default()
            }
        })
        .on_press(Msg::Out(super::shell::Out::People(crate::areas::people::Msg::Switcher(crate::areas::people::switcher::SwitcherMsg::Open))));
    let header = column_top(find.into());
    let incoming = around.people.contacts.value().map_or(0, |c| c.incoming.len()) as u32;
    let friends = nav_row_with(kit, Icon::Users, "Friends", store.route == Route::Home, Msg::Navigate(Route::Home), (incoming > 0).then(|| count_pill(incoming, Pill::Accent)));
    let links = nav_row(kit, Icon::Link, "Invite links", false, Msg::Act(Act::Ask(Ask::InviteLinks)));
    let transfers = transfers_row(kit, around.transfers);
    let saved = nav_row(kit, Icon::Bookmark, "Saved Messages", false, Msg::Act(Act::Ask(Ask::SavedMessages)));

    let plus = ghost_icon(kit, Icon::Plus, Msg::OpenMenu(MenuFor::NewConversation, iced::Vector::ZERO));
    let plus = menu::dropdown(tip(plus, "Create DM", TipPosition::Top), state.menu_for(&MenuFor::NewConversation), &kit.icons, Placement::BELOW, Msg::Menu);
    let heading = section_head("Direct Messages".into(), true, Some(plus));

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
            list = list.push(container(text("No conversations yet. Add a contact to start one.").size(FS_SM).style(style::text::muted)).padding(S2));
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
    container(Space::new()).width(4).height(8).style(|t: &Theme| container::Style {
        background: Some(Background::Color(Palette::of(t).text_strong)),
        border: Border { radius: RIGHT_ROUND, ..Border::default() },
        ..container::Style::default()
    }).into()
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
    let avatar: Element<'a, Msg> = if group { group_avatar(state, c, false) } else { Avatar::new(&c.peer, name).picture(picture(state, c.avatar.as_deref())).size(AvatarSize::Md).presence(presence).into() };
    let unread = c.unread > 0 && !selected;
    let strong = unread || selected;
    let live = c.live_call.as_ref();
    let sub: Option<String> = match live {
        Some(call) if call.scope == Some("dm") => Some("In a call with you".into()),
        Some(call) => Some(live_call_line(call.participants.len(), false)),
        None if group => Some(format!("{} {}", c.members.len(), if c.members.len() == 1 { "member" } else { "members" })),
        None => presence.and_then(presence_line).map(str::to_string).or_else(|| (!c.last_text.is_empty()).then(|| c.last_text.lines().next().unwrap_or_default().to_string())),
    };
    // Room for the text: the sidebar less its padding, the avatar and the gaps, and any marks on the right.
    let marks = [pinned, muted, c.mentions > 0 || (c.unread > 0 && !muted)].iter().filter(|m| **m).count() as f32;
    let room = SIDEBAR_W - S2 * 4.0 - 32.0 - S3 - marks * 24.0;
    let title = one_line(name, FS_BODY, room).font(if unread { fonts::SEMIBOLD } else { fonts::MEDIUM }).line_height(text::LineHeight::Absolute(20.into())).style(if strong { style::text::strong } else { style::text::muted });
    let mut lines = column![title];
    if let Some(s) = sub {
        let line = one_line(&s, FS_META, room).line_height(text::LineHeight::Absolute(16.into()));
        lines = lines.push(if live.is_some() { line.style(style::text::success) } else { line.style(style::text::muted) });
    }
    let mut r = row![avatar, lines.width(Length::Fill)].spacing(S3).align_y(Alignment::Center);
    if c.mentions > 0 && !selected {
        r = r.push(count_pill(c.mentions, Pill::Count));
    } else if c.unread > 0 && !selected && !muted {
        r = r.push(count_pill(c.unread, Pill::Accent));
    }
    if pinned {
        r = r.push(kit.icons.themed(Icon::Pin, ICON_SM, |p| p.muted));
    }
    if muted {
        r = r.push(kit.icons.themed(Icon::BellOff, ICON_SM, |p| p.muted));
    }
    let b = button(row_content(r, ROW_DM)).width(Length::Fill).height(ROW_DM).padding([0.0, S2]).style(style::button::row(selected)).on_press(Msg::Navigate(route));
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
    let head = button(
        row_content(
            row![
                one_line(view.name.as_str(), FS_BODY, SIDEBAR_W - S2 * 4.0 - ICON_SM - S2).font(fonts::SEMIBOLD).style(style::text::strong).width(Length::Fill),
                kit.icons.themed(Icon::ChevronDown, ICON_SM, |p| p.muted)
            ]
            .spacing(S2)
            .align_y(Alignment::Center),
            40.0,
        ),
    )
    .width(Length::Fill)
    .height(40)
    .padding([0.0, S2])
    .style(|t, s| {
        let p = Palette::of(t);
        let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style { background: hovered.then_some(Background::Color(p.hover)), text_color: p.text_strong, border: iced::border::rounded(R2), ..button::Style::default() }
    })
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
    column![column_top(head), scroll(body).height(Length::Fill)].into()
}

fn channel_tree<'a>(state: &'a State, around: Around<'a>, kit: &'a Kit, view: &'a CommunityView, selected: Option<&str>) -> Element<'a, Msg> {
    let snap = state.snapshot();
    let hide_muted = snap.is_some_and(|s| s.prefs(&view.id).hide_muted_channels);
    let mut col = Column::new().spacing(2);
    if view.channels.is_empty() {
        return container(text("No channels yet.").size(FS_SM).style(style::text::muted)).padding(S2).into();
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
    let chevron = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
    let label = row![kit.icons.themed(chevron, 12.0, |p| p.muted), text(name.to_uppercase()).size(FS_META).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None).width(Length::Fill)]
        .spacing(S1)
        .align_y(Alignment::Center);
    let toggle = button(container(label).height(32).align_y(Alignment::Center).clip(true))
        .width(Length::Fill)
        .height(32)
        .padding(iced::Padding { left: 2.0, ..iced::Padding::ZERO })
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style { text_color: if hovered { p.text } else { p.muted }, ..button::Style::default() }
        })
        .on_press(Msg::ToggleCategory { community: view.id.clone(), category: id.to_string(), collapsed: !collapsed });
    let mut r = row![toggle].align_y(Alignment::Center).height(32);
    if view.can_manage_channels {
        let voice = id == channel_layout::VIRTUAL_VOICE;
        let category = (!channel_layout::is_local(id)).then(|| id.to_string());
        let add = ghost_icon(kit, Icon::Plus, Msg::Act(Act::Ask(Ask::CreateChannel { community: view.id.clone(), voice, category })));
        r = r.push(tip(add, "Create Channel", TipPosition::Top));
    }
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
    let mut r = row![
        kit.icons.themed(icon, ICON, |p| p.muted),
        text(ch.name.as_str())
            .size(FS_UI)
            .font(if unread { fonts::SEMIBOLD } else { fonts::MEDIUM })
            .wrapping(text::Wrapping::None)
            .style(if strong { style::text::strong } else { style::text::muted })
            .width(Length::Fill)
    ]
    .spacing(S2)
    .align_y(Alignment::Center);
    if muted {
        r = r.push(kit.icons.themed(Icon::BellOff, ICON_SM, |p| p.muted));
    }
    if ch.mentions > 0 && !muted {
        r = r.push(count_pill(ch.mentions, Pill::Count));
    }
    let on = if ch.voice {
        Msg::Act(Act::Ask(Ask::JoinVoice { community: view.id.clone(), channel: ch.id.clone() }))
    } else {
        Msg::Navigate(Route::Server { community: view.id.clone(), channel: Some(ch.id.clone()) })
    };
    let b = button(row_content(r, ROW_CHANNEL)).width(Length::Fill).height(ROW_CHANNEL).padding([0.0, S2]).style(style::button::row(selected)).on_press(on);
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
        let mut r = row![
            Avatar::new(&p.root_id, &p.display_name).picture(picture(state, picture_path)).size(AvatarSize::Sm).speaking(p.speaking),
            text(p.display_name.as_str()).size(FS_SM).font(fonts::MEDIUM).wrapping(text::Wrapping::None).width(Length::Fill)
        ]
        .spacing(S2)
        .align_y(Alignment::Center);
        if p.muted {
            r = r.push(kit.icons.themed(Icon::MicOff, 14.0, |p| p.faint));
        }
        if p.deafened {
            r = r.push(kit.icons.themed(Icon::Headphones, 14.0, |p| p.danger_text));
        }
        let row_btn = button(container(r).height(30).align_y(Alignment::Center).clip(true))
            .width(Length::Fill)
            .height(30)
            .padding(iced::Padding { top: 0.0, right: S2, bottom: 0.0, left: 36.0 })
            .style(style::button::row(false))
            .on_press(people_msg(people::Msg::ShowCard(Some(people::Card::voice(p.root_id.clone(), view.id.clone())))));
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
    let pic = Avatar::new(root, name).picture(picture(state, me.and_then(|m| m.avatar.as_deref()))).size(AvatarSize::Xl).presence(Some(presence)).ring(ink.ring);
    let ringed = container(pic).padding(6).style(move |_| container::Style { background: Some(Background::Color(ink.ring)), border: iced::border::rounded(46), ..container::Style::default() });
    let tag = me.map(|m| format!("{}·{}", m.display_name, crate::areas::people::rows::short_tag(&m.root_id))).unwrap_or_default();
    let who = column![
        text(name).size(FS_HEAD).font(fonts::BOLD).line_height(text::LineHeight::Absolute(24.into())).color(ink.strong),
        text(tag).size(FS_SM).font(fonts::MONO).line_height(text::LineHeight::Absolute(20.into())).color(ink.muted),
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
        let inner = container(row)
            .padding(iced::Padding { top: if first { 4.0 } else { 0.0 }, bottom: if first { 0.0 } else { 4.0 }, left: 4.0, right: 4.0 })
            .style(move |_| container::Style {
                background: Some(Background::Color(ink.panel)),
                border: Border { radius: iced::border::Radius { top_left: t, top_right: t, bottom_left: b, bottom_right: b }, ..Border::default() },
                ..container::Style::default()
            });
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
    container(col).width(300).clip(true).style(move |_| match colors {
        Some(_) => card_style(&p, colors, menu_style.shadow),
        None => menu_style,
    })
    .into()
}

/// Room for your name on the user panel: its 306 px less the padding, the avatar and the controls.
pub const PANEL_NAME_W: f32 = 100.0;

/// A split button on the user panel: the control (32 px, 20 px icon) flush with its 16 px options chevron.
fn split_button<'a>(state: &'a State, kit: &'a Kit, icon: Icon, label: &'a str, on: Option<Msg>, pressed: bool, input: bool) -> Element<'a, Msg> {
    let options = if input { "Microphone options" } else { "Output options" };
    let enabled = on.is_some();
    // Outside a call the control is disabled, at half strength (`disabled:opacity-50`).
    let main = button(container(kit.icons.themed(icon, ICON, move |p| if pressed { p.text_strong } else if enabled { p.text } else { Color { a: 0.5, ..p.text } })).center(HIT))
        .width(HIT)
        .height(HIT)
        .padding(0)
        .style(move |t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if pressed { Some(Background::Color(p.selected)) } else { hovered.then_some(Background::Color(p.hover)) },
                border: Border { radius: iced::border::Radius { top_left: R2, bottom_left: R2, top_right: 0.0, bottom_right: 0.0 }, ..Border::default() },
                ..button::Style::default()
            }
        })
        .on_press_maybe(on);
    let chevron = button(container(kit.icons.themed(Icon::ChevronDown, 14.0, |p| p.muted)).center_y(HIT).center_x(16))
        .width(16)
        .height(HIT)
        .padding(0)
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: hovered.then_some(Background::Color(p.hover)),
                border: Border { radius: iced::border::Radius { top_left: 0.0, bottom_left: 0.0, top_right: R2, bottom_right: R2 }, ..Border::default() },
                ..button::Style::default()
            }
        })
        .on_press(Msg::DeviceMenu(input));
    let for_ = if input { MenuFor::Mic } else { MenuFor::Output };
    let chevron: Element<'a, Msg> = match (state.menu_for(&for_), &state.voice) {
        (Some(m), Some(v)) => {
            let mut panels = menu::panels(m, &kit.icons, Msg::Menu);
            panels[0].0 = device_panel(kit, m, if input { v.settings.input_volume } else { v.settings.output_volume }, input);
            crate::ui::anchored::Anchored::new(tip(chevron, options, TipPosition::Top))
                .panels(panels)
                .placement(Placement::Side { side: crate::ui::Side::Above, align: crate::ui::Align::Start, gap: 6.0 })
                .on_dismiss(Msg::Menu(MenuMsg::Dismiss))
                .on_key(|key, modifiers| crate::ui::menu::Nav::from_key(key, modifiers).map(|n| Msg::Menu(MenuMsg::Key(n))))
                .into()
        }
        _ => tip(chevron, options, TipPosition::Top),
    };
    row![tip(main, label, TipPosition::Top), chevron].into()
}

/// A device menu's panel (`voice-menus.tsx`): its rows, with the volume slider (`SliderRow` in `menu-items.tsx`: the
/// label and the percentage over a 0 to 200 range) in the empty header slot.
fn device_panel<'a>(kit: &'a Kit, m: &'a crate::ui::Menu<Act>, volume: u32, input: bool) -> Element<'a, Msg> {
    let label = if input { "Input Volume" } else { "Output Volume" };
    let rows = menu::rows(m, 0, &kit.icons, Msg::Menu).into_iter().zip(m.level(0)).map(|(row, entry)| match entry {
        crate::ui::Entry::Header(h) if h.is_empty() => column![
            container(row![text(label).size(FS_UI).font(fonts::MEDIUM).width(Length::Fill), text(format!("{volume}%")).size(FS_META).font(fonts::MONO).style(style::text::muted)].align_y(Alignment::End))
                .padding(iced::Padding { top: 6.0, left: S2, right: S2, bottom: 0.0 }),
            container(
                iced::widget::slider(0..=dissent_app::voice_settings::MAX_VOLUME, volume, move |v| Msg::Volume(input, v))
                    .on_release(Msg::VolumeDone)
                    .style(style::slider::default)
                    .width(Length::Fill)
            )
            .padding(iced::Padding { top: 4.0, left: S2, right: S2, bottom: S2 }),
        ]
        .into(),
        _ => row,
    });
    container(column(rows)).width(crate::ui::tokens::MENU_W).padding(crate::ui::tokens::MENU_PAD).style(style::container::menu).into()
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
        let disconnect = button(container(kit.icons.themed(Icon::PhoneOff, ICON, |p| p.danger_text)).center(HIT)).width(HIT).height(HIT).padding(0).style(style::button::icon).on_press(Msg::Disconnect);
        let strip: Element<'a, Msg> = row![
            column![
                text("Voice connected").size(FS_SM).font(fonts::SEMIBOLD).style(style::text::success),
                one_line(&place, FS_META, 220.0).style(style::text::muted)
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
    let avatar = Avatar::new(root, shown).picture(picture(state, me.and_then(|m| m.avatar.as_deref()))).size(AvatarSize::Md).presence(Some(presence_of(status))).ring(kit.palette().panel);
    let line = if call.is_some() { "In a call" } else { status_word(status) };
    let who = button(
        container(
            row![
                avatar,
                column![
                    one_line(shown, FS_BODY, PANEL_NAME_W).font(fonts::SEMIBOLD).line_height(text::LineHeight::Absolute(19.into())).style(style::text::strong),
                    one_line(line, FS_META, PANEL_NAME_W).line_height(text::LineHeight::Absolute(16.into())).style(style::text::muted)
                ]
            ]
            .spacing(S2)
            .align_y(Alignment::Center),
        )
        .height(44)
        .align_y(Alignment::Center)
        .clip(true),
    )
    .width(Length::Fill)
    .height(44)
    .padding([0.0, 6.0])
    .style(|t, s| {
        let p = Palette::of(t);
        let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style { background: hovered.then_some(Background::Color(p.hover)), text_color: p.text, border: iced::border::rounded(R2), ..button::Style::default() }
    })
    .on_press(Msg::OpenMenu(MenuFor::Status, iced::Vector::ZERO));
    let who: Element<'a, Msg> = match state.menu_for(&MenuFor::Status) {
        Some(m) => {
            let mut panels = menu::panels(m, &kit.icons, Msg::Menu);
            panels[0].0 = status_card(state, around, kit, m, presence_of(status), shown);
            crate::ui::anchored::Anchored::new(who)
                .panels(panels)
                .placement(Placement::Side { side: crate::ui::Side::Above, align: crate::ui::Align::Start, gap: 14.0 })
                .on_dismiss(Msg::Menu(MenuMsg::Dismiss))
                .on_key(|key, modifiers| crate::ui::menu::Nav::from_key(key, modifiers).map(|n| Msg::Menu(MenuMsg::Key(n))))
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
    let settings = button(container(kit.icons.themed(Icon::Settings, ICON, |p| p.text)).center(HIT)).width(HIT).height(HIT).padding(0).style(style::button::icon).on_press(Msg::Act(Act::Ask(Ask::UserSettings)));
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
    container(col)
        .width(Length::Fill)
        .padding(1)
        .style(|t: &Theme| {
            let p = Palette::of(t);
            container::Style {
                background: Some(Background::Color(p.panel)),
                border: Border { color: p.border, width: 1.0, radius: R2.into() },
                shadow: p.shadow[0],
                ..container::Style::default()
            }
        })
        .into()
}
