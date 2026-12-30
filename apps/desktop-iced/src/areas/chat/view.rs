//! The messaging area on screen: header, pinned list, the timeline, the typing line and the composer, laid out as the
//! shipped web UI lays them out (`components/chat/*.tsx`, `chat.css`; sizes are its tokens). Its questions (delete,
//! wrong site, download anyway) are kit confirms the app hosts over the window ([`State::layers`]); the message menu is
//! the kit's context menu, at the pointer on a right-click or under the toolbar's "More".
//!
//! Every colour comes from the kit's palette for the current look. Message bodies are `lazy`: a row is laid out again
//! only when its message, its header, its revealed spoilers, its pictures or the look change.

use std::hash::{Hash, Hasher};
use std::rc::Rc;

use dissent_ui_model::emoji;
use dissent_ui_model::history::{filtered, rows_for, ListItem, Row, HISTORY_CAP};
use dissent_ui_model::links;
use dissent_ui_model::mentions::MentionRef;
use dissent_ui_model::time::{clock_label, head_stamp_label, Locale};
use dissent_ui_model::typing::{typing_parts, Part};
use dissent_ui_model::ui_prefs::Density;
use iced::widget::text::LineHeight;
use iced::widget::{button, column, container, image, lazy, mouse_area, pin, row, scrollable, stack, svg, text, text_editor, text_input, Column, Row as IRow, Space};
use iced::{border, Alignment, Background, Border, Color, Element, Length, Padding, Theme};

use super::attachments::Look;
use super::item::Item;
use super::overhang::Overhang;
use super::rich::{self, Link, OnLink};
use super::target::Target;
use super::{attachments, composer, composer_id, edit_id, InviteCard, Msg, PlaceInfo, State};
use crate::ui::avatar::{hue_of, oklch};
use crate::ui::menu::{self, Entry, Item as MenuItem};
use crate::ui::{fonts, style, Avatar, AvatarSize, Icon, ImageCache, ImageKind, Icons, Kit, Mode, Palette, Pill, Placement};

/// `--msg-gutter`, `--msg-right`: the avatar column and the room kept right of the text for the hover bar.
const GUTTER: f32 = 72.0;
const GUTTER_COMPACT: f32 = 56.0;
const MSG_RIGHT: f32 = 48.0;
/// `--lh-body`.
const LH_BODY: f32 = 22.0;

fn key_of(id: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    h.finish()
}

fn small_button<'a>(label: impl Into<String>, msg: Msg) -> button::Button<'a, Msg> {
    button(text(label.into()).size(13)).padding([2, 6]).style(style::button::ghost).on_press(msg)
}

/// `.icon-btn`: a 32 px square with a muted glyph that lights up on hover.
fn icon_btn<'a>(icons: &Icons, icon: Icon, glyph: f32, msg: Msg) -> button::Button<'a, Msg> {
    button(container(icons.themed(icon, glyph, |p| p.muted)).center(32)).padding(0).width(32).height(32).style(style::button::icon).on_press(msg)
}

/// `.icon-btn.on`: pressed, on the selected fill.
fn icon_btn_on<'a>(icons: &Icons, icon: Icon, glyph: f32, on: bool, msg: Msg) -> button::Button<'a, Msg> {
    let b = button(container(icons.themed(icon, glyph, move |p| if on { p.text_strong } else { p.muted })).center(32)).padding(0).width(32).height(32).on_press(msg);
    b.style(move |t: &Theme, s| {
        let p = Palette::of(t);
        let mut st = style::button::icon(t, s);
        if on {
            st.background = Some(Background::Color(p.selected));
        }
        st
    })
}

fn icon_button<'a>(icons: &Icons, icon: Icon, msg: Msg) -> button::Button<'a, Msg> {
    icon_btn(icons, icon, 16.0, msg)
}

/// A text colour picked from the palette when drawn.
fn tone(f: fn(&Palette) -> Color) -> impl Fn(&Theme) -> text::Style {
    move |theme| text::Style { color: Some(f(Palette::of(theme))) }
}

fn fill(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(Background::Color(c)), ..Default::default() }
}

/// A row's padding above and below (`chat.css`: `--msg-pad`, and `--msg-group-gap` above the first message of a
/// group). Compact is tighter.
pub fn row_padding(density: Density, start: bool) -> (f32, f32) {
    let (gap, pad) = match density {
        Density::Cozy => (17.0, 2.0),
        Density::Compact => (10.0, 1.0),
    };
    (if start { gap + pad } else { pad }, pad)
}

/// The author's name colour: `oklch(80% 0.12 hue)`, the hue following the author's id as their avatar's does.
fn author_color(author: &str) -> Color {
    oklch(0.80, 0.12, hue_of(author) as f32)
}

/// What the pane's header shows that the app decides.
#[derive(Clone, Copy)]
pub struct Chrome<'a> {
    /// Draw the header at all (not below a call's stage, which has its own).
    pub header: bool,
    /// Whether the member list beside the conversation is open, for the header's toggle; `None` where there is no
    /// member list, which hides the toggle.
    pub members_open: Option<bool>,
    /// The version of an update ready to install: the header shows its green download button.
    pub update: Option<&'a str>,
    /// The app's decoded pictures, where people's avatars are (the shell loads them); `None` shows initials.
    pub images: Option<&'a ImageCache>,
    /// A direct conversation or group may be called from here: no call of it is on screen already.
    pub calls: bool,
}

impl Default for Chrome<'_> {
    fn default() -> Self {
        Self { header: true, members_open: None, update: None, images: None, calls: false }
    }
}

/// The id the header's More menu is kept under, among the message menus (no message has it).
pub(super) const HEADER_MENU: &str = "\u{0}header";

/// The header's update button, for finding it in tests.
pub(super) fn update_button_id() -> iced::widget::Id {
    iced::widget::Id::new("chat-update-button")
}

/// A header button with its tooltip below it (`tipSide="bottom"`).
fn tip<'a>(el: impl Into<Element<'a, Msg>>, label: String) -> Element<'a, Msg> {
    iced::widget::tooltip(el, container(text(label).size(12)).padding([4, 8]).style(style::container::tooltip), iced::widget::tooltip::Position::Bottom).into()
}

/// The open place and the picture cache: who a root id is and what their avatar looks like.
#[derive(Clone, Copy)]
struct Faces<'a> {
    place: Option<&'a PlaceInfo>,
    images: Option<&'a ImageCache>,
}

impl<'a> Faces<'a> {
    /// The person's picture once loaded; initials show until then, or when they have none.
    fn pic(&self, root: &str) -> Option<&'a image::Handle> {
        let path = self.place?.avatars.get(root)?;
        self.images?.get(ImageKind::Avatar, std::path::Path::new(path))
    }

    /// `Avatar::new` with the person's picture.
    fn avatar(&self, root: &'a str, name: &'a str) -> Avatar<'a> {
        Avatar::new(root, name).picture(self.pic(root))
    }
}

