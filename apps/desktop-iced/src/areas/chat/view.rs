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
use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{column, container, image, lazy, mouse_area, pin, row, stack, Column, Row as IRow, Space};
use iced::{border, Alignment, Color, Element, Length, Padding};

use super::attachments::Look;
use super::item::Item;
use super::overhang::Overhang;
use super::rich::{self, Link, OnLink};
use super::target::Target;
use super::{attachments, composer, composer_id, edit_id, invite, Msg, PlaceInfo, State};
use crate::ui::atoms::{self, button_with, emoji as emoji_text, italic, label, rich_at, run, run_in, scroll, scroll_x, surface, ButtonKind, IconButton, Scale, Surface, TipPosition, Tone, Typeset, Weight};
use crate::ui::atoms::avatar::hue_of;
use crate::ui::palette::oklch;
use crate::ui::organisms::menu::{self, Entry, Item as MenuItem};
use crate::ui::molecules::{avatar_group, empty_state, labelled_rule, search_field, Face};
use crate::ui::palette::hex_color;
use crate::ui::organisms::popover;
use crate::ui::{Align, Avatar, AvatarSize, Icon, ImageCache, ImageKind, Icons, Kit, Mode, Palette, Pill, Placement, Side};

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

/// `.icon-btn`: a 32 px square with a muted glyph that lights up on hover.
fn icon_btn<'a>(icons: &Icons, icon: Icon, glyph: f32, msg: Msg) -> iced::widget::Button<'a, Msg> {
    IconButton::new(icons, icon, ButtonKind::Icon).glyph(icons, icon, glyph, |p| p.muted).on_press(msg).into_button()
}

/// `.icon-btn.on`: pressed, on the selected fill.
fn icon_btn_on<'a>(icons: &Icons, icon: Icon, glyph: f32, on: bool, msg: Msg) -> iced::widget::Button<'a, Msg> {
    let ink: fn(&Palette) -> Color = if on { |p| p.text_strong } else { |p| p.muted };
    IconButton::new(icons, icon, ButtonKind::IconToggle { on }).glyph(icons, icon, glyph, ink).on_press(msg).into_button()
}

fn icon_button<'a>(icons: &Icons, icon: Icon, msg: Msg) -> iced::widget::Button<'a, Msg> {
    icon_btn(icons, icon, 16.0, msg)
}

/// A 1 px rule, a bar or a tint in a colour of the look.
fn fill(c: Color) -> Surface {
    Surface::Block(c, 0.0)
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
    /// The app's decoded pictures, where people's avatars are (the shell loads them); `None` shows initials.
    pub images: Option<&'a ImageCache>,
    /// A direct conversation or group may be called from here: no call of it is on screen already.
    pub calls: bool,
}

impl Default for Chrome<'_> {
    fn default() -> Self {
        Self { header: true, members_open: None, images: None, calls: false }
    }
}

/// The id the header's More menu is kept under, among the message menus (no message has it).
pub(super) const HEADER_MENU: &str = "\u{0}header";
/// The composer's "+" menu: Upload a File, Create Poll.
pub(super) const COMPOSER_MENU: &str = "\u{0}composer";

/// A header button with its tooltip below it (`tipSide="bottom"`).
fn tip<'a>(el: impl Into<Element<'a, Msg>>, label: String) -> Element<'a, Msg> {
    atoms::tip(el, label, TipPosition::Bottom)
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
        Avatar::new(root, name).picture(self.pic(root)).decoration(self.images.and_then(|c| c.decoration_of(root, AvatarSize::Xl)))
    }
}

/// The pane with no app around it: what [`State::view`] shows, and what the screenshot tests render.
pub fn pane<'a>(state: &'a State, kit: &'a Kit, chrome: Chrome<'a>) -> Element<'a, Msg> {
    let Some(target) = state.open() else {
        return container(label("Pick a conversation", Scale::Body).tone(Tone::Muted)).center(Length::Fill).into();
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
                row![label(e.to_string(), Scale::Ui).tone(Tone::Danger).width(Length::Fill), icon_button(&kit.icons, Icon::X, Msg::DismissError)]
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
    let base: Element<'a, Msg> = surface(main, Surface::Tinted(p.chat)).width(Length::Fill).height(Length::Fill).into();
    if !state.dropping {
        return base;
    }
    let hint = surface(label("Drop files to attach them", Scale::Head).weight(Weight::Semibold).tone(Tone::Strong), Surface::Dialog).padding(24);
    stack![base, surface(hint, Surface::Scrim).center(Length::Fill)].into()
}

