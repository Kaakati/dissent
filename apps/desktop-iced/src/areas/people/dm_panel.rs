//! The DM profile panel in the right column (`components/dm/dm-panel.tsx`): a 104 px banner with the contact status and
//! More, the 80 px avatar with presence in a 7 px ring (its upper part over the banner), the name and tag, the mutuals
//! line, "Member Since", and View Full Profile. It shows while the chat header's panel toggle is on, with the profile of
//! [`State::panel`].

use dissent_ui_model::people;
use iced::widget::{button, column, container, pin, row, stack, text, Column, Space};
use iced::{border, Alignment, Background, Color, Element, Length};

use super::look::{banner, Ink, ProfileLook};
use super::rows::{avatar, banner_background, short_tag};
use super::{Act, Look, Msg, State};
use crate::ui::{fonts, menu, style, tokens, AvatarSize, Icon, Placement};

/// The banner's height (`h-[104px]`).
const BANNER_H: f32 = 104.0;
/// The avatar's side (`size="xl"`) and the ring around it (`ring-[7px]`).
const AVATAR: f32 = 80.0;
const RING: f32 = 7.0;
/// `-mt-14`: how far the avatar reaches up over the banner.
const OVER: f32 = 56.0;

/// Which list the mutuals line has open under it (`MutualSummary`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mutuals {
    Friends,
    Servers,
}

/// A row of the open list: 32 px, a mark, the name, hover-tinted (`FriendList` / `MutualList`).
fn list_row<'a>(mark: Element<'a, Msg>, name: &'a str, tail: Option<String>, ink: Ink) -> Element<'a, Msg> {
    let mut r = row![mark, text(name).size(tokens::FS_SM).font(fonts::MEDIUM).color(ink.text).wrapping(text::Wrapping::None).width(Length::Fill)].spacing(tokens::S2).align_y(Alignment::Center);
    if let Some(t) = tail {
        r = r.push(text(t).size(tokens::FS_META).font(fonts::MONO).color(ink.muted));
    }
    container(r).height(32).padding([0.0, tokens::S1]).align_y(Alignment::Center).width(Length::Fill).into()
}

/// `ServerMark`: a 24 px rounded square with the server's picture, or its initials on its hue.
fn server_mark<'a>(look: &Look<'a>, id: &'a str, name: &'a str) -> Element<'a, Msg> {
    use crate::ui::avatar::{hue_color, hue_of, initials};
    let icon = look.communities.iter().find(|c| c.id == id).and_then(|c| c.icon.as_deref());
    let pic = icon.and_then(|path| look.images.get(crate::ui::ImageKind::Avatar, std::path::Path::new(path)));
    let face: Element<'a, Msg> = match pic {
        Some(h) => iced::widget::image(h.clone()).width(24).height(24).content_fit(iced::ContentFit::Cover).border_radius(6).into(),
        None => text(initials(name)).size(9).font(fonts::BOLD).color(Color::WHITE).into(),
    };
    let fill = hue_color(hue_of(id));
    container(face).center(24).style(move |_| container::Style { background: Some(Background::Color(fill)), border: border::rounded(6), ..Default::default() }).into()
}

/// A round 32 px button on the banner: white on 50 % black (`BANNER_BUTTON`).
fn banner_button<'a>(content: Element<'a, Msg>, msg: Option<Msg>) -> Element<'a, Msg> {
    let b = button(container(content).center(32)).width(32).height(32).padding(0).on_press_maybe(msg).style(|_, s| {
        let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
        button::Style { background: Some(Background::Color(Color { a: if hover { 0.7 } else { 0.5 }, ..Color::BLACK })), border: border::rounded(16), ..Default::default() }
    });
    b.into()
}

/// The right column with `peer`'s profile panel.
pub fn dm_panel_view<'a>(state: &'a State, look: Look<'a>, peer: &'a str) -> Element<'a, Msg> {
    super::members::right_column(dm_panel(state, look, peer), tokens::RIGHT_W)
}