/// The pane with no app around it: what [`State::view`] shows, and what the screenshot tests render.
pub fn pane<'a>(state: &'a State, kit: &'a Kit, chrome: Chrome<'a>) -> Element<'a, Msg> {
    let Some(target) = state.open() else {
        return container(text("Pick a conversation").style(style::text::muted)).center(Length::Fill).into();
    };
    let p = kit.palette();
    let place = state.place();
    let faces = Faces { place, images: chrome.images };
    let mut main = Column::new().width(Length::Fill).height(Length::Fill);
    if chrome.header {
        main = main.push(header(state, target, faces, chrome, kit));
    }
    if let Some(e) = state.error() {
        main = main.push(
            container(
                row![text(e.to_string()).size(14).style(style::text::danger).width(Length::Fill), icon_button(&kit.icons, Icon::X, Msg::DismissError)]
                    .align_y(Alignment::Center),
            )
            .padding([6, 16]),
        );
    }
    if state.show_pins {
        main = main.push(pins(state, place));
    }
    main = main.push(timeline(state, target, faces, kit));
    main = main.push(typing_line(state));
    main = main.push(composer_view(state, target, place, kit));
    let base: Element<'a, Msg> = container(main).style(move |_| style::container::surface(p, p.chat)).width(Length::Fill).height(Length::Fill).into();
    if !state.dropping {
        return base;
    }
    let hint = container(text("Drop files to attach them").size(19).font(fonts::SEMIBOLD).style(style::text::strong)).padding(24).style(style::container::dialog);
    stack![base, container(hint).center(Length::Fill).style(style::container::scrim)].into()
}

/// The two first members of a group, overlapping (`GroupTitle`).
fn pair<'a>(members: &'a [(String, String)], faces: Faces<'a>, p: &'static Palette) -> Element<'a, Msg> {
    let mut layers: Vec<Element<'a, Msg>> = Vec::new();
    if let Some((id, name)) = members.first() {
        layers.push(pin(faces.avatar(id, name).custom_px(20.0, 7.0)).into());
    }
    if let Some((id, name)) = members.get(1) {
        let ring = container(faces.avatar(id, name).custom_px(20.0, 7.0)).padding(2).style(move |_| container::Style {
            background: Some(Background::Color(p.chat)),
            border: border::rounded(12),
            ..Default::default()
        });
        layers.push(pin(ring).x(10).y(10).into());
    }
    stack(layers).width(32).height(32).into()
}

/// `.chat-header`: the title, the channel's tools and the search, 56 px with a 1 px line under it.
fn header<'a>(state: &'a State, target: &'a Target, faces: Faces<'a>, chrome: Chrome<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let place = faces.place;
    let p = kit.palette();
    let title = place.map_or("", |p| p.title.as_str());
    let name = text(title.to_string()).size(16).line_height(LineHeight::Absolute(19.0.into())).font(fonts::SEMIBOLD).color(p.text_strong);
    let mut head = IRow::new().spacing(8).align_y(Alignment::Center);
    match target {
        Target::Channel { .. } => head = head.push(kit.icons.themed(Icon::Hash, 24.0, |p| p.muted)).push(name),
        Target::Dm { peer } => head = head.push(faces.avatar(peer, title).size(AvatarSize::Sm)).push(name),
        Target::Group { .. } => {
            let members = place.map_or(&[][..], |p| p.group.as_slice());
            let n = members.len();
            head = head
                .push(pair(members, faces, p))
                .push(name)
                .push(text(format!("{n} member{}", if n == 1 { "" } else { "s" })).size(11).color(p.muted))
                .push(container(text("Members only").size(11).font(fonts::SEMIBOLD)).padding([3, 8]).style(style::container::pill_of(Pill::Success)));
        }
    }
    let mut tools = IRow::new().spacing(4).align_y(Alignment::Center);
    match target {
        // `ChannelTools`: the pinned messages, the member list toggle and the More menu.
        Target::Channel { .. } => {
            tools = tools.push(tip(icon_btn_on(&kit.icons, Icon::Pin, 20.0, state.show_pins, Msg::TogglePins), "Pinned messages".into()));
            if let Some(open) = chrome.members_open {
                let label = if open { "Hide member list" } else { "Show member list" };
                tools = tools.push(tip(icon_btn_on(&kit.icons, Icon::UsersRound, 20.0, open, Msg::Out(super::Out::ToggleMembers)), label.into()));
                let more = icon_btn(&kit.icons, Icon::Ellipsis, 24.0, Msg::OpenHeaderMenu(open));
                let more = menu::dropdown(more, state.button_menu_for(HEADER_MENU), &kit.icons, Placement::BELOW, Msg::MenuNav);
                tools = tools.push(tip(more, "More".into()));
            }
        }
        // `DmTools`: call, video (a person only), add to a group (a person only) and the side panel.
        Target::Dm { peer } | Target::Group { id: peer } => {
            let group = matches!(target, Target::Group { .. });
            if chrome.calls {
                let label = if group { format!("Start a voice call in {title}") } else { format!("Start voice call with {title}") };
                tools = tools.push(tip(icon_btn(&kit.icons, Icon::Phone, 20.0, Msg::Out(super::Out::StartCall { video: false })), label));
                if !group {
                    let video = icon_btn(&kit.icons, Icon::Video, 20.0, Msg::Out(super::Out::StartCall { video: true }));
                    tools = tools.push(tip(video, format!("Start video call with {title}")));
                }
            }
            if !group {
                let add = icon_btn(&kit.icons, Icon::UsersRound, 20.0, Msg::Out(super::Out::NewGroupWith(peer.clone(), title.to_string())));
                tools = tools.push(tip(add, "Add friends to group".into()));
            }
            if let Some(open) = chrome.members_open {
                let label = match (group, open) {
                    (true, true) => "Hide member list",
                    (true, false) => "Show member list",
                    (false, true) => "Hide profile panel",
                    (false, false) => "Show profile panel",
                };
                tools = tools.push(tip(icon_btn_on(&kit.icons, Icon::PanelRight, 20.0, open, Msg::Out(super::Out::ToggleMembers)), label.into()));
            }
        }
    }
    if let Some(version) = chrome.update {
        // `UpdateButton`: a round button on the success tint, the 18 px download glyph in the success colour.
        let get = button(container(kit.icons.themed(Icon::Download, 18.0, |p| p.success)).center(32)).padding(0).width(32).height(32).style(|t: &Theme, s| {
            let p = Palette::of(t);
            let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hover { Color::from_rgba8(35, 165, 90, 0.28) } else { p.success_tint })),
                border: border::rounded(16),
                ..Default::default()
            }
        });
        let get = container(get.on_press(Msg::Out(super::Out::ViewUpdate))).id(update_button_id());
        tools = tools.push(tip(get, format!("Update available: v{}", version.trim_start_matches('v'))));
    }
    let hint = if target.is_channel() { "Search".to_string() } else { format!("Search {title}") };
    let input = text_input(&hint, &state.filter)
        .on_input(Msg::Filter)
        .size(13)
        .padding(Padding { top: 11.0, bottom: 11.0, left: 12.0, right: 36.0 })
        .style(move |t: &Theme, s| {
            let mut st = style::input::default(t, s);
            st.background = Background::Color(p.rail);
            st.border = Border { color: p.border, width: 1.0, radius: 8.0.into() };
            st
        });
    let search = stack![input, container(kit.icons.themed(Icon::Search, 16.0, |p| p.muted)).align_right(Length::Fill).center_y(40).padding(Padding { right: 12.0, ..Padding::ZERO })]
        .width(232)
        .height(40);
    let bar = row![head, Space::new().width(Length::Fill), tools, container(search).padding(Padding { left: 4.0, ..Padding::ZERO })]
        .spacing(8)
        .align_y(Alignment::Center)
        .height(55)
        .padding(Padding { left: 16.0, right: 8.0, ..Padding::ZERO });
    column![bar, container(Space::new()).width(Length::Fill).height(1).style(fill(p.border))].into()
}

