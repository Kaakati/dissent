//! The messaging area on screen: header, pinned list, the timeline, the typing line and the composer. Its questions
//! (delete, wrong site, download anyway) are kit confirms the app hosts over the window ([`State::layers`]); the message
//! menu is the kit's context menu, at the pointer on a right-click or under the toolbar's "More".
//!
//! Every colour comes from the kit's palette for the current look. Message bodies are `lazy`: a row is laid out again
//! only when its message, its header, its revealed spoilers, its pictures or the look change.

use std::hash::{Hash, Hasher};
use std::rc::Rc;

use dissent_ui_model::emoji;
use dissent_ui_model::history::{rows_for, ListItem, Row, HISTORY_CAP};
use dissent_ui_model::links;
use dissent_ui_model::mentions::MentionRef;
use dissent_ui_model::time::{clock_label, stamp_label, Locale};
use dissent_ui_model::typing::{typing_parts, Part};
use dissent_ui_model::ui_prefs::Density;
use iced::widget::{button, column, container, lazy, mouse_area, row, scrollable, stack, text, text_editor, text_input, Column, Row as IRow};
use iced::{border, Alignment, Background, Color, Element, Length, Theme};

use super::attachments::Look;
use super::item::Item;
use super::rich::{self, Link, OnLink};
use super::target::Target;
use super::{attachments, composer, composer_id, edit_id, InviteCard, Msg, PlaceInfo, State};
use crate::areas::Cx;
use crate::ui::menu::{self, Entry, Item as MenuItem};
use crate::ui::{style, Icon, Icons, Kit, Mode, Palette, Placement};

fn key_of(id: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    h.finish()
}

fn small_button<'a>(label: impl Into<String>, msg: Msg) -> button::Button<'a, Msg> {
    button(text(label.into()).size(13)).padding([2, 6]).style(style::button::ghost).on_press(msg)
}

fn icon_button<'a>(icons: &Icons, icon: Icon, msg: Msg) -> button::Button<'a, Msg> {
    button(icons.themed(icon, 16.0, |p| p.muted)).padding(6).style(style::button::icon).on_press(msg)
}

/// A text colour picked from the palette when drawn.
fn tone(f: fn(&Palette) -> Color) -> impl Fn(&Theme) -> text::Style {
    move |theme| text::Style { color: Some(f(Palette::of(theme))) }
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

pub fn view<'a>(state: &'a State, _cx: &Cx<'a>, kit: &'a Kit) -> Element<'a, Msg> {
    let Some(target) = state.open() else {
        return container(text("Pick a conversation").style(style::text::muted)).center(Length::Fill).into();
    };
    let p = kit.palette();
    let place = state.place();
    let mut main = Column::new().width(Length::Fill).height(Length::Fill);
    main = main.push(header(state, target, place, kit));
    if let Some(e) = state.error() {
        main = main.push(
            container(
                row![text(e.to_string()).style(style::text::danger).width(Length::Fill), icon_button(&kit.icons, Icon::X, Msg::DismissError)]
                    .align_y(Alignment::Center),
            )
            .padding([6, 16]),
        );
    }
    if state.show_pins {
        main = main.push(pins(state, place));
    }
    main = main.push(timeline(state, target, place, kit));
    main = main.push(typing_line(state));
    main = main.push(composer_view(state, target, place, kit));
    let base: Element<'a, Msg> = container(main).style(move |_| style::container::surface(p, p.chat)).width(Length::Fill).height(Length::Fill).into();
    if !state.dropping {
        return base;
    }
    let hint = container(text("Drop files to attach them").size(18).style(style::text::strong)).padding(24).style(style::container::dialog);
    stack![base, container(hint).center(Length::Fill).style(style::container::scrim)].into()
}