/// The pane's header alone, for the shell to span over the pane and the right column; `None` when `chrome` hides it
/// or nothing is open.
pub fn pane_header<'a>(state: &'a State, kit: &'a Kit, chrome: Chrome<'a>) -> Option<Element<'a, Msg>> {
    let target = state.open().filter(|_| chrome.header)?;
    Some(header(state, target, Faces { place: state.place(), images: chrome.images }, chrome, kit))
}

/// The two first members of a group, overlapping (`GroupTitle`).
fn pair<'a>(members: &'a [(String, String)], faces: Faces<'a>) -> Element<'a, Msg> {
    let face = |i: usize| members.get(i).map(|(id, name)| Face { seed: id, name, picture: faces.pic(id) });
    avatar_group([face(0), face(1)], false, |p| p.chat)
}

/// `.chat-header`: the title, the channel's tools and the search, 56 px with a 1 px line under it.
fn header<'a>(state: &'a State, target: &'a Target, faces: Faces<'a>, chrome: Chrome<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let place = faces.place;
    let p = kit.palette();
    let title = place.map_or("", |p| p.title.as_str());
    let name = label(title.to_string(), Scale::Body).line_height(LineHeight::Absolute(19.0.into())).weight(Weight::Semibold).color(p.text_strong);
    let mut head = IRow::new().spacing(8).align_y(Alignment::Center);
    match target {
        Target::Channel { .. } => head = head.push(kit.icons.themed(Icon::Hash, 24.0, |p| p.muted)).push(name),
        Target::Dm { peer } => head = head.push(faces.avatar(peer, title).size(AvatarSize::Sm)).push(name),
        Target::Group { .. } => {
            let members = place.map_or(&[][..], |p| p.group.as_slice());
            let n = members.len();
            head = head
                .push(pair(members, faces))
                .push(name)
                .push(label(format!("{n} member{}", if n == 1 { "" } else { "s" }), Scale::Meta).color(p.muted))
                .push(surface(label("Members only", Scale::Meta).weight(Weight::Semibold), Surface::Pill(Pill::Success)).padding([3, 8]));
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
    let hint = if target.is_channel() { "Search".to_string() } else { format!("Search {title}") };
    let search = search_field(&kit.icons, &hint, &state.filter, Msg::Filter);
    let bar = row![head, Space::new().width(Length::Fill), tools, container(search).padding(Padding { left: 4.0, ..Padding::ZERO })]
        .spacing(8)
        .align_y(Alignment::Center)
        .height(55)
        .padding(Padding { left: 16.0, right: 8.0, ..Padding::ZERO });
    column![bar, surface(Space::new(), fill(p.border)).width(Length::Fill).height(1)].into()
}

fn pins<'a>(state: &'a State, place: Option<&'a PlaceInfo>) -> Element<'a, Msg> {
    let ids = place.map_or(&[][..], |p| p.pinned.as_slice());
    let mut col = Column::new().spacing(4).push(label("Pinned messages", Scale::Caption).weight(Weight::Semibold).tone(Tone::Muted));
    if ids.is_empty() {
        col = col.push(label("No pinned messages", Scale::Ui).tone(Tone::Muted));
    }
    for id in ids {
        let shown = state.find(id).map_or_else(|| "A message from further back".to_string(), |m| m.text.chars().take(120).collect());
        let place = state.open().map(Target::place);
        let jump = place.map(|place| Msg::JumpTo(links::MessageLink { place, message_id: id.clone() }));
        col = col.push(button_with(label(shown, Scale::Ui), ButtonKind::Ghost).width(Length::Fill).on_press_maybe(jump));
    }
    container(surface(col, Surface::Menu).padding(12).width(Length::Fill)).padding([8, 16]).into()
}

/// Everything a message body's look depends on, as `lazy`'s dependency.
#[derive(Hash)]
struct Dep {
    id: u64,
    version: u64,
    start: bool,
    revealed: Vec<u32>,
    pictures: Vec<bool>,
    /// What each file's progress line shows of its meter (speed, stall), so the line moves while the text does not.
    live: Vec<(u64, u64)>,
    name: String,
    mode: Mode,
}

/// `.welcome`: the start of a conversation. A channel: the round `#`, "Welcome to #name!" and a line. A person: their
/// avatar, name and tag. A group: its members' faces.
fn welcome<'a>(target: &'a Target, faces: Faces<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let place = faces.place;
    let p = kit.palette();
    let title = place.map_or("", |p| p.title.as_str());
    let h2 = |s: String| label(s, Scale::Title).line_height(LineHeight::Absolute(30.0.into())).weight(Weight::Bold).color(p.text_strong);
    let muted = |s: String| label(s, Scale::Body).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted);
    let col = match target {
        Target::Channel { .. } => column![
            surface(kit.icons.themed(Icon::Hash, 36.0, |p| p.text_strong), Surface::Block(p.elevated, 34.0)).center(68),
            Space::new().height(12),
            h2(format!("Welcome to #{title}!")),
            Space::new().height(4),
            muted(format!("This is the start of the #{title} channel.")),
        ],
        Target::Dm { peer } => column![
            faces.avatar(peer, title).size(AvatarSize::Xl),
            Space::new().height(12),
            h2(title.to_string()),
            label(format!("{title}·{}", dissent_ui_model::people::short_address(peer)), Scale::Body).weight(Weight::Mono).color(p.muted),
            Space::new().height(4),
            muted("This conversation goes straight between your devices. Nobody in between keeps a copy.".into()),
        ],
        Target::Group { .. } => {
            let members = place.map_or(&[][..], |p| p.group.as_slice());
            let faces = IRow::with_children(members.iter().map(|(id, name)| {
                surface(faces.avatar(id, name).custom_px(56.0, 17.0), Surface::Block(p.chat, 32.0)).padding(4).into()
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

fn timeline<'a>(state: &'a State, target: &'a Target, faces: Faces<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let place = faces.place;
    let Some(tl) = state.timeline() else { return Column::new().height(Length::Fill).into() };
    if !tl.loaded() {
        return container(label("Loading messages…", Scale::Body).tone(Tone::Muted)).center(Length::Fill).into();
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
            container(row![kit.icons.themed(Icon::Loader2, 16.0, |p| p.muted), label("Loading older messages", Scale::Meta).tone(Tone::Muted)].spacing(8).align_y(Alignment::Center))
                .center_x(Length::Fill)
                .padding([8, 0])
                .into(),
        );
    } else if tl.capped && !tl.history_start {
        children.push(container(label(format!("Showing the newest {HISTORY_CAP} messages."), Scale::Meta).tone(Tone::Faint)).center_x(Length::Fill).padding([8, 0]).into());
    }
    if tl.history_start && !searching {
        children.push(welcome(target, faces, kit));
    }
    if all.is_empty() {
        let icon = if target.is_channel() { Icon::Hash } else { Icon::MessageCircle };
        children.push(empty_state(&kit.icons, icon, "No messages yet", "Say hello."));
    } else if shown.is_empty() {
        children.push(empty_state(&kit.icons, Icon::Search, "No matches", format!("No messages match \"{}\".", state.filter.trim())));
    }
    let p = kit.palette();
    for r in rows {
        let el: Element<'a, Msg> = match r {
            Row::Day { label, .. } => divider(label, p.muted, p.border_strong, Padding { top: 24.0, right: 16.0, bottom: 8.0, left: 16.0 }),
            Row::NewMessages { .. } => divider("New messages".into(), p.accent_text, p.accent_text, Padding { top: 8.0, right: 16.0, bottom: 8.0, left: 16.0 }),
            Row::Notice { index } | Row::System { index } => {
                let m = all[index_of[index]];
                container(label(m.notice.clone().unwrap_or_else(|| m.text.clone()), Scale::Sm).tone(Tone::Muted))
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
    // `scroll` sets the direction (and the kit's look) first.
    let list = scroll(column)
        .id(state.list.clone())
        .anchor_bottom()
        .on_scroll(Msg::Scrolled)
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
    container(labelled_rule(label, color, line)).padding(pad).into()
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
        pin(surface(Space::new(), fill(p.border_strong)).width(32).height(2)).x(36).y(11),
        pin(surface(Space::new(), fill(p.border_strong)).width(2).height(13)).x(36).y(11),
    ]
    .width(gutter)
    .height(24);
    let mut line = IRow::new().spacing(6).align_y(Alignment::Center).push(connector);
    if missing {
        let why = if r.locked { "Original message is encrypted" } else { "Original message was deleted" };
        line = line.push(italic(why, Scale::Sm, Weight::Medium).color(p.muted));
    } else {
        let seed = if r.author.is_empty() { r.author_name.as_str() } else { r.author.as_str() };
        let who = if r.author_name.is_empty() { "unknown".to_string() } else { r.author_name.clone() };
        let snippet: String = r.text.as_deref().map(dissent_ui_model::markdown::markdown_plain).unwrap_or_default().lines().next().unwrap_or("").to_string();
        line = line
            .push(faces.avatar(seed, &r.author_name).size(AvatarSize::Xs))
            .push(label(who, Scale::Sm).weight(Weight::Medium).color(p.text).wrapping(Wrapping::None))
            .push(label(snippet, Scale::Sm).weight(Weight::Medium).color(p.muted).wrapping(Wrapping::None));
    }
    let jump = (!r.id.is_empty()).then(|| Msg::JumpTo(links::MessageLink { place: here.clone(), message_id: r.id.clone() }));
    button_with(container(line).height(22).clip(true), ButtonKind::Bare).padding(Padding { bottom: 2.0, ..Padding::ZERO }).width(Length::Fill).on_press_maybe(jump).into()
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
    let live: Vec<(u64, u64)> = m.attachments.iter().map(|a| state.meters.live(&a.id, state.meter_now).key()).collect();
    let dep = Dep { id: key_of(&m.id), version: m.version(), start, revealed, pictures, live, name: name.to_string(), mode: kit.mode };
    let editing = state.editing.as_ref().filter(|(id, _)| *id == m.id);
    let hovered = state.hovered.as_deref() == Some(m.id.as_str());
    let menu_open = state.menu_for(&m.id).is_some();
    let picker_open = state.picker.as_deref() == Some(m.id.as_str());
    let real = !m.id.starts_with("local-") && !m.deleted;
    let here = target.place();

    let mut col = Column::new().width(Length::Fill);
    if editing.is_none() {
        let pics = &state.pictures;
        let look = Look { p, icons: &kit.icons, meters: Some((&state.meters, state.meter_now)) };
        col = col.push(lazy(dep, move |dep: &Dep| body(m, &dep.name, dep.start, &dep.revealed, pics, look)));
    } else if let Some((_, c)) = editing {
        if start {
            col = col.push(head(m, name, p));
        }
        col = col.push(
            column![
                atoms::text_area(&c.content)
                    .id(edit_id())
                    .on_action(Msg::EditAction)
                    .key_binding(composer::bindings(false, true, false, Msg::EditKey))
                    .padding([10, 12])
                    .size(14)
                    .line_height(LineHeight::default())
                    .height(Length::Shrink),
                row![
                    button_with(label("Save", Scale::Sm).weight(Weight::Semibold), ButtonKind::Primary).padding([7, 12]).on_press(Msg::EditKey(composer::Key2::Send)),
                    button_with(label("Cancel", Scale::Sm).weight(Weight::Semibold), ButtonKind::Outline).padding([7, 12]).on_press(Msg::EditKey(composer::Key2::Escape)),
                    label("Enter to save · Esc to cancel", Scale::Meta).tone(Tone::Faint),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .padding(Padding { top: 4.0, ..Padding::ZERO }),
        );
    }
    if let Some(x) = extras(state, m, hovered, kit, faces.images) {
        col = col.push(x);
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
        container(label(clock_label(m.ms as i64, &chrono::Local, Locale::EnUs), Scale::Tiny).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted).wrapping(Wrapping::None))
            .align_right(Length::Fill)
            .padding(Padding { right, ..Padding::ZERO })
            .into()
    } else {
        Space::new().into()
    };
    let mention = m.mentions_me || m.mentions_everyone;
    let mut line = IRow::new();
    let gutter_left = if mention {
        line = line.push(surface(Space::new(), fill(p.accent)).width(3).height(Length::Fill));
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
    // The toolbar stays while its reaction picker is open: the picker floats from its button.
    let bar = ((hovered || menu_open || picker_open) && real && editing.is_none()).then(|| toolbar(state, place, m, kit));
    let row_el = Overhang::new(surface(inner, Surface::Tinted(bg)).width(Length::Fill), bar, 16.0, -16.0);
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
    let face = Avatar::new(&m.author, name).picture(pic).decoration(images.and_then(|c| c.decoration_of(&m.author, AvatarSize::Lg))).size(AvatarSize::Lg);
    let look = Look { p, icons: &kit.icons, meters: None };
    let content = body(m, name, true, &[], &super::pictures::Pictures::default(), look).map(|_| ());
    let (_, pad) = row_padding(Density::Cozy, false);
    let line = IRow::new().push(container(container(face).padding(Padding { left: 16.0, ..Padding::ZERO })).width(gutter_w(Density::Cozy))).push(content);
    container(line).width(Length::Fill).padding(Padding { top: pad, bottom: pad, left: 0.0, right: MSG_RIGHT }).into()
}

/// `.msg-head`: the author's name in their colour, and the time.
fn head<'a>(m: &Item, name: &str, p: &'static Palette) -> Element<'a, Msg> {
    let who = if name.is_empty() { "unknown".to_string() } else { name.to_string() };
    row![
        label(who, Scale::Body).line_height(LineHeight::Absolute(LH_BODY.into())).weight(Weight::Medium).color(author_color(&m.author)).wrapping(Wrapping::None),
        label(head_stamp_label(m.ms as i64, &chrono::Local, Locale::EnUs), Scale::Caption).color(p.muted).wrapping(Wrapping::None),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

/// Whether a message's text is drawn gray: a send on its way (shown before the engine lists it, or listed but not yet
/// sent) or one waiting for its recipients to come online. Sent, it is drawn in the normal ink.
pub(super) fn faint(m: &Item) -> bool {
    m.local.is_some() || m.pending || m.delivery == "queued"
}

/// The part of a message that is laid out once per change: header, text, link previews and files.
fn body(m: &Item, name: &str, start: bool, revealed: &[u32], pics: &super::pictures::Pictures, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    let mut col = Column::new().width(Length::Fill);
    if start {
        col = col.push(head(m, name, p));
    }
    let faint = faint(m);
    let files = !m.attachments.is_empty() && !m.deleted;
    let content: Option<Element<'static, Msg>> = if m.deleted {
        Some(italic("message deleted", Scale::Body, Weight::Regular).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted).into())
    } else if m.locked {
        let why = if m.before_join { "🔒 Sent before you joined" } else { "🔒 This message is waiting for a key" };
        Some(label(why, Scale::Body).line_height(LineHeight::Absolute(LH_BODY.into())).color(p.muted).into())
    } else if m.poll.is_some() {
        // A poll's question is on its card (see `extras`).
        None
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
            col = col.push(column![content, label("(edited)", Scale::Meta).color(p.muted)]);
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
        c = c.push(label(e.site.clone(), Scale::Meta).color(p.text));
    }
    c = c.push(
        button_with(label(e.title.clone(), Scale::Body).line_height(LineHeight::Absolute(LH_BODY.into())).weight(Weight::Semibold).color(p.link), ButtonKind::Bare)
            .padding(0)
            .on_press(Msg::Link(m.id.clone(), Link::Url(e.url.clone()))),
    );
    if let Some(d) = &e.description {
        c = c.push(label(d.clone(), Scale::Ui).line_height(LineHeight::Absolute(20.0.into())).color(p.text));
    }
    if let Some(h) = e.image.as_ref().and_then(|path| pics.get(&super::pictures::Source::Sealed(path.into()))) {
        c = c.push(container(iced::widget::image(h.clone()).content_fit(iced::ContentFit::ScaleDown).border_radius(4)).max_width(400));
    }
    let accent = e
        .theme
        .as_deref()
        .and_then(|t| u32::from_str_radix(t.trim_start_matches('#'), 16).ok())
        .map_or(p.border, hex_color);
    surface(
        row![
            surface(Space::new(), fill(accent)).width(4).height(Length::Fill),
            container(c).padding(Padding { top: 12.0, right: 16.0, bottom: 16.0, left: 12.0 }).width(Length::Fill),
        ]
        .height(Length::Shrink),
        Surface::Block(p.sidebar, 4.0),
    )
    .max_width(432)
    .clip(true)
    .into()
}

/// Parts of a message that change outside its version: invite cards, message links, delivery state, reactions.
fn extras<'a>(state: &'a State, m: &'a Item, hovered: bool, kit: &'a Kit, images: Option<&'a ImageCache>) -> Option<Element<'a, Msg>> {
    let p = kit.palette();
    let mut col = Column::new().spacing(4);
    let mut any = false;
    if let Some(poll) = m.poll.as_ref().filter(|_| !m.deleted && !m.locked) {
        any = true;
        let me = state.place().map_or("", |p| p.me.as_str());
        col = col.push(super::poll::card(m, poll, &state.poll_cards, me, super::now_ms(), kit));
    }
    if !m.deleted && !m.locked {
        for link in links::invite_links(&m.text) {
            any = true;
            col = col.push(invite::card(&state.invites, &link, &kit.icons, images));
        }
        for l in links::message_links(&m.text) {
            any = true;
            col = col.push(
                button_with(row![kit.icons.themed(Icon::ArrowRight, 14.0, |p| p.link), label("Jump to message", Scale::Sm).tone(Tone::Link)].spacing(6).align_y(Alignment::Center), ButtonKind::Outline)
                    .padding([2, 6])
                    .on_press(Msg::JumpTo(l)),
            );
        }
    }
    let note = |icon: Icon, line: String, color: Color| -> IRow<'a, Msg> {
        row![kit.icons.view(icon, 16.0, color), italic(line, Scale::Meta, Weight::Regular).line_height(LineHeight::Absolute(16.0.into())).color(color)]
            .spacing(4)
            .align_y(Alignment::Center)
    };
    // A send on its way shows in gray (see `body`), with no note of its own.
    if m.failed() {
        any = true;
        let reason = m.failed_reason.as_deref().map_or_else(|| "Not delivered.".to_string(), |r| format!("Not delivered: {r}."));
        let mut r = note(Icon::CircleAlert, reason, p.danger_text);
        if m.retryable {
            r = r.push(button_with(label("Retry", Scale::Meta), ButtonKind::Link).padding(0).on_press(Msg::Retry(m.id.clone())));
        }
        col = col.push(r);
    } else if m.delivery == "queued" {
        any = true;
        let line = match state.open() {
            Some(Target::Dm { .. }) => format!("{} is offline. Dissent will deliver this when they're back.", state.place().map_or("They", |p| p.title.as_str())),
            _ => "Waiting for a member to come online".to_string(),
        };
        col = col.push(note(Icon::Clock, line, p.muted));
    }
    if !m.reactions.is_empty() && !m.deleted {
        any = true;
        let mut r = IRow::new().spacing(4).align_y(Alignment::Center);
        for re in &m.reactions {
            let mine = re.me;
            // The emoji font draws its glyphs above the line's middle; 2 px down lines them up with the count.
            let glyph = container(emoji_text(re.emoji.clone(), 15.0)).padding(Padding { top: 2.0, ..Padding::ZERO });
            let face = row![glyph, label(re.count.to_string(), Scale::Sm).weight(Weight::Medium)].spacing(6).align_y(Alignment::Center);
            // Centred in the 24 px chip, as the add-reaction chip beside it is; the button alone keeps its content at the top.
            let chip = button_with(container(face).center_y(24), ButtonKind::Reaction { mine })
                .padding(Padding { top: 0.0, right: 8.0, bottom: 0.0, left: 6.0 })
                .height(24)
                .on_press(Msg::React(m.id.clone(), re.emoji.clone()));
            r = r.push(atoms::tip(chip, re.names.join(", "), TipPosition::Top));
        }
        if hovered {
            r = r.push(
                button_with(container(kit.icons.themed(Icon::SmilePlus, 16.0, |p| p.muted)).center_y(24), ButtonKind::ReactionAdd)
                    .padding([0, 8])
                    .height(24)
                    .on_press(Msg::Picker(Some(m.id.clone()))),
            );
        }
        col = col.push(container(r).padding(Padding { top: 4.0, ..Padding::ZERO }));
    }
    any.then(|| col.into())
}

pub(super) fn can_delete(place: Option<&PlaceInfo>, m: &Item, target_channel: bool) -> bool {
    place.is_some_and(|p| p.me == m.author || (target_channel && p.moderator))
}

/// `.msg-actions`: reply, react, edit, delete and More, on the elevated surface with a strong edge.
fn toolbar<'a>(state: &'a State, place: Option<&'a PlaceInfo>, m: &'a Item, kit: &'a Kit) -> Element<'a, Msg> {
    let mine = state.is_mine(m);
    let mut r = IRow::new().spacing(0).align_y(Alignment::Center);
    r = r.push(icon_button(&kit.icons, Icon::Reply, Msg::Reply(m.id.clone())));
    let react = icon_button(&kit.icons, Icon::SmilePlus, Msg::Picker(Some(m.id.clone())));
    let picking = state.picker.as_deref() == Some(m.id.as_str());
    let id = m.id.clone();
    let panel = picking.then(|| picker(state, move |e| Msg::React(id.clone(), e), kit));
    // Below the button, flipping above when the window has no room under it; it floats over the rows.
    r = r.push(popover(react, panel, Placement::Side { side: Side::Below, align: Align::End, gap: 4.0 }, Msg::Picker(None)));
    // A poll is not edited: its author ends it instead.
    if mine && state.editable(m) {
        r = r.push(icon_button(&kit.icons, Icon::Pencil, Msg::StartEdit(m.id.clone())));
    }
    if can_delete(place, m, state.open().is_some_and(Target::is_channel)) {
        r = r.push(icon_button(&kit.icons, Icon::Trash2, Msg::AskDelete(m.id.clone())));
    }
    let more = icon_button(&kit.icons, Icon::Ellipsis, Msg::OpenMenu(m.id.clone(), None));
    r = r.push(menu::dropdown(more, state.button_menu_for(&m.id), &kit.icons, Placement::BELOW, Msg::MenuNav));
    let bar = surface(r, Surface::Toolbar).padding(1);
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
    if state.is_mine(m) && state.editable(m) {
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

/// `.emoji-picker`: a search field over an 8-wide grid of 36 px cells, a popover panel. `pick` says what a chosen
/// emoji does.
fn picker<'a>(state: &'a State, pick: impl Fn(String) -> Msg, kit: &'a Kit) -> Element<'a, Msg> {
    let found = if state.picker_query.trim().is_empty() { emoji::EMOJI.iter().map(|(e, _)| *e).collect() } else { emoji::search_emoji(&state.picker_query) };
    let mut grid = Column::new();
    for chunk in found.chunks(8) {
        let mut r = IRow::new();
        for e in chunk {
            r = r.push(button_with(container(emoji_text(*e, 21.0)).center(36), ButtonKind::Icon).padding(0).width(36).height(36).on_press(pick((*e).to_string())));
        }
        grid = grid.push(r);
    }
    if found.is_empty() {
        grid = grid.push(container(label("No emoji found", Scale::Sm).tone(Tone::Muted)).padding(8));
    }
    surface(
        column![
            row![
                atoms::input("Search emoji", &state.picker_query).on_input(Msg::PickerQuery).size(13).line_height(LineHeight::default()).padding([7, 8]),
                icon_button(&kit.icons, Icon::X, Msg::Picker(None))
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            scroll(grid).height(Length::Shrink),
        ]
        .spacing(8),
        Surface::Menu,
    )
    .padding(8)
    .width(304)
    .max_height(340)
    .into()
}

/// `.typing-row`: always 20 px, so the list does not jump; three dots and the names in bold while someone types.
fn typing_line<'a>(state: &'a State) -> Element<'a, Msg> {
    let names = state.typers();
    let mut r = IRow::new().spacing(8).align_y(Alignment::Center);
    if !names.is_empty() {
        let dot = || atoms::dot(5.0, |p| p.muted);
        let spans: Vec<iced::widget::text::Span<'static, (), iced::Font>> = typing_parts(names)
            .into_iter()
            .map(|p| match p {
                Part::Text(t) => run(t),
                Part::Name(n) => run_in(n, Weight::Semibold),
            })
            .collect();
        let line = rich_at(spans, Scale::Meta).tone(Tone::Muted).on_link_click(|_: ()| -> Msg { unreachable!("typing names have no links") });
        r = r.push(row![dot(), dot(), dot()].spacing(3)).push(line);
    }
    container(r).height(20).padding([0, 16]).align_y(Alignment::Center).into()
}

fn composer_view<'a>(state: &'a State, target: &Target, place: Option<&'a PlaceInfo>, kit: &'a Kit) -> Element<'a, Msg> {
    let c = &state.composer;
    let p = kit.palette();
    let look = Look { p, icons: &kit.icons, meters: None };
    let mut stack_col = Column::new();
    let has_top = c.reply.is_some() || c.editing.is_some() || !c.staged.is_empty();
    let top_radius = border::Radius { top_left: 8.0, top_right: 8.0, bottom_right: 0.0, bottom_left: 0.0 };
    if let Some(list) = &c.mention {
        let mut rows = Column::new();
        for (i, cand) in list.rows.iter().enumerate() {
            let mut who = row![label(cand.label.clone(), Scale::Ui)].spacing(6).align_y(Alignment::Center);
            if let Some(h) = &cand.handle {
                who = who.push(label(format!("@{h}"), Scale::Caption).tone(Tone::Faint));
            }
            let selected = i == list.selected;
            rows = rows.push(button_with(who, ButtonKind::MenuRow { highlighted: selected, danger: false }).width(Length::Fill).padding([6, 8]).on_press(Msg::PickMention(i)));
        }
        stack_col = stack_col.push(container(surface(rows, Surface::Menu).padding(6)).padding(Padding { bottom: 8.0, ..Padding::ZERO }));
    }
    let bar = match (&c.editing, &c.reply) {
        (Some(_), _) => Some((vec![run_in("Editing message", Weight::Semibold).color(p.text), run(" · Enter to save, Esc to cancel")], Msg::Key(composer::Key2::Escape))),
        (None, Some(r)) => Some((vec![run("Replying to "), run_in(r.author_name.clone(), Weight::Semibold).color(p.text)], Msg::CancelReply)),
        (None, None) => None,
    };
    if let Some((spans, cancel)) = bar {
        let spans: Vec<iced::widget::text::Span<'static, (), iced::Font>> = spans;
        let line = rich_at(spans, Scale::Sm).color(p.muted).on_link_click(|_: ()| -> Msg { unreachable!("no links") });
        let radius = top_radius;
        stack_col = stack_col.push(
            surface(
                row![container(line).width(Length::Fill), icon_button(&kit.icons, Icon::X, cancel)].align_y(Alignment::Center),
                Surface::OutlinedCorners(p.input, radius, p.input_border),
            )
            .height(32)
            .padding(Padding { top: 0.0, right: 4.0, bottom: 0.0, left: 16.0 })
            .align_y(Alignment::Center),
        );
    }
    if !c.staged.is_empty() {
        let limit = place.map_or(dissent_ui_model::format::DEFAULT_LIMIT, |p| p.upload_limit);
        let mut chips = IRow::new().spacing(8);
        for (i, f) in c.staged.iter().enumerate() {
            chips = chips.push(attachments::chip(f, limit, i, look));
        }
        let mut staged = column![scroll_x(chips, 4.0)].spacing(4);
        if c.staged.iter().any(|f| f.size.is_some_and(|s| s > dissent_ui_model::format::RELEASED_LIMIT)) {
            staged = staged.push(label(dissent_ui_model::format::OLDER_VERSIONS_NOTE, Scale::Meta).tone(Tone::Faint));
        }
        let radius = if c.reply.is_some() || c.editing.is_some() { border::Radius::from(0.0) } else { top_radius };
        stack_col = stack_col.push(surface(staged, Surface::PatchCorners(p.elevated, radius)).padding([8, 12]).width(Length::Fill));
    }
    let placeholder = match target {
        Target::Channel { .. } => format!("Message #{}", place.map_or("", |p| p.title.as_str())),
        Target::Dm { .. } => format!("Message @{}", place.map_or("", |p| p.title.as_str())),
        Target::Group { .. } => format!("Message {}", place.map_or("", |p| p.title.as_str())),
    };
    let escape = c.mention.is_some() || c.reply.is_some() || c.editing.is_some();
    let up_edits = c.editing.is_none() && c.staged.is_empty() && c.content.text().trim().is_empty();
    let editor = atoms::text_area_bare(&c.content)
        .id(composer_id())
        .placeholder(placeholder)
        .on_action(Msg::Edit)
        .key_binding(composer::bindings(c.mention.is_some(), escape, up_edits, Msg::Key))
        .padding([11, 12])
        .size(16)
        .line_height(LineHeight::Absolute(LH_BODY.into()))
        .height(Length::Shrink)
        // The editor's height limits apply to its text, inside the padding: one 22 px line and 11 px above and below
        // make the 44 px field.
        .max_height(160.0 - 22.0);
    let lg = |icon: Icon, msg: Msg| icon_btn(&kit.icons, icon, 24.0, msg);
    let send = IconButton::new(&kit.icons, Icon::SendHorizontal, ButtonKind::AccentIcon)
        .glyph_ink(&kit.icons, Icon::SendHorizontal, 24.0)
        .on_press(Msg::Key(composer::Key2::Send))
        .into_button();
    let radius = if has_top { border::Radius { top_left: 0.0, top_right: 0.0, bottom_right: 8.0, bottom_left: 8.0 } } else { border::Radius::from(8.0) };
    let field = surface(
        row![
            container(menu::dropdown(
                lg(Icon::Plus, Msg::OpenComposerMenu),
                state.button_menu_for(COMPOSER_MENU),
                &kit.icons,
                Placement::Side { side: Side::Above, align: Align::Start, gap: 8.0 },
                Msg::MenuNav,
            ))
            .padding([6, 0]),
            editor,
            container(popover(
                lg(Icon::Smile, Msg::ComposerPicker(!state.composer_picker)),
                state.composer_picker.then(|| picker(state, Msg::InsertEmoji, kit)),
                // Above the button, at the composer's right, over the messages.
                Placement::Side { side: Side::Above, align: Align::End, gap: 8.0 },
                Msg::ComposerPicker(false),
            ))
            .padding([6, 0]),
            container(send).padding([6, 0]),
        ]
        .align_y(Alignment::End),
        Surface::OutlinedCorners(p.input, radius, p.input_border),
    )
    .padding(Padding { top: 4.0, right: 8.0, bottom: 4.0, left: 12.0 })
    .width(Length::Fill);
    stack_col = stack_col.push(field);
    if let Some(left) = state.slowmode_left(super::now_ms()) {
        stack_col = stack_col.push(container(label(format!("Slowmode: you can send again in {left} s"), Scale::Meta).tone(Tone::Faint)).padding([4, 4]));
    } else if let Some(s) = place.map(|p| p.slowmode_s).filter(|s| *s > 0) {
        stack_col = stack_col.push(container(label(format!("Slowmode is on: one message every {s} s"), Scale::Meta).tone(Tone::Faint)).padding([4, 4]));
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