fn pins<'a>(state: &'a State, place: Option<&'a PlaceInfo>) -> Element<'a, Msg> {
    let ids = place.map_or(&[][..], |p| p.pinned.as_slice());
    let mut col = Column::new().spacing(4).push(text("Pinned messages").size(12).font(fonts::SEMIBOLD).style(style::text::muted));
    if ids.is_empty() {
        col = col.push(text("No pinned messages").size(14).style(style::text::muted));
    }
    for id in ids {
        let shown = state.find(id).map_or_else(|| "A message from further back".to_string(), |m| m.text.chars().take(120).collect());
        let place = state.open().map(Target::place);
        let jump = place.map(|place| Msg::JumpTo(links::MessageLink { place, message_id: id.clone() }));
        col = col.push(button(text(shown).size(14)).width(Length::Fill).style(style::button::ghost).on_press_maybe(jump));
    }
    container(container(col).padding(12).width(Length::Fill).style(style::container::menu)).padding([8, 16]).into()
}

/// Everything a message body's look depends on, as `lazy`'s dependency.
#[derive(Hash)]
struct Dep {
    id: u64,
    version: u64,
    start: bool,
    revealed: Vec<u32>,
    pictures: Vec<bool>,
    name: String,
    mode: Mode,
}

/// `.welcome`: the start of a conversation. A channel: the round `#`, "Welcome to #name!" and a line. A person: their
/// avatar, name and tag. A group: its members' faces.
fn welcome<'a>(target: &'a Target, faces: Faces<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let place = faces.place;
    let p = kit.palette();
    let title = place.map_or("", |p| p.title.as_str());
    let h2 = |s: String| text(s).size(23).line_height(LineHeight::Absolute(30.0.into())).font(fonts::BOLD).color(p.text_strong);
    let muted = |s: String| text(s).size(16).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted);
    let col = match target {
        Target::Channel { .. } => column![
            container(kit.icons.themed(Icon::Hash, 36.0, |p| p.text_strong)).center(68).style(move |_| container::Style {
                background: Some(Background::Color(p.elevated)),
                border: border::rounded(34),
                ..Default::default()
            }),
            Space::new().height(12),
            h2(format!("Welcome to #{title}!")),
            Space::new().height(4),
            muted(format!("This is the start of the #{title} channel.")),
        ],
        Target::Dm { peer } => column![
            faces.avatar(peer, title).size(AvatarSize::Xl),
            Space::new().height(12),
            h2(title.to_string()),
            text(format!("{title}·{}", dissent_ui_model::people::short_address(peer))).size(16).font(fonts::MONO).color(p.muted),
            Space::new().height(4),
            muted("This conversation goes straight between your devices. Nobody in between keeps a copy.".into()),
        ],
        Target::Group { .. } => {
            let members = place.map_or(&[][..], |p| p.group.as_slice());
            let faces = IRow::with_children(members.iter().map(|(id, name)| {
                container(faces.avatar(id, name).custom_px(56.0, 17.0))
                    .padding(4)
                    .style(move |_| container::Style { background: Some(Background::Color(p.chat)), border: border::rounded(32), ..Default::default() })
                    .into()
            }))
            .spacing(-20.0);
            column![
                faces,
                Space::new().height(12),
                h2(title.to_string()),
                Space::new().height(4),
                muted("Only its current members can read it, and anyone removed loses access to new messages.".into()),
            ]
        }
    };
    container(col.align_x(Alignment::Start)).padding(Padding { top: 24.0, right: 16.0, bottom: 8.0, left: 16.0 }).width(Length::Fill).into()
}

/// `.empty`: a centred icon, title and line.
fn empty_node<'a>(icons: &Icons, icon: Icon, title: &str, line: String) -> Element<'a, Msg> {
    container(
        column![
            icons.themed(icon, 40.0, |p| p.faint),
            Space::new().height(8),
            text(title.to_string()).size(16).font(fonts::SEMIBOLD).style(style::text::body),
            text(line).size(13).style(style::text::muted),
        ]
        .spacing(4)
        .align_x(Alignment::Center),
    )
    .padding(24)
    .center_x(Length::Fill)
    .into()
}

fn timeline<'a>(state: &'a State, target: &'a Target, faces: Faces<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let place = faces.place;
    let Some(tl) = state.timeline() else { return Column::new().height(Length::Fill).into() };
    if !tl.loaded() {
        return container(text("Loading messages…").style(style::text::muted)).center(Length::Fill).into();
    }
    let all: Vec<&Item> = tl.items.iter().chain(tl.sending.iter()).collect();
    let names: Vec<&str> = all.iter().map(|m| place.map_or(m.author_name.as_str(), |p| p.name_of(m))).collect();
    let list: Vec<ListItem<'_>> = all
        .iter()
        .zip(&names)
        .map(|(m, name)| ListItem {
            id: &m.id,
            author: &m.author,
            author_name: name,
            text: &m.text,
            ms: m.ms,
            system: false,
            notice: m.notice.is_some(),
            reply: m.reply_to.is_some(),
        })
        .collect();
    let searching = !dissent_ui_model::text::js_trim(&state.filter).is_empty();
    let shown = filtered(&list, &state.filter);
    // Positions in `all` of the rows shown, so a filtered row still finds its message.
    let index_of: Vec<usize> = shown.iter().map(|li| list.iter().position(|l| std::ptr::eq(l, *li)).unwrap_or(0)).collect();
    let now = super::now_ms() as i64;
    let rows = rows_for(&shown, if searching { None } else { tl.new_from.as_deref() }, now, &chrono::Local, Locale::EnUs);

    let mut children: Vec<Element<'a, Msg>> = Vec::with_capacity(rows.len() + 3);
    if tl.older.is_some() {
        children.push(
            container(row![kit.icons.themed(Icon::Loader2, 16.0, |p| p.muted), text("Loading older messages").size(11).style(style::text::muted)].spacing(8).align_y(Alignment::Center))
                .center_x(Length::Fill)
                .padding([8, 0])
                .into(),
        );
    } else if tl.capped && !tl.history_start {
        children.push(container(text(format!("Showing the newest {HISTORY_CAP} messages.")).size(11).style(style::text::faint)).center_x(Length::Fill).padding([8, 0]).into());
    }
    if tl.history_start && !searching {
        children.push(welcome(target, faces, kit));
    }
    if all.is_empty() {
        let icon = if target.is_channel() { Icon::Hash } else { Icon::MessageCircle };
        children.push(empty_node(&kit.icons, icon, "No messages yet", "Say hello.".into()));
    } else if shown.is_empty() {
        children.push(empty_node(&kit.icons, Icon::Search, "No matches", format!("No messages match \"{}\".", state.filter.trim())));
    }
    let p = kit.palette();
    for r in rows {
        let el: Element<'a, Msg> = match r {
            Row::Day { label, .. } => divider(label, p.muted, p.border_strong, Padding { top: 24.0, right: 16.0, bottom: 8.0, left: 16.0 }),
            Row::NewMessages { .. } => divider("New messages".into(), p.accent_text, p.accent_text, Padding { top: 8.0, right: 16.0, bottom: 8.0, left: 16.0 }),
            Row::Notice { index } | Row::System { index } => {
                let m = all[index_of[index]];
                container(text(m.notice.clone().unwrap_or_else(|| m.text.clone())).size(13).style(style::text::muted))
                    .padding(Padding { top: 6.0, right: MSG_RIGHT, bottom: 6.0, left: gutter_w(state.density()) })
                    .into()
            }
            Row::Message { index, start } => {
                let i = index_of[index];
                message(state, target, faces, all[i], names[i], start, kit)
            }
        };
        children.push(el);
    }
    // A plain column, not `keyed_column`: iced 0.14's keyed column lines old widget state up with new rows by its
    // key search, which goes wrong when a page lands above the rows on screen, and then hands one row's state to a
    // row of another kind (a divider's under a message's `mouse_area`), which panics. A column diffs by position and
    // checks each widget's kind, so a shifted row only lays out again.
    let column = Column::with_children(children).padding([8, 0]).width(Length::Fill);
    // A short history sits at the bottom, just above the composer (`.messages > :first-child { margin-top: auto }`):
    // the list is only as tall as its rows, at the bottom of the space.
    // `direction` before `anchor_bottom`: setting the direction replaces the scrollbar, anchor and all, and an
    // unanchored list opens at its oldest message and reads its offsets from the top.
    let list = scrollable(column)
        .id(state.list.clone())
        .direction(style::scroll::thin())
        .anchor_bottom()
        .on_scroll(Msg::Scrolled)
        .style(style::scroll::default)
        .height(Length::Shrink)
        .width(Length::Fill);
    container(list).height(Length::Fill).width(Length::Fill).align_bottom(Length::Fill).into()
}