fn header<'a>(state: &'a State, target: &Target, place: Option<&'a PlaceInfo>, kit: &'a Kit) -> Element<'a, Msg> {
    let title = place.map_or("", |p| p.title.as_str());
    let mark = if target.is_channel() { Icon::Hash } else { Icon::AtSign };
    let mut r = row![kit.icons.themed(mark, 20.0, |p| p.faint), text(title.to_string()).size(16).font(rich::BOLD).style(style::text::strong).width(Length::Fill)]
        .spacing(8)
        .align_y(Alignment::Center);
    if target.is_channel() {
        let n = place.map_or(0, |p| p.pinned.len());
        let label = if state.show_pins { "Hide pins".to_string() } else { format!("Pinned ({n})") };
        r = r.push(
            button(row![kit.icons.themed(Icon::Pin, 14.0, |p| p.muted), text(label).size(13)].spacing(6).align_y(Alignment::Center))
                .padding([4, 8])
                .style(style::button::ghost)
                .on_press(Msg::TogglePins),
        );
    }
    container(r).padding([10, 16]).into()
}

fn pins<'a>(state: &'a State, place: Option<&'a PlaceInfo>) -> Element<'a, Msg> {
    let ids = place.map_or(&[][..], |p| p.pinned.as_slice());
    let mut col = Column::new().spacing(4);
    if ids.is_empty() {
        col = col.push(text("No pinned messages").style(style::text::muted));
    }
    for id in ids {
        let shown = state.find(id).map_or_else(|| "A message from further back".to_string(), |m| m.text.chars().take(120).collect());
        let place = state.open().map(Target::place);
        let jump = place.map(|place| Msg::JumpTo(links::MessageLink { place, message_id: id.clone() }));
        col = col.push(button(text(shown).size(13)).width(Length::Fill).style(style::button::ghost).on_press_maybe(jump));
    }
    container(container(col).padding(12).width(Length::Fill).style(style::container::card)).padding([0, 16]).into()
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

fn timeline<'a>(state: &'a State, target: &Target, place: Option<&'a PlaceInfo>, kit: &'a Kit) -> Element<'a, Msg> {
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
    let refs: Vec<&ListItem<'_>> = list.iter().collect();
    let now = super::now_ms() as i64;
    let rows = rows_for(&refs, tl.new_from.as_deref(), now, &chrono::Local, Locale::EnUs);

    let mut children: Vec<Element<'a, Msg>> = Vec::with_capacity(rows.len() + 1);
    let top: Element<'a, Msg> = if tl.history_start {
        text(format!("This is the start of {}.", place.map_or("this conversation", |p| p.title.as_str()))).style(style::text::muted).into()
    } else if tl.capped {
        text(format!("Showing the newest {HISTORY_CAP} messages.")).style(style::text::faint).into()
    } else if tl.older.is_some() {
        text("Loading older messages…").style(style::text::faint).into()
    } else {
        text("").into()
    };
    children.push(container(top).padding([8, 16]).into());
    for r in rows {
        let el: Element<'a, Msg> = match r {
            Row::Day { label, .. } => divider(label, |p| p.faint),
            Row::NewMessages { .. } => divider("New messages".into(), |p| p.danger_text),
            Row::Notice { index } | Row::System { index } => {
                container(text(all[index].notice.clone().unwrap_or_else(|| all[index].text.clone())).size(13).style(style::text::muted))
                    .padding([2, 16])
                    .into()
            }
            Row::Message { index, start } => message(state, target, place, all[index], names[index], start, kit),
        };
        children.push(el);
    }
    // A plain column, not `keyed_column`: iced 0.14's keyed column lines old widget state up with new rows by its
    // key search, which goes wrong when a page lands above the rows on screen, and then hands one row's state to a
    // row of another kind (a divider's under a message's `mouse_area`), which panics. A column diffs by position and
    // checks each widget's kind, so a shifted row only lays out again.
    let column = Column::with_children(children).spacing(0).width(Length::Fill);
    scrollable(column)
        .id(state.list.clone())
        .anchor_bottom()
        .on_scroll(Msg::Scrolled)
        .direction(style::scroll::thin())
        .style(style::scroll::default)
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
}

/// The message list alone, for the frame tests.
#[cfg(test)]
pub(super) fn timeline_for_tests<'a>(state: &'a State, kit: &'a Kit) -> Element<'a, Msg> {
    let target = state.open().expect("a conversation is open");
    timeline(state, target, state.place(), kit)
}