/// The panel itself, inside the right column's card.
pub fn dm_panel<'a>(state: &'a State, look: Look<'a>, peer: &'a str) -> Element<'a, Msg> {
    let kit = look.kit;
    let p = *kit.palette();
    let Some(view) = state.profile(peer) else {
        let band = container(Space::new()).width(Length::Fill).height(BANNER_H).style(move |_| container::Style { background: Some(banner_background(peer)), ..Default::default() });
        let loading = container(text("Loading profile…").size(tokens::FS_SM).style(style::text::muted)).padding(tokens::S4);
        return column![band, loading].into();
    };
    let shown = ProfileLook::of_user(view);
    let colors = shown.colors();
    let ink = Ink::new(&p, colors);

    // The banner's corner: the contact status (a contact, or a request waiting either way), then More.
    let contacts = state.contacts.value();
    let has = |list: Option<&Vec<dissent_core::ContactEntry>>| list.is_some_and(|l| l.iter().any(|c| c.root_id == peer));
    let status = if has(contacts.map(|c| &c.contacts)) {
        Some(Icon::Check)
    } else if has(contacts.map(|c| &c.outgoing)) || has(contacts.map(|c| &c.incoming)) {
        Some(Icon::Clock)
    } else {
        None
    };
    let mut corner = row![].spacing(tokens::S2);
    if let Some(icon) = status {
        corner = corner.push(banner_button(kit.icons.view(icon, 16.0, ink.strong).into(), None));
    }
    let key = format!("dm-panel:{peer}");
    let mut acts = vec![Act::Profile(peer.to_string()), Act::Verify(peer.to_string()), Act::CopyAddress(peer.to_string())];
    if status == Some(Icon::Check) {
        acts.push(Act::AskRemove { user: peer.to_string(), name: view.display_name.clone() });
    }
    acts.push(Act::AskBlock { user: peer.to_string(), name: view.display_name.clone() });
    let more = banner_button(kit.icons.view(Icon::Ellipsis, 16.0, ink.strong).into(), Some(Msg::OpenMenu(key.clone(), acts, iced::Vector::ZERO)));
    corner = corner.push(menu::dropdown(more, state.menu_for(&key), &kit.icons, Placement::BELOW, Msg::Menu));

    // `ring-panel`: the ring is the panel's colour, or the themed card's.
    let ring = if colors.is_some() { ink.ring } else { p.panel };
    let pic = avatar(look.images, peer, &view.display_name, view.avatar.as_deref(), AvatarSize::Xl, Some(view.status)).ring(ring);
    let ringed = container(pic).padding(RING).style(move |_| container::Style { background: Some(Background::Color(ring)), border: border::rounded(50), ..Default::default() });
    let top = stack![
        column![banner(look.images, &shown, BANNER_H), Space::new().height(AVATAR + RING - OVER)],
        pin(container(corner).align_right(Length::Fill).padding(tokens::S2)).width(Length::Fill),
        pin(ringed).x(tokens::S4 - RING).y(BANNER_H - OVER - RING),
    ];

    let mut body = Column::new().padding(iced::Padding { top: tokens::S3, right: tokens::S4, bottom: tokens::S4, left: tokens::S4 }).height(Length::Fill);
    body = body.push(text(view.display_name.as_str()).size(18).font(fonts::SEMIBOLD).line_height(text::LineHeight::Absolute(24.into())).color(ink.strong));
    body = body.push(
        container(text(format!("{}·{}", view.display_name, short_tag(peer))).size(tokens::FS_SM).font(fonts::MONO).line_height(text::LineHeight::Absolute(20.into())).color(ink.muted))
            .padding(iced::Padding { top: 4.0, ..iced::Padding::ZERO }),
    );
    // `MutualSummary`: one muted line, the friends' faces and count, a dot, and the servers' count. Each count opens
    // its list under the line; a second click closes it.
    let open = state.panel_list;
    let toggle = move |which: Mutuals| Msg::PanelList(if open == Some(which) { None } else { Some(which) });
    let part = |s: String, msg: Option<Msg>| {
        let label = text(s).size(tokens::FS_CAPTION).font(fonts::MEDIUM).wrapping(text::Wrapping::None);
        button(label).padding(0).on_press_maybe(msg).style(move |_, st| button::Style {
            text_color: if matches!(st, button::Status::Hovered) { ink.text } else { ink.muted },
            ..Default::default()
        })
    };
    let mut social = row![].spacing(tokens::S2).align_y(Alignment::Center).height(24);
    if !view.mutual_friends.is_empty() {
        let n = view.mutual_friends.len();
        let faces = iced::widget::Row::with_children(
            view.mutual_friends.iter().take(3).map(|f| avatar(look.images, &f.root_id, &f.display_name, f.avatar.as_deref(), AvatarSize::Xs, None).ring(ring).into()),
        )
        .spacing(-4.0);
        social = social
            .push(row![faces, part(format!("{n} Mutual Friend{}", if n == 1 { "" } else { "s" }), Some(toggle(Mutuals::Friends)))].spacing(6).align_y(Alignment::Center))
            .push(text("•").size(tokens::FS_CAPTION).color(p.faint));
    }
    let servers = view.mutual_communities.len();
    social = social.push(part(format!("{servers} Mutual Server{}", if servers == 1 { "" } else { "s" }), (servers > 0).then(|| toggle(Mutuals::Servers))));
    body = body.push(container(social).padding(iced::Padding { top: tokens::S2, ..iced::Padding::ZERO }));
    match open {
        Some(Mutuals::Friends) if !view.mutual_friends.is_empty() => {
            let rows = view.mutual_friends.iter().map(|f| {
                let face = avatar(look.images, &f.root_id, &f.display_name, f.avatar.as_deref(), AvatarSize::Sm, None).into();
                list_row(face, &f.display_name, Some(format!("·{}", f.suffix)), ink)
            });
            body = body.push(container(Column::with_children(rows).spacing(2)).padding(iced::Padding { top: tokens::S1, ..iced::Padding::ZERO }));
        }
        Some(Mutuals::Servers) if servers > 0 => {
            let rows = view.mutual_communities.iter().map(|c| list_row(server_mark(&look, &c.id, &c.name), &c.name, None, ink));
            body = body.push(container(Column::with_children(rows).spacing(2)).padding(iced::Padding { top: tokens::S1, ..iced::Padding::ZERO }));
        }
        _ => {}
    }
    if let Some(since) = view.contact_since_ms.or(view.first_seen_ms) {
        let line = container(Space::new()).width(Length::Fill).height(1).style(move |_| container::Style { background: Some(Background::Color(p.border)), ..Default::default() });
        body = body
            .push(Space::new().height(tokens::S4))
            .push(line)
            .push(Space::new().height(tokens::S4))
            .push(text("Member Since").size(tokens::FS_META).font(fonts::SEMIBOLD).color(ink.strong))
            .push(container(text(people::long_date(since, &chrono::Local)).size(tokens::FS_UI).color(ink.text)).padding(iced::Padding { top: 4.0, ..iced::Padding::ZERO }));
    }
    body = body.push(Space::new().height(Length::Fill));
    let full = button(container(text("View Full Profile").size(13).font(fonts::MEDIUM)).center_x(Length::Fill).center_y(40))
        .width(Length::Fill)
        .height(40)
        .padding(0)
        .style(style::button::outline)
        .on_press(Msg::ShowProfile { user: peer.to_string(), community: None });
    body = body.push(container(full).padding(iced::Padding { top: tokens::S4, ..iced::Padding::ZERO }));

    let content = column![top, body].height(Length::Fill);
    let themed: Element<'a, Msg> = match colors {
        Some(_) => container(content).width(Length::Fill).height(Length::Fill).style(move |_| super::look::card_style(&p, colors, iced::Shadow::default())).into(),
        None => content.into(),
    };
    // Not scrolled: the panel is short, and View Full Profile sits at the bottom (`mt-auto`).
    themed
}