/// The message list alone, for the frame tests.
#[cfg(test)]
pub(super) fn timeline_for_tests<'a>(state: &'a State, kit: &'a Kit) -> Element<'a, Msg> {
    let target = state.open().expect("a conversation is open");
    timeline(state, target, Faces { place: state.place(), images: None }, kit)
}

/// `.date-divider` and `.new-divider`: a label between two 1 px lines.
fn divider<'a>(label: String, color: Color, line: Color, pad: Padding) -> Element<'a, Msg> {
    let rule = move || container(Space::new()).height(1).width(Length::Fill).style(fill(line));
    container(row![rule(), text(label).size(11).line_height(LineHeight::Absolute(16.0.into())).font(fonts::SEMIBOLD).color(color), rule()].spacing(8).align_y(Alignment::Center))
        .padding(pad)
        .into()
}

fn gutter_w(density: Density) -> f32 {
    match density {
        Density::Cozy => GUTTER,
        Density::Compact => GUTTER_COMPACT,
    }
}

/// `.reply-ref`: the line above a reply, with a connector from the avatar column, the original's author and a snippet.
fn reply_line<'a>(r: &'a dissent_core::ReplyPreview, here: &links::MessagePlace, gutter: f32, faces: Faces<'a>, p: &'static Palette) -> Element<'a, Msg> {
    let missing = r.text.is_none() || r.locked;
    let connector = stack![
        pin(container(Space::new()).width(32).height(2).style(fill(p.border_strong))).x(36).y(11),
        pin(container(Space::new()).width(2).height(13).style(fill(p.border_strong))).x(36).y(11),
    ]
    .width(gutter)
    .height(24);
    let mut line = IRow::new().spacing(6).align_y(Alignment::Center).push(connector);
    if missing {
        let why = if r.locked { "Original message is encrypted" } else { "Original message was deleted" };
        line = line.push(text(why).size(13).font(iced::Font { style: iced::font::Style::Italic, ..fonts::MEDIUM }).color(p.muted));
    } else {
        let seed = if r.author.is_empty() { r.author_name.as_str() } else { r.author.as_str() };
        let who = if r.author_name.is_empty() { "unknown".to_string() } else { r.author_name.clone() };
        let snippet: String = r.text.as_deref().map(dissent_ui_model::markdown::markdown_plain).unwrap_or_default().lines().next().unwrap_or("").to_string();
        line = line
            .push(faces.avatar(seed, &r.author_name).size(AvatarSize::Xs))
            .push(text(who).size(13).font(fonts::MEDIUM).color(p.text).wrapping(text::Wrapping::None))
            .push(text(snippet).size(13).font(fonts::MEDIUM).color(p.muted).wrapping(text::Wrapping::None));
    }
    let jump = (!r.id.is_empty()).then(|| Msg::JumpTo(links::MessageLink { place: here.clone(), message_id: r.id.clone() }));
    button(container(line).height(22).clip(true)).padding(Padding { bottom: 2.0, ..Padding::ZERO }).width(Length::Fill).style(button::text).on_press_maybe(jump).into()
}

fn message<'a>(state: &'a State, target: &Target, faces: Faces<'a>, m: &'a Item, name: &'a str, start: bool, kit: &'a Kit) -> Element<'a, Msg> {
    let place = faces.place;
    let p = kit.palette();
    let density = state.density();
    let gutter = gutter_w(density);
    let revealed = state.revealed.get(&m.id).cloned().unwrap_or_default();
    let pictures: Vec<bool> = m
        .attachments
        .iter()
        .map(|a| attachments::picture_of(a).is_some_and(|s| state.pictures.get(&s).is_some()))
        .chain(m.embeds.iter().map(|e| e.image.as_ref().is_some_and(|p| state.pictures.get(&super::pictures::Source::Sealed(p.into())).is_some())))
        .collect();
    let dep = Dep { id: key_of(&m.id), version: m.version(), start, revealed, pictures, name: name.to_string(), mode: kit.mode };
    let editing = state.editing.as_ref().filter(|(id, _)| *id == m.id);
    let hovered = state.hovered.as_deref() == Some(m.id.as_str());
    let menu_open = state.menu_for(&m.id).is_some();
    let picker_open = state.picker.as_deref() == Some(m.id.as_str());
    let real = !m.id.starts_with("local-") && !m.deleted;
    let here = target.place();

    let mut col = Column::new().width(Length::Fill);
    if editing.is_none() {
        let pics = &state.pictures;
        let look = Look { p, icons: &kit.icons };
        col = col.push(lazy(dep, move |dep: &Dep| body(m, &dep.name, dep.start, &dep.revealed, pics, look)));
    } else if let Some((_, c)) = editing {
        if start {
            col = col.push(head(m, name, p));
        }
        col = col.push(
            column![
                text_editor(&c.content)
                    .id(edit_id())
                    .on_action(Msg::EditAction)
                    .key_binding(composer::bindings(false, true, Msg::EditKey))
                    .padding([10, 12])
                    .size(14)
                    .style(style::input::editor),
                row![
                    button(text("Save").size(13).font(fonts::SEMIBOLD)).padding([7, 12]).style(style::button::primary).on_press(Msg::EditKey(composer::Key2::Send)),
                    button(text("Cancel").size(13).font(fonts::SEMIBOLD)).padding([7, 12]).style(style::button::outline).on_press(Msg::EditKey(composer::Key2::Escape)),
                    text("Enter to save · Esc to cancel").size(11).style(style::text::faint),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .padding(Padding { top: 4.0, ..Padding::ZERO }),
        );
    }
    if let Some(x) = extras(state, m, hovered, kit) {
        col = col.push(x);
    }
    if picker_open {
        col = col.push(picker(state, |e| Msg::React(m.id.clone(), e), kit));
    }

    // The gutter: the author's avatar at the head of a group, else the time while the row is hovered.
    let gutter_el: Element<'a, Msg> = if start {
        let avatar = match density {
            Density::Cozy => faces.avatar(&m.author, name).size(AvatarSize::Lg),
            Density::Compact => faces.avatar(&m.author, name).custom_px(28.0, 11.0),
        };
        container(avatar).padding(Padding { left: 16.0, ..Padding::ZERO }).into()
    } else if hovered {
        let right = if density == Density::Compact { 8.0 } else { 16.0 };
        container(text(clock_label(m.ms as i64, &chrono::Local, Locale::EnUs)).size(10).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted).wrapping(text::Wrapping::None))
            .align_right(Length::Fill)
            .padding(Padding { right, ..Padding::ZERO })
            .into()
    } else {
        Space::new().into()
    };
    let mention = m.mentions_me || m.mentions_everyone;
    let mut line = IRow::new();
    let gutter_left = if mention {
        line = line.push(container(Space::new()).width(3).height(Length::Fill).style(fill(p.accent)));
        gutter - 3.0
    } else {
        gutter
    };
    line = line.push(container(gutter_el).width(gutter_left)).push(col);
    let (_, pad) = row_padding(density, false);
    let mut inner = Column::new();
    if let Some(r) = &m.reply_to {
        inner = inner.push(reply_line(r, &here, gutter, faces, p));
    }
    inner = inner.push(container(line).padding(Padding { top: pad, bottom: pad, left: 0.0, right: MSG_RIGHT }));

    let focused = state.timeline().and_then(|t| t.focus.as_deref()) == Some(m.id.as_str());
    let bg = if focused || menu_open {
        p.selected
    } else if mention {
        p.accent_tint_soft
    } else if hovered {
        p.hover_msg
    } else {
        Color::TRANSPARENT
    };
    let bar = ((hovered || menu_open) && real && editing.is_none()).then(|| toolbar(state, place, m, kit));
    let row_el = Overhang::new(container(inner).width(Length::Fill).style(move |_| style::container::surface(p, bg)), bar, 16.0, -16.0);
    let id = m.id.clone();
    let right = m.id.clone();
    let with_menu: Element<'a, Msg> = if real {
        menu::context(row_el, state.pointer_menu_for(&m.id), &kit.icons, move |at| Msg::OpenMenu(right.clone(), Some(at)), Msg::MenuNav)
    } else {
        row_el.into()
    };
    let hover: Element<'a, Msg> = mouse_area(with_menu).on_enter(Msg::Hover(Some(id))).into();
    if start {
        let (gap, _) = row_padding(density, true);
        column![Space::new().height(gap - pad), hover].into()
    } else {
        hover
    }
}