fn divider<'a>(label: String, color: fn(&Palette) -> Color) -> Element<'a, Msg> {
    let line = move || {
        container(text("")).height(1).width(Length::Fill).style(move |theme: &Theme| {
            let p = Palette::of(theme);
            style::container::surface(p, color(p).scale_alpha(0.4))
        })
    };
    container(row![line(), text(label).size(12).style(tone(color)), line()].spacing(8).align_y(Alignment::Center)).padding([6, 16]).into()
}

fn message<'a>(state: &'a State, target: &Target, place: Option<&'a PlaceInfo>, m: &'a Item, name: &'a str, start: bool, kit: &'a Kit) -> Element<'a, Msg> {
    let p = kit.palette();
    let revealed = state.revealed.get(&m.id).cloned().unwrap_or_default();
    let pictures: Vec<bool> = m
        .attachments
        .iter()
        .map(|a| attachments::picture_of(a).is_some_and(|s| state.pictures.get(&s).is_some()))
        .chain(m.embeds.iter().map(|e| e.image.as_ref().is_some_and(|p| state.pictures.get(&super::pictures::Source::Sealed(p.into())).is_some())))
        .collect();
    let dep = Dep { id: key_of(&m.id), version: m.version(), start, revealed, pictures, name: name.to_string(), mode: kit.mode };
    let editing = state.editing.as_ref().filter(|(id, _)| *id == m.id);

    let mut col = Column::new().spacing(4).width(Length::Fill);
    if editing.is_none() {
        let pics = &state.pictures;
        let here = target.place();
        let look = Look { p, icons: &kit.icons };
        col = col.push(lazy(dep, move |dep: &Dep| body(m, &dep.name, dep.start, &dep.revealed, pics, &here, look)));
    } else if let Some((_, c)) = editing {
        col = col.push(
            column![
                text_editor(&c.content)
                    .id(edit_id())
                    .on_action(Msg::EditAction)
                    .key_binding(composer::bindings(false, true, Msg::EditKey))
                    .padding(8)
                    .style(style::input::editor),
                text("Enter to save · Esc to cancel").size(11).style(style::text::faint),
            ]
            .spacing(4),
        );
    }
    if let Some(x) = extras(state, m, kit) {
        col = col.push(x);
    }
    let hovered = state.hovered.as_deref() == Some(m.id.as_str());
    let menu_open = state.menu_for(&m.id).is_some();
    let picker_open = state.picker.as_deref() == Some(m.id.as_str());
    let real = !m.id.starts_with("local-") && !m.deleted;
    let mut r = IRow::new().push(container(col).width(Length::Fill));
    if (hovered || menu_open) && real && editing.is_none() {
        r = r.push(toolbar(state, place, m, kit));
    }
    let mut outer = Column::new().push(r);
    if picker_open {
        outer = outer.push(picker(state, &m.id, kit));
    }
    let focused = state.timeline().and_then(|t| t.focus.as_deref()) == Some(m.id.as_str());
    let bg = if focused || menu_open {
        p.selected
    } else if hovered {
        p.hover
    } else if m.mentions_me || m.mentions_everyone {
        p.accent_tint_soft
    } else {
        Color::TRANSPARENT
    };
    let (top, bottom) = row_padding(state.density(), start);
    let id = m.id.clone();
    let right = m.id.clone();
    let row_el = container(outer).padding(iced::Padding { top, bottom, left: 16.0, right: 16.0 }).style(move |_| style::container::surface(p, bg));
    let open = real.then_some(());
    let with_menu: Element<'a, Msg> = match open {
        Some(()) => menu::context(row_el, state.pointer_menu_for(&m.id), &kit.icons, move |at| Msg::OpenMenu(right.clone(), Some(at)), Msg::MenuNav),
        None => row_el.into(),
    };
    mouse_area(with_menu).on_enter(Msg::Hover(Some(id))).on_exit(Msg::Hover(None)).into()
}