#[cfg(test)]
mod shots {
    use std::sync::Arc;

    use dissent_core::{CommunityRef, ContactEntry, ContactsView, FriendView, Presence, UserView};

    use super::*;
    use crate::ui::{ImageCache, Kit};

    const MAYA: &str = "maya0000peerroot";

    fn handle() -> iced::task::Handle {
        iced::Task::<()>::none().abortable().1
    }

    fn maya() -> UserView {
        UserView {
            root_id: MAYA.into(),
            suffix: String::new(),
            display_name: "Maya".into(),
            avatar: None,
            decoration: None,
            banner: None,
            banner_poster: None,
            banner_preset: None,
            theme: None,
            is_contact: true,
            handles: Vec::new(),
            mutual_communities: vec![CommunityRef { id: "bc".into(), name: "Book Club".into() }, CommunityRef { id: "rm".into(), name: "Riverside Makers".into() }],
            hosts_for: Vec::new(),
            mutual_friends: ["Jonas", "Leila"]
                .iter()
                .map(|n| FriendView { root_id: format!("{}0000root", n.to_lowercase()), display_name: (*n).into(), suffix: "abcd12".into(), avatar: None, decoration: None })
                .collect(),
            identity_changed_ms: None,
            key_changed_ms: None,
            verified_ms: None,
            note: None,
            nickname: None,
            ignored: false,
            status: Presence::Online,
            contact_since_ms: Some(1_788_220_800_000),
            first_seen_ms: None,
        }
    }