/// A message drawn read-only, as React's `<MessageRow readOnly start />` on the Saved Messages page: the avatar gutter,
/// the name and time, the text, link previews and file cards. No toolbar, menu, picker or editing; attachments show
/// as cards without their pictures. `avatar` is the author's picture path in `images`, when they have one.
pub fn saved_row<'a>(m: &'a Item, name: &'a str, kit: &'a Kit, images: Option<&'a ImageCache>, avatar: Option<&'a str>) -> Element<'a, ()> {
    let p = kit.palette();
    let pic = images.zip(avatar).and_then(|(c, path)| c.get(ImageKind::Avatar, std::path::Path::new(path)));
    let face = Avatar::new(&m.author, name).picture(pic).size(AvatarSize::Lg);
    let look = Look { p, icons: &kit.icons };
    let content = body(m, name, true, &[], &super::pictures::Pictures::default(), look).map(|_| ());
    let (_, pad) = row_padding(Density::Cozy, false);
    let line = IRow::new().push(container(container(face).padding(Padding { left: 16.0, ..Padding::ZERO })).width(gutter_w(Density::Cozy))).push(content);
    container(line).width(Length::Fill).padding(Padding { top: pad, bottom: pad, left: 0.0, right: MSG_RIGHT }).into()
}

/// `.msg-head`: the author's name in their colour, and the time.
fn head<'a>(m: &Item, name: &str, p: &'static Palette) -> Element<'a, Msg> {
    let who = if name.is_empty() { "unknown".to_string() } else { name.to_string() };
    row![
        text(who).size(16).line_height(LineHeight::Absolute(LH_BODY.into())).font(fonts::MEDIUM).color(author_color(&m.author)).wrapping(text::Wrapping::None),
        text(head_stamp_label(m.ms as i64, &chrono::Local, Locale::EnUs)).size(12).color(p.muted).wrapping(text::Wrapping::None),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

/// The part of a message that is laid out once per change: header, text, link previews and files.
fn body(m: &Item, name: &str, start: bool, revealed: &[u32], pics: &super::pictures::Pictures, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    let mut col = Column::new().width(Length::Fill);
    if start {
        col = col.push(head(m, name, p));
    }
    let faint = m.local.is_some() || m.pending || m.delivery == "queued";
    let italic = iced::Font { style: iced::font::Style::Italic, ..fonts::SANS };
    let files = !m.attachments.is_empty() && !m.deleted;
    let content: Option<Element<'static, Msg>> = if m.deleted {
        Some(text("message deleted").size(16).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted).font(italic).into())
    } else if m.locked {
        let why = if m.before_join { "🔒 Sent before you joined" } else { "🔒 This message is waiting for a key" };
        Some(text(why).size(16).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted).into())
    } else if m.text.is_empty() {
        // A file-only message has no empty text line.
        (!files).then(|| Space::new().height(LH_BODY).into())
    } else {
        let refs: Vec<MentionRef> = m.mentions.iter().map(|r| MentionRef { id: r.id.clone(), display_name: r.display_name.clone() }).collect();
        let shown = if links::invite_links(&m.text).len() == 1 { links::invite_body_text(&m.text) } else { m.text.clone() };
        let cx = rich::Ctx { refs: &refs, everyone: m.mentions_everyone, revealed, color: if faint { p.faint } else { p.text }, p };
        let id = m.id.clone();
        let on_link: OnLink<Msg> = Rc::new(move |l| Msg::Link(id.clone(), l));
        Some(rich::body(&shown, &cx, on_link))
    };
    if let Some(content) = content {
        if m.edited && !m.deleted {
            col = col.push(column![content, text("(edited)").size(11).color(p.muted)]);
        } else {
            col = col.push(content);
        }
    }
    for e in m.embeds.iter().filter(|_| !m.deleted) {
        col = col.push(container(embed(m, e, pics, p)).padding(Padding { top: 4.0, ..Padding::ZERO }));
    }
    if files {
        col = col.push(
            container(attachments::list(
                &m.attachments,
                &m.id,
                |a| match attachments::picture_of(a) {
                    Some(s) => (pics.get(&s), pics.is_broken(&s)),
                    None => (None, false),
                },
                look,
            ))
            .padding(Padding { top: 6.0, ..Padding::ZERO }),
        );
    }
    col.into()
}