/// The part of a message that is laid out once per change: header, reply preview, text, files and previews.
fn body(m: &Item, name: &str, start: bool, revealed: &[u32], pics: &super::pictures::Pictures, here: &links::MessagePlace, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    let tz = chrono::Local;
    let mut col = Column::new().spacing(2).width(Length::Fill);
    if let Some(r) = &m.reply_to {
        let preview = if r.locked {
            "Can't read this message".to_string()
        } else {
            r.text.clone().map_or_else(|| "Original message was deleted".into(), |t| dissent_ui_model::markdown::markdown_plain(&t))
        };
        let who = if r.author_name.is_empty() { String::new() } else { format!("@{} ", r.author_name) };
        let mark = if r.locked { Icon::Lock } else { Icon::Reply };
        col = col.push(
            button(row![look.icons.view(mark, 12.0, p.faint), text(who).size(12).color(p.muted), text(preview).size(12).color(p.faint)].spacing(4).align_y(Alignment::Center))
                .padding(0)
                .style(button::text)
                .on_press_maybe((!r.id.is_empty()).then(|| Msg::JumpTo(links::MessageLink { place: here.clone(), message_id: r.id.clone() }))),
        );
    }
    if start {
        col = col.push(
            row![
                text(name.to_string()).color(p.text_strong).font(rich::BOLD),
                text(stamp_label(m.ms as i64, &tz, Locale::EnUs)).size(11).color(p.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    let faint = m.local.is_some() || m.pending;
    let mut line = IRow::new().spacing(6).align_y(Alignment::Start);
    if !start {
        line = line.push(text(clock_label(m.ms as i64, &tz, Locale::EnUs)).size(10).color(Color::TRANSPARENT).width(0));
    }
    let content: Element<'static, Msg> = if m.deleted {
        text("Message deleted").size(14).color(p.muted).font(iced::Font { style: iced::font::Style::Italic, ..iced::Font::DEFAULT }).into()
    } else if m.locked {
        row![look.icons.view(Icon::Lock, 14.0, p.faint), text("This message can't be read on this device.").size(14).color(p.faint)].spacing(6).into()
    } else if m.text.is_empty() {
        text("").into()
    } else {
        let refs: Vec<MentionRef> = m.mentions.iter().map(|r| MentionRef { id: r.id.clone(), display_name: r.display_name.clone() }).collect();
        let shown = if links::invite_links(&m.text).len() == 1 { links::invite_body_text(&m.text) } else { m.text.clone() };
        let cx = rich::Ctx { refs: &refs, everyone: m.mentions_everyone, revealed, color: if faint { p.faint } else { p.text }, p };
        let id = m.id.clone();
        let on_link: OnLink<Msg> = Rc::new(move |l| Msg::Link(id.clone(), l));
        rich::body(&shown, &cx, on_link)
    };
    line = line.push(content);
    if m.edited && !m.deleted {
        line = line.push(text("(edited)").size(10).color(p.faint));
    }
    col = col.push(line);
    if !m.attachments.is_empty() && !m.deleted {
        col = col.push(attachments::list(
            &m.attachments,
            &m.id,
            |a| match attachments::picture_of(a) {
                Some(s) => (pics.get(&s), pics.is_broken(&s)),
                None => (None, false),
            },
            look,
        ));
    }
    for e in m.embeds.iter().filter(|_| !m.deleted) {
        let mut c = Column::new().spacing(2);
        if !e.site.is_empty() {
            c = c.push(text(e.site.clone()).size(11).color(p.muted));
        }
        c = c.push(
            button(text(e.title.clone()).color(p.link).font(rich::BOLD)).padding(0).style(button::text).on_press(Msg::Link(m.id.clone(), Link::Url(e.url.clone()))),
        );
        if let Some(d) = &e.description {
            c = c.push(text(d.clone()).size(13).color(p.text));
        }
        if let Some(h) = e.image.as_ref().and_then(|path| pics.get(&super::pictures::Source::Sealed(path.into()))) {
            c = c.push(container(iced::widget::image(h.clone()).content_fit(iced::ContentFit::ScaleDown)).max_width(400).max_height(220));
        }
        let accent = e
            .theme
            .as_deref()
            .and_then(|t| u32::from_str_radix(t.trim_start_matches('#'), 16).ok())
            .map_or(p.border_strong, |v| Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8));
        col = col.push(
            container(
                row![container(text("")).width(3).height(Length::Fill).style(move |_| style::container::surface(p, accent)), c]
                    .spacing(8)
                    .height(Length::Shrink),
            )
            .padding(8)
            .max_width(520)
            .style(style::container::card),
        );
    }
    col.into()
}

/// Parts of a message that change outside its version: delivery state, invite cards, message links, reactions.
fn extras<'a>(state: &'a State, m: &'a Item, kit: &'a Kit) -> Option<Element<'a, Msg>> {
    let mut col = Column::new().spacing(4);
    let mut any = false;
    if m.local.is_some() || m.pending {
        any = true;
        col = col.push(text("Sending…").size(11).style(style::text::faint));
    } else if m.failed() {
        any = true;
        let reason = m.failed_reason.clone().unwrap_or_else(|| "Not delivered".into());
        let mut r = row![text(reason).size(12).style(style::text::danger)].spacing(6).align_y(Alignment::Center);
        if m.retryable {
            r = r.push(small_button("Retry", Msg::Retry(m.id.clone())));
        }
        col = col.push(r);
    } else if m.delivery == "queued" {
        any = true;
        col = col.push(text("Waiting for them to come online").size(11).style(style::text::faint));
    }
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
    if !m.reactions.is_empty() {
        any = true;
        let mut r = IRow::new().spacing(4).align_y(Alignment::Center);
        for re in &m.reactions {
            let mine = re.me;
            let chip = button(text(format!("{} {}", re.emoji, re.count)).size(13))
                .padding([2, 8])
                .style(move |t: &Theme, s| {
                    let p = Palette::of(t);
                    let mut st = style::button::secondary(t, s);
                    if mine {
                        st.background = Some(Background::Color(p.accent_tint_soft));
                        st.border = border::rounded(10).color(p.accent).width(1);
                    } else {
                        st.border = border::rounded(10);
                    }
                    st
                })
                .on_press(Msg::React(m.id.clone(), re.emoji.clone()));
            let names = re.names.join(", ");
            r = r.push(iced::widget::tooltip(chip, container(text(names).size(12)).padding(6).style(style::container::tooltip), iced::widget::tooltip::Position::Top));
        }
        r = r.push(icon_button(&kit.icons, Icon::SmilePlus, Msg::Picker(Some(m.id.clone()))));
        col = col.push(r);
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
                text(name.clone()).font(rich::BOLD).style(style::text::strong),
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

fn toolbar<'a>(state: &'a State, place: Option<&'a PlaceInfo>, m: &'a Item, kit: &'a Kit) -> Element<'a, Msg> {
    let mine = state.is_mine(m);
    let mut r = IRow::new().spacing(0).align_y(Alignment::Center);
    for e in state.quick_reactions() {
        r = r.push(small_button(e.clone(), Msg::React(m.id.clone(), e)));
    }
    r = r.push(icon_button(&kit.icons, Icon::SmilePlus, Msg::Picker(Some(m.id.clone()))));
    r = r.push(icon_button(&kit.icons, Icon::Reply, Msg::Reply(m.id.clone())));
    if mine && !m.locked {
        r = r.push(icon_button(&kit.icons, Icon::Pencil, Msg::StartEdit(m.id.clone())));
    }
    if can_delete(place, m, state.open().is_some_and(Target::is_channel)) {
        r = r.push(button(kit.icons.themed(Icon::Trash2, 16.0, |p| p.danger_text)).padding(6).style(style::button::icon).on_press(Msg::AskDelete(m.id.clone())));
    }
    let more = icon_button(&kit.icons, Icon::Ellipsis, Msg::OpenMenu(m.id.clone(), None));
    r = r.push(menu::dropdown(more, state.button_menu_for(&m.id), &kit.icons, Placement::BELOW, Msg::MenuNav));
    container(r).padding(2).style(style::container::menu).into()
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

fn picker<'a>(state: &'a State, id: &str, kit: &'a Kit) -> Element<'a, Msg> {
    let found = if state.picker_query.trim().is_empty() { emoji::EMOJI.iter().map(|(e, _)| *e).collect() } else { emoji::search_emoji(&state.picker_query) };
    let mut grid = Column::new().spacing(2);
    for chunk in found.chunks(8) {
        let mut r = IRow::new().spacing(2);
        for e in chunk {
            r = r.push(small_button(*e, Msg::React(id.to_string(), (*e).to_string())));
        }
        grid = grid.push(r);
    }
    container(
        column![
            row![
                text_input("Search emoji", &state.picker_query).on_input(Msg::PickerQuery).size(13).padding(6).style(style::input::default),
                icon_button(&kit.icons, Icon::X, Msg::Picker(None))
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            grid
        ]
        .spacing(6),
    )
    .padding(8)
    .width(320)
    .style(style::container::menu)
    .into()
}

fn typing_line<'a>(state: &'a State) -> Element<'a, Msg> {
    let names = state.typers();
    if names.is_empty() {
        return container(text(" ").size(12)).padding([0, 16]).into();
    }
    let spans: Vec<iced::widget::text::Span<'static, (), iced::Font>> = typing_parts(names)
        .into_iter()
        .map(|p| match p {
            Part::Text(t) => iced::widget::span(t),
            Part::Name(n) => iced::widget::span(n).font(rich::BOLD),
        })
        .collect();
    let line = iced::widget::rich_text(spans).size(12).style(tone(|p| p.muted)).on_link_click(|_: ()| -> Msg { unreachable!("typing names have no links") });
    container(line).padding([0, 16]).into()
}

fn composer_view<'a>(state: &'a State, target: &Target, place: Option<&'a PlaceInfo>, kit: &'a Kit) -> Element<'a, Msg> {
    let c = &state.composer;
    let look = Look { p: kit.palette(), icons: &kit.icons };
    let mut col = Column::new().spacing(6);
    if let Some(r) = &c.reply {
        col = col.push(
            row![
                text(format!("Replying to {}", r.author_name)).size(12).style(style::text::muted).width(Length::Fill),
                icon_button(&kit.icons, Icon::X, Msg::CancelReply)
            ]
            .align_y(Alignment::Center),
        );
    }
    if !c.staged.is_empty() {
        let limit = place.map_or(dissent_ui_model::format::DEFAULT_LIMIT, |p| p.upload_limit);
        let mut chips = IRow::new().spacing(6);
        for (i, f) in c.staged.iter().enumerate() {
            chips = chips.push(attachments::chip(f, limit, i, look));
        }
        col = col.push(scrollable(chips).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(4).scroller_width(4))).style(style::scroll::default));
        if c.staged.iter().any(|f| f.size.is_some_and(|s| s > dissent_ui_model::format::RELEASED_LIMIT)) {
            col = col.push(text(dissent_ui_model::format::OLDER_VERSIONS_NOTE).size(11).style(style::text::faint));
        }
    }
    if let Some(list) = &c.mention {
        let mut rows = Column::new();
        for (i, cand) in list.rows.iter().enumerate() {
            let mut label = row![text(cand.label.clone())].spacing(6);
            if let Some(h) = &cand.handle {
                label = label.push(text(format!("@{h}")).size(12).style(style::text::faint));
            }
            let selected = i == list.selected;
            rows = rows.push(button(label).width(Length::Fill).padding([4, 8]).style(style::button::menu_row(selected, false)).on_press(Msg::PickMention(i)));
        }
        col = col.push(container(rows).padding(4).style(style::container::menu));
    }
    let placeholder = match target {
        Target::Channel { .. } => format!("Message #{}", place.map_or("", |p| p.title.as_str())),
        _ => format!("Message @{}", place.map_or("", |p| p.title.as_str())),
    };
    let escape = c.mention.is_some() || c.reply.is_some();
    let editor = text_editor(&c.content)
        .id(composer_id())
        .placeholder(placeholder)
        .on_action(Msg::Edit)
        .key_binding(composer::bindings(c.mention.is_some(), escape, Msg::Key))
        .padding(10)
        .height(Length::Shrink)
        .max_height(240)
        .style(style::input::editor);
    col = col.push(row![icon_button(&kit.icons, Icon::Plus, Msg::Attach), editor].spacing(6).align_y(Alignment::Center));
    if let Some(left) = state.slowmode_left(super::now_ms()) {
        col = col.push(text(format!("Slowmode: you can send again in {left} s")).size(11).style(style::text::faint));
    } else if let Some(s) = place.map(|p| p.slowmode_s).filter(|s| *s > 0) {
        col = col.push(text(format!("Slowmode is on: one message every {s} s")).size(11).style(style::text::faint));
    }
    container(col).padding([8, 16]).into()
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
}