    fn contact() -> ContactEntry {
        ContactEntry {
            root_id: MAYA.into(),
            display_name: "Maya".into(),
            suffix: String::new(),
            status: Presence::Online,
            online: true,
            shared_servers: Vec::new(),
            avatar: None,
            decoration: None,
            contact_since_ms: None,
            first_seen_ms: None,
        }
    }

    fn state() -> State {
        let mut state = State::default();
        let q = state.profiles.touch(MAYA.to_string(), crate::store::query::Query::default);
        let g = q.begin(handle());
        q.finish(g, Arc::new(maya()));
        let g = state.contacts.begin(handle());
        state.contacts.finish(g, Arc::new(ContactsView { incoming: Vec::new(), outgoing: Vec::new(), contacts: vec![contact()], blocked: Vec::new() }));
        state.panel = Some(MAYA.into());
        state
    }

    fn look<'a>(kit: &'a Kit, images: &'a ImageCache) -> Look<'a> {
        Look { kit, images, conversations: &[], communities: &[], community: None, me: None }
    }

    #[test]
    fn the_mutual_counts_open_and_close_their_lists() {
        let mut state = state();
        let (kit, images) = (Kit::default(), ImageCache::default());
        let mut ui = iced_test::simulator(super::dm_panel(&state, look(&kit, &images), MAYA));
        assert!(ui.find("Book Club").is_err(), "the lists start closed");
        ui.click("2 Mutual Servers").expect("the servers count");
        ui.click("2 Mutual Friends").expect("the friends count");
        let msgs: Vec<Msg> = ui.into_messages().collect();
        assert!(matches!(msgs.as_slice(), [Msg::PanelList(Some(Mutuals::Servers)), Msg::PanelList(Some(Mutuals::Friends))]), "{msgs:?}");
        state.panel_list = Some(Mutuals::Servers);
        let mut ui = iced_test::simulator(super::dm_panel(&state, look(&kit, &images), MAYA));
        assert!(ui.find("Book Club").is_ok() && ui.find("Riverside Makers").is_ok(), "the servers list");
        ui.click("2 Mutual Servers").expect("the servers count again");
        assert!(matches!(ui.into_messages().collect::<Vec<_>>().as_slice(), [Msg::PanelList(None)]), "a second click closes it");
        state.panel_list = Some(Mutuals::Friends);
        let mut ui = iced_test::simulator(super::dm_panel(&state, look(&kit, &images), MAYA));
        assert!(ui.find("Leila").is_ok(), "the friends list");
    }

    /// `ref-maya.png`'s right column: the DM profile panel of a contact, its servers list open.
    #[test]
    #[ignore = "writes screenshots"]
    fn dm_panel() {
        let mut state = state();
        state.panel_list = Some(Mutuals::Servers);
        let (kit, images) = (Kit::default(), ImageCache::default());
        let look = Look { kit: &kit, images: &images, conversations: &[], communities: &[], community: None, me: None };
        let settings = iced_test::core::Settings {
            fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
            default_font: crate::ui::fonts::SANS,
            ..Default::default()
        };
        let mut ui = iced_test::Simulator::with_size(settings, (tokens::RIGHT_W, 870.0), dm_panel_view(&state, look, MAYA));
        assert!(ui.find("View Full Profile").is_ok() && ui.find("Member Since").is_ok());
        let snap = ui.snapshot(&kit.theme).expect("snapshot");
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/chat");
        std::fs::create_dir_all(&dir).expect("dir");
        // matches_image keeps an existing file (it compares instead) and adds the renderer's name: "<name>-wgpu.png".
        for renderer in ["", "-wgpu", "-tiny-skia"] {
            let _ = std::fs::remove_file(dir.join(format!("iced-dm-panel{renderer}.png")));
        }
        snap.matches_image(dir.join("iced-dm-panel.png")).expect("write");
    }
}