/// `.embed`: a link preview with the site's colour as a 4 px bar on its left.
fn embed(m: &Item, e: &super::item::Preview, pics: &super::pictures::Pictures, p: &'static Palette) -> Element<'static, Msg> {
    let mut c = Column::new().spacing(8);
    if !e.site.is_empty() {
        c = c.push(text(e.site.clone()).size(11).color(p.text));
    }
    c = c.push(
        button(text(e.title.clone()).size(16).line_height(LineHeight::Absolute(LH_BODY.into())).font(fonts::SEMIBOLD).color(p.link))
            .padding(0)
            .style(button::text)
            .on_press(Msg::Link(m.id.clone(), Link::Url(e.url.clone()))),
    );
    if let Some(d) = &e.description {
        c = c.push(text(d.clone()).size(14).line_height(LineHeight::Absolute(20.0.into())).color(p.text));
    }
    if let Some(h) = e.image.as_ref().and_then(|path| pics.get(&super::pictures::Source::Sealed(path.into()))) {
        c = c.push(container(iced::widget::image(h.clone()).content_fit(iced::ContentFit::ScaleDown).border_radius(4)).max_width(400));
    }
    let accent = e
        .theme
        .as_deref()
        .and_then(|t| u32::from_str_radix(t.trim_start_matches('#'), 16).ok())
        .map_or(p.border, |v| Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8));
    container(
        row![
            container(Space::new()).width(4).height(Length::Fill).style(fill(accent)),
            container(c).padding(Padding { top: 12.0, right: 16.0, bottom: 16.0, left: 12.0 }).width(Length::Fill),
        ]
        .height(Length::Shrink),
    )
    .max_width(432)
    .clip(true)
    .style(move |_| container::Style { background: Some(Background::Color(p.sidebar)), border: border::rounded(4), ..Default::default() })
    .into()
}

/// Parts of a message that change outside its version: invite cards, message links, delivery state, reactions.
fn extras<'a>(state: &'a State, m: &'a Item, hovered: bool, kit: &'a Kit) -> Option<Element<'a, Msg>> {
    let p = kit.palette();
    let mut col = Column::new().spacing(4);
    let mut any = false;
    if !m.deleted && !m.locked {
        for link in links::invite_links(&m.text) {
            any = true;
            col = col.push(invite_card(state, link));
        }
        for l in links::message_links(&m.text) {
            any = true;
            col = col.push(
                button(row![kit.icons.themed(Icon::ArrowRight, 14.0, |p| p.link), text("Jump to message").size(13).style(style::text::link)].spacing(6).align_y(Alignment::Center))
                    .padding([2, 6])
                    .style(style::button::outline)
                    .on_press(Msg::JumpTo(l)),
            );
        }
    }
    let italic = iced::Font { style: iced::font::Style::Italic, ..fonts::SANS };
    let note = |icon: Icon, label: String, color: Color| -> IRow<'a, Msg> {
        row![kit.icons.view(icon, 16.0, color), text(label).size(11).line_height(LineHeight::Absolute(16.0.into())).font(italic).color(color)]
            .spacing(4)
            .align_y(Alignment::Center)
    };
    if m.local.is_some() || m.pending {
        any = true;
        col = col.push(note(Icon::Clock, "sending…".into(), p.muted));
    } else if m.failed() {
        any = true;
        let reason = m.failed_reason.as_deref().map_or_else(|| "Not delivered.".to_string(), |r| format!("Not delivered: {r}."));
        let mut r = note(Icon::CircleAlert, reason, p.danger_text);
        if m.retryable {
            r = r.push(button(text("Retry").size(11)).padding(0).style(style::button::link).on_press(Msg::Retry(m.id.clone())));
        }
        col = col.push(r);
    } else if m.delivery == "queued" {
        any = true;
        let label = match state.open() {
            Some(Target::Dm { .. }) => format!("{} is offline. Dissent will deliver this when they're back.", state.place().map_or("They", |p| p.title.as_str())),
            _ => "Waiting for a member to come online".to_string(),
        };
        col = col.push(note(Icon::Clock, label, p.muted));
    }
    if !m.reactions.is_empty() && !m.deleted {
        any = true;
        let mut r = IRow::new().spacing(4).align_y(Alignment::Center);
        for re in &m.reactions {
            let mine = re.me;
            let chip = button(row![text(re.emoji.clone()).size(15), text(re.count.to_string()).size(13).font(fonts::MEDIUM)].spacing(6).align_y(Alignment::Center))
                .padding(Padding { top: 0.0, right: 8.0, bottom: 0.0, left: 6.0 })
                .height(24)
                .style(move |t: &Theme, s| {
                    let p = Palette::of(t);
                    let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
                    let (bg, edge, fg) = match (mine, hover) {
                        (true, false) => (Color::from_rgba8(255, 79, 0, 0.12), p.accent_text, p.text_strong),
                        (true, true) => (Color::from_rgba8(255, 79, 0, 0.2), p.accent_text, p.text_strong),
                        (false, false) => (Color::from_rgba(1.0, 1.0, 1.0, 0.06), Color::TRANSPARENT, p.muted),
                        (false, true) => (Color::from_rgba(1.0, 1.0, 1.0, 0.1), p.border_strong, p.text),
                    };
                    button::Style { background: Some(Background::Color(bg)), text_color: fg, border: border::rounded(8).color(edge).width(1), ..Default::default() }
                })
                .on_press(Msg::React(m.id.clone(), re.emoji.clone()));
            let names = re.names.join(", ");
            r = r.push(iced::widget::tooltip(chip, container(text(names).size(12)).padding(6).style(style::container::tooltip), iced::widget::tooltip::Position::Top));
        }
        if hovered {
            r = r.push(
                button(container(kit.icons.themed(Icon::SmilePlus, 16.0, |p| p.muted)).center_y(24))
                    .padding([0, 8])
                    .height(24)
                    .style(|t: &Theme, s| {
                        let mut st = style::button::icon(t, s);
                        st.background = Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, if matches!(s, button::Status::Hovered) { 0.1 } else { 0.06 })));
                        st.border = border::rounded(8);
                        st
                    })
                    .on_press(Msg::Picker(Some(m.id.clone()))),
            );
        }
        col = col.push(container(r).padding(Padding { top: 4.0, ..Padding::ZERO }));
    }
    any.then(|| col.into())
}

fn invite_card<'a>(state: &'a State, link: String) -> Element<'a, Msg> {
    let join = |link: String| button(text("Join").size(13)).padding([4, 12]).style(style::button::primary).on_press(Msg::Out(super::Out::JoinInvite(link)));
    let body: Element<'a, Msg> = match state.invites.get(&link) {
        None => column![
            text("You've been invited to join a server").size(12).style(style::text::muted),
            row![small_button("Show preview", Msg::ShowInvite(link.clone())), join(link)].spacing(6)
        ]
        .spacing(4)
        .into(),
        Some(InviteCard::Loading) => text("Loading preview…").size(12).style(style::text::muted).into(),
        Some(InviteCard::Failed(e)) => column![
            text("This invite can't be previewed").size(13).style(style::text::strong),
            text(e.clone()).size(12).style(style::text::faint),
            small_button("Try again", Msg::ShowInvite(link)),
        ]
        .spacing(2)
        .into(),
        Some(InviteCard::Ready { name, members, online, description }) => {
            let mut c = column![
                text("You've been invited to join").size(12).style(style::text::muted),
                text(name.clone()).font(fonts::BOLD).style(style::text::strong),
                text(format!("{online} online · {members} members")).size(12).style(style::text::muted),
            ]
            .spacing(2);
            if !description.is_empty() {
                c = c.push(text(description.clone()).size(12).style(style::text::faint));
            }
            c.push(join(link)).into()
        }
    };
    container(body).padding(10).max_width(420).style(style::container::card).into()
}

pub(super) fn can_delete(place: Option<&PlaceInfo>, m: &Item, target_channel: bool) -> bool {
    place.is_some_and(|p| p.me == m.author || (target_channel && p.moderator))
}

/// `.msg-actions`: reply, react, edit, delete and More, on the elevated surface with a strong edge.
fn toolbar<'a>(state: &'a State, place: Option<&'a PlaceInfo>, m: &'a Item, kit: &'a Kit) -> Element<'a, Msg> {
    let mine = state.is_mine(m);
    let mut r = IRow::new().spacing(0).align_y(Alignment::Center);
    r = r.push(icon_button(&kit.icons, Icon::Reply, Msg::Reply(m.id.clone())));
    r = r.push(icon_button(&kit.icons, Icon::SmilePlus, Msg::Picker(Some(m.id.clone()))));
    if mine && !m.locked {
        r = r.push(icon_button(&kit.icons, Icon::Pencil, Msg::StartEdit(m.id.clone())));
    }
    if can_delete(place, m, state.open().is_some_and(Target::is_channel)) {
        r = r.push(icon_button(&kit.icons, Icon::Trash2, Msg::AskDelete(m.id.clone())));
    }
    let more = icon_button(&kit.icons, Icon::Ellipsis, Msg::OpenMenu(m.id.clone(), None));
    r = r.push(menu::dropdown(more, state.button_menu_for(&m.id), &kit.icons, Placement::BELOW, Msg::MenuNav));
    let p = kit.palette();
    let bar = container(r).padding(1).style(move |_| container::Style {
        background: Some(Background::Color(p.elevated)),
        border: border::rounded(4).color(p.border_strong).width(1),
        shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.3), offset: iced::Vector::new(0.0, 1.0), blur_radius: 3.0 },
        ..Default::default()
    });
    // The bar keeps its row hovered when the pointer moves onto the part of it over the row above.
    mouse_area(bar).on_enter(Msg::Hover(Some(m.id.clone()))).into()
}

/// The message menu's entries (`chat/message-menu.ts`), as messages the area handles.
pub(super) fn menu_entries(state: &State, id: &str) -> Option<Vec<Entry<Msg>>> {
    let m = state.find(id)?;
    let target = state.open()?;
    let place = state.place();
    let id = m.id.clone();
    let mut out: Vec<Entry<Msg>> = Vec::new();
    out.push(MenuItem::new("Add Reaction", Msg::Picker(Some(id.clone()))).icon(Icon::SmilePlus).into());
    if state.is_mine(m) && !m.locked {
        out.push(MenuItem::new("Edit Message", Msg::StartEdit(id.clone())).icon(Icon::Pencil).into());
    }
    out.push(MenuItem::new("Reply", Msg::Reply(id.clone())).icon(Icon::Reply).into());
    if !m.locked {
        out.push(MenuItem::new("Copy Text", Msg::CopyText(id.clone())).icon(Icon::Copy).into());
    }
    if target.is_channel() && place.is_some_and(|p| p.moderator) {
        let pinned = place.is_some_and(|p| p.pinned.contains(&m.id));
        let (label, icon) = if pinned { ("Unpin Message", Icon::PinOff) } else { ("Pin Message", Icon::Pin) };
        out.push(MenuItem::new(label, Msg::Pin(id.clone(), !pinned)).icon(icon).into());
    }
    out.push(MenuItem::new("Save Message", Msg::Bookmark(id.clone())).icon(Icon::Bookmark).into());
    out.push(MenuItem::new("Mark Unread", Msg::MarkUnread(id.clone())).icon(Icon::Inbox).into());
    out.push(MenuItem::new("Copy Message Link", Msg::CopyLink(id.clone())).icon(Icon::Link).into());
    if can_delete(place, m, target.is_channel()) {
        out.push(Entry::Separator);
        out.push(MenuItem::new("Delete Message", Msg::AskDelete(id)).icon(Icon::Trash2).danger().into());
    }
    Some(out)
}

/// `.emoji-picker`: a search field over an 8-wide grid of 36 px cells. `pick` says what a chosen emoji does.
fn picker<'a>(state: &'a State, pick: impl Fn(String) -> Msg, kit: &'a Kit) -> Element<'a, Msg> {
    let found = if state.picker_query.trim().is_empty() { emoji::EMOJI.iter().map(|(e, _)| *e).collect() } else { emoji::search_emoji(&state.picker_query) };
    let mut grid = Column::new();
    for chunk in found.chunks(8) {
        let mut r = IRow::new();
        for e in chunk {
            r = r.push(button(container(text(*e).size(21)).center(36)).padding(0).width(36).height(36).style(style::button::icon).on_press(pick((*e).to_string())));
        }
        grid = grid.push(r);
    }
    if found.is_empty() {
        grid = grid.push(container(text("No emoji found").size(13).style(style::text::muted)).padding(8));
    }
    let p = kit.palette();
    container(
        column![
            row![
                text_input("Search emoji", &state.picker_query).on_input(Msg::PickerQuery).size(13).padding([7, 8]).style(style::input::default),
                icon_button(&kit.icons, Icon::X, Msg::Picker(None))
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            scrollable(grid).height(Length::Shrink).direction(style::scroll::thin()).style(style::scroll::default),
        ]
        .spacing(8),
    )
    .padding(8)
    .width(304)
    .max_height(340)
    .style(move |_| container::Style { background: Some(Background::Color(p.ink)), border: border::rounded(8), ..Default::default() })
    .into()
}

/// `.typing-row`: always 20 px, so the list does not jump; three dots and the names in bold while someone types.
fn typing_line<'a>(state: &'a State) -> Element<'a, Msg> {
    let names = state.typers();
    let mut r = IRow::new().spacing(8).align_y(Alignment::Center);
    if !names.is_empty() {
        let dot = || {
            container(Space::new()).width(5).height(5).style(|t: &Theme| {
                let p = Palette::of(t);
                container::Style { background: Some(Background::Color(p.muted)), border: border::rounded(3), ..Default::default() }
            })
        };
        let spans: Vec<iced::widget::text::Span<'static, (), iced::Font>> = typing_parts(names)
            .into_iter()
            .map(|p| match p {
                Part::Text(t) => iced::widget::span(t),
                Part::Name(n) => iced::widget::span(n).font(fonts::SEMIBOLD),
            })
            .collect();
        let line = iced::widget::rich_text(spans).size(11).style(tone(|p| p.muted)).on_link_click(|_: ()| -> Msg { unreachable!("typing names have no links") });
        r = r.push(row![dot(), dot(), dot()].spacing(3)).push(line);
    }
    container(r).height(20).padding([0, 16]).align_y(Alignment::Center).into()
}

fn composer_view<'a>(state: &'a State, target: &Target, place: Option<&'a PlaceInfo>, kit: &'a Kit) -> Element<'a, Msg> {
    let c = &state.composer;
    let p = kit.palette();
    let look = Look { p, icons: &kit.icons };
    let mut stack_col = Column::new();
    let has_top = c.reply.is_some() || !c.staged.is_empty();
    let top_radius = border::Radius { top_left: 8.0, top_right: 8.0, bottom_right: 0.0, bottom_left: 0.0 };
    if state.composer_picker {
        stack_col = stack_col.push(container(picker(state, Msg::InsertEmoji, kit)).align_right(Length::Fill).padding(Padding { bottom: 8.0, ..Padding::ZERO }));
    }
    if let Some(list) = &c.mention {
        let mut rows = Column::new();
        for (i, cand) in list.rows.iter().enumerate() {
            let mut label = row![text(cand.label.clone()).size(14)].spacing(6).align_y(Alignment::Center);
            if let Some(h) = &cand.handle {
                label = label.push(text(format!("@{h}")).size(12).style(style::text::faint));
            }
            let selected = i == list.selected;
            rows = rows.push(button(label).width(Length::Fill).padding([6, 8]).style(style::button::menu_row(selected, false)).on_press(Msg::PickMention(i)));
        }
        stack_col = stack_col.push(container(container(rows).padding(6).style(style::container::menu)).padding(Padding { bottom: 8.0, ..Padding::ZERO }));
    }
    if let Some(r) = &c.reply {
        let spans: Vec<iced::widget::text::Span<'static, (), iced::Font>> =
            vec![iced::widget::span("Replying to "), iced::widget::span(r.author_name.clone()).font(fonts::SEMIBOLD).color(p.text)];
        let label = iced::widget::rich_text(spans).size(13).color(p.muted).on_link_click(|_: ()| -> Msg { unreachable!("no links") });
        let radius = top_radius;
        stack_col = stack_col.push(
            container(row![container(label).width(Length::Fill), icon_button(&kit.icons, Icon::X, Msg::CancelReply)].align_y(Alignment::Center))
                .height(32)
                .padding(Padding { top: 0.0, right: 4.0, bottom: 0.0, left: 16.0 })
                .align_y(Alignment::Center)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.input)),
                    border: Border { color: p.input_border, width: 1.0, radius },
                    text_color: Some(p.muted),
                    ..Default::default()
                }),
        );
    }
    if !c.staged.is_empty() {
        let limit = place.map_or(dissent_ui_model::format::DEFAULT_LIMIT, |p| p.upload_limit);
        let mut chips = IRow::new().spacing(8);
        for (i, f) in c.staged.iter().enumerate() {
            chips = chips.push(attachments::chip(f, limit, i, look));
        }
        let mut staged = column![scrollable(chips).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(4).scroller_width(4))).style(style::scroll::default)].spacing(4);
        if c.staged.iter().any(|f| f.size.is_some_and(|s| s > dissent_ui_model::format::RELEASED_LIMIT)) {
            staged = staged.push(text(dissent_ui_model::format::OLDER_VERSIONS_NOTE).size(11).style(style::text::faint));
        }
        let radius = if c.reply.is_some() { border::Radius::from(0.0) } else { top_radius };
        stack_col = stack_col.push(container(staged).padding([8, 12]).width(Length::Fill).style(move |_| container::Style {
            background: Some(Background::Color(p.elevated)),
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius },
            ..Default::default()
        }));
    }
    let placeholder = match target {
        Target::Channel { .. } => format!("Message #{}", place.map_or("", |p| p.title.as_str())),
        Target::Dm { .. } => format!("Message @{}", place.map_or("", |p| p.title.as_str())),
        Target::Group { .. } => format!("Message {}", place.map_or("", |p| p.title.as_str())),
    };
    let escape = c.mention.is_some() || c.reply.is_some();
    let editor = text_editor(&c.content)
        .id(composer_id())
        .placeholder(placeholder)
        .on_action(Msg::Edit)
        .key_binding(composer::bindings(c.mention.is_some(), escape, Msg::Key))
        .padding([11, 12])
        .size(16)
        .line_height(LineHeight::Absolute(LH_BODY.into()))
        .height(Length::Shrink)
        // The editor's height limits apply to its text, inside the padding: one 22 px line and 11 px above and below
        // make the 44 px field.
        .max_height(160.0 - 22.0)
        .style(|t: &Theme, s| {
            let mut st = style::input::editor(t, s);
            st.background = Background::Color(Color::TRANSPARENT);
            st.border = Border::default();
            st.placeholder = Palette::of(t).muted;
            st.value = Palette::of(t).text;
            st
        });
    let lg = |icon: Icon, msg: Msg| icon_btn(&kit.icons, icon, 24.0, msg);
    let glyph = kit.icons.themed(Icon::SendHorizontal, 24.0, |p| p.accent_text).style(|t: &Theme, s| svg::Style {
        color: Some(if matches!(s, svg::Status::Hovered) { Color::WHITE } else { Palette::of(t).accent_text }),
    });
    let send = button(container(glyph).center(32))
        .padding(0)
        .width(32)
        .height(32)
        .style(|t: &Theme, s| {
            let p = Palette::of(t);
            let mut st = style::button::icon(t, s);
            if matches!(s, button::Status::Hovered | button::Status::Pressed) {
                st.background = Some(Background::Color(p.accent));
            }
            st
        })
        .on_press(Msg::Key(composer::Key2::Send));
    let radius = if has_top { border::Radius { top_left: 0.0, top_right: 0.0, bottom_right: 8.0, bottom_left: 8.0 } } else { border::Radius::from(8.0) };
    let field = container(
        row![
            container(lg(Icon::Plus, Msg::Attach)).padding([6, 0]),
            editor,
            container(lg(Icon::Smile, Msg::ComposerPicker(!state.composer_picker))).padding([6, 0]),
            container(send).padding([6, 0]),
        ]
        .align_y(Alignment::End),
    )
    .padding(Padding { top: 4.0, right: 8.0, bottom: 4.0, left: 12.0 })
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(p.input)),
        border: Border { color: p.input_border, width: 1.0, radius },
        ..Default::default()
    });
    stack_col = stack_col.push(field);
    if let Some(left) = state.slowmode_left(super::now_ms()) {
        stack_col = stack_col.push(container(text(format!("Slowmode: you can send again in {left} s")).size(11).style(style::text::faint)).padding([4, 4]));
    } else if let Some(s) = place.map(|p| p.slowmode_s).filter(|s| *s > 0) {
        stack_col = stack_col.push(container(text(format!("Slowmode is on: one message every {s} s")).size(11).style(style::text::faint)).padding([4, 4]));
    }
    container(stack_col).padding(Padding { top: 0.0, right: 8.0, bottom: 8.0, left: 8.0 }).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_rows_sit_closer_than_cozy_ones() {
        assert_eq!(row_padding(Density::Cozy, true), (19.0, 2.0));
        assert_eq!(row_padding(Density::Cozy, false), (2.0, 2.0));
        assert_eq!(row_padding(Density::Compact, true), (11.0, 1.0));
        assert_eq!(row_padding(Density::Compact, false), (1.0, 1.0));
    }

    #[test]
    fn a_person_with_a_loaded_picture_shows_it_and_others_show_initials() {
        let images = super::super::shots::avatar_cache();
        let mut place = PlaceInfo::default();
        place.avatars.insert("maya".into(), "maya.png".into());
        place.avatars.insert("lea".into(), "not-loaded-yet.png".into());
        let faces = Faces { place: Some(&place), images: Some(&images) };
        assert!(faces.pic("maya").is_some(), "a loaded picture shows");
        assert!(faces.pic("lea").is_none(), "initials until the picture loads");
        assert!(faces.pic("jonas").is_none(), "initials for someone with no picture");
        assert!(Faces { place: Some(&place), images: None }.pic("maya").is_none(), "no cache, initials");
    }
}
