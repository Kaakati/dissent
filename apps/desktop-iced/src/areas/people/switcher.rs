//! The quick switcher (Ctrl+K, `components/dialogs/quick-switcher.tsx`): one field over servers, channels, groups and
//! direct messages, ranked by `dissent_ui_model::switcher` (a prefix first, then a word start, then any substring).
//! Servers and conversations come from the store at once; every server's text channels are read when it opens.
//! Up and Down move, Enter opens, Escape closes.

use std::sync::Arc;

use dissent_ui_model::switcher::{results, FOOTER, NOTHING, PLACEHOLDER};
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::widget::{button, column, container, operation, row, text, text_input, Column};
use iced::{Alignment, Element, Length, Subscription, Task};

use super::Look;
use crate::areas::Cx;
use crate::store::query::Query;
use crate::store::{self, Route};
use crate::ui::{fonts, scroll, style, tokens, Avatar, AvatarSize, Icon};

/// One server's text channels: (community id, community name, channel id, channel name).
pub type Channels = Arc<Vec<(String, String, String, String)>>;

pub fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("quick-switcher")
}

#[derive(Debug, Default)]
pub struct Switcher {
    pub query: String,
    pub highlighted: usize,
    pub channels: Query<Channels>,
}

#[derive(Clone, Debug)]
pub enum SwitcherMsg {
    Open,
    Close,
    Query(String),
    Move(i32),
    Channels(u64, Channels),
    ChannelsFailed(u64, String),
    /// Open a result (a click, or Enter on the highlighted one).
    Go(Route),
}

pub enum Step {
    Stay,
    Close,
    Go(Route),
}

/// One row of the switcher, borrowing its text from the store's lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub label: &'a str,
    pub meta: &'a str,
    pub seed: &'a str,
    pub unread: bool,
    pub route: Route,
    pub icon: Option<Icon>,
}

/// Servers, then channels, then groups and DMs, as the web UI orders them before ranking.
pub fn entries<'a>(look: &Look<'a>, channels: Option<&'a Channels>) -> Vec<Entry<'a>> {
    let mut out: Vec<Entry<'a>> = look
        .communities
        .iter()
        .map(|c| Entry { label: &c.name, meta: "Server", seed: &c.id, unread: c.mentions > 0, route: Route::Server { community: c.id.clone(), channel: None }, icon: None })
        .collect();
    if let Some(ch) = channels {
        out.extend(ch.iter().map(|(cid, cname, id, name)| Entry {
            label: name,
            meta: cname,
            seed: id,
            unread: false,
            route: Route::Server { community: cid.clone(), channel: Some(id.clone()) },
            icon: Some(Icon::Hash),
        }));
    }
    out.extend(look.conversations.iter().map(|c| {
        if c.kind == "group" {
            Entry { label: &c.name, meta: "Group", seed: &c.id, unread: c.unread > 0, route: Route::Group { id: c.id.clone() }, icon: None }
        } else {
            Entry { label: &c.display_name, meta: "Direct message", seed: &c.peer, unread: c.unread > 0, route: Route::Dm { peer: c.peer.clone() }, icon: None }
        }
    }));
    out
}

/// The entries to show for `query`, best first.
pub fn ranked<'a>(all: Vec<Entry<'a>>, query: &str) -> Vec<Entry<'a>> {
    let order = results(all.iter().map(|e| (e.label, e.meta)), query);
    let mut slots: Vec<Option<Entry<'a>>> = all.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

impl Switcher {
    pub fn flush(&mut self, cx: &Cx) -> Task<SwitcherMsg> {
        if !self.channels.needs_fetch() {
            return Task::none();
        }
        store::fetch(
            &mut self.channels,
            cx.engine,
            |e| {
                let mut out = Vec::new();
                for c in e.communities() {
                    let Ok(id) = c.id.parse() else { continue };
                    // A server whose view does not read is skipped, as the web UI does.
                    let Ok(view) = e.community_view(id) else { continue };
                    out.extend(view.channels.into_iter().filter(|ch| !ch.voice).map(|ch| (c.id.clone(), c.name.clone(), ch.id, ch.name)));
                }
                Ok(Arc::new(out))
            },
            SwitcherMsg::Channels,
            SwitcherMsg::ChannelsFailed,
        )
    }

    pub fn update(&mut self, msg: SwitcherMsg) -> Step {
        match msg {
            SwitcherMsg::Open => Step::Stay,
            SwitcherMsg::Close => Step::Close,
            SwitcherMsg::Query(q) => {
                self.query = q;
                self.highlighted = 0;
                Step::Stay
            }
            SwitcherMsg::Move(d) => {
                self.highlighted = (self.highlighted as i32 + d).max(0) as usize;
                Step::Stay
            }
            SwitcherMsg::Go(r) => Step::Go(r),
            SwitcherMsg::Channels(g, v) => {
                self.channels.finish(g, v);
                Step::Stay
            }
            SwitcherMsg::ChannelsFailed(g, _) => {
                self.channels.fail(g);
                Step::Stay
            }
        }
    }

    /// The results for the current query.
    pub fn results<'a>(&'a self, look: &Look<'a>) -> Vec<Entry<'a>> {
        ranked(entries(look, self.channels.value()), &self.query)
    }

    pub fn view<'a>(&'a self, look: Look<'a>) -> Element<'a, SwitcherMsg> {
        let kit = look.kit;
        let found = self.results(&look);
        let hi = self.highlighted.min(found.len().saturating_sub(1));
        let enter = found.get(hi).map(|e| SwitcherMsg::Go(e.route.clone()));
        let input = text_input(PLACEHOLDER, &self.query)
            .id(input_id())
            .on_input(SwitcherMsg::Query)
            .on_submit_maybe(enter)
            .padding([12.0, 14.0])
            .size(tokens::FS_BODY)
            .style(style::input::default);
        let mut list = Column::new().spacing(2);
        if found.is_empty() {
            list = list.push(container(text(NOTHING).size(tokens::FS_UI).style(style::text::muted)).padding(tokens::S3));
        }
        for (i, e) in found.into_iter().enumerate() {
            let lead: Element<'a, SwitcherMsg> = match e.icon {
                Some(icon) => container(kit.icons.themed(icon, tokens::ICON_SM, |p| p.muted)).center(Length::Fixed(24.0)).into(),
                None => Avatar::new(e.seed, e.label).size(AvatarSize::Sm).into(),
            };
            let mut line = row![lead, text(e.label).size(tokens::FS_UI).font(fonts::MEDIUM).style(style::text::strong).width(Length::Fill)]
                .spacing(tokens::S3)
                .align_y(Alignment::Center);
            if e.unread {
                line = line.push(container(text("")).width(8).height(8).style(|t| {
                    let p = crate::ui::Palette::of(t);
                    container::Style { background: Some(p.text_strong.into()), border: iced::border::rounded(4), ..Default::default() }
                }));
            }
            line = line.push(text(e.meta).size(tokens::FS_SM).style(style::text::muted));
            list = list.push(
                button(line)
                    .padding([6.0, tokens::S2])
                    .width(Length::Fill)
                    .on_press(SwitcherMsg::Go(e.route.clone()))
                    .style(style::button::row(i == hi)),
            );
        }
        let body = column![
            input,
            scroll(list).height(Length::Fixed(360.0)),
            text(FOOTER).size(tokens::FS_CAPTION).style(style::text::muted),
        ]
        .spacing(tokens::S3)
        .padding(tokens::S4)
        .width(560);
        container(body).style(style::container::dialog).into()
    }
}

/// Focuses the field; run when the switcher opens.
pub fn focus<M: Send + 'static>() -> Task<M> {
    operation::focus(input_id())
}

/// Ctrl+K (Cmd+K) opens the switcher; while it is open, Up and Down move and Escape closes.
pub fn subscription(open: bool) -> Subscription<SwitcherMsg> {
    let keys = keyboard::listen().filter_map(|e| match e {
        keyboard::Event::KeyPressed { key, modifiers, .. } => shortcut(&key, modifiers),
        _ => None,
    });
    if open {
        Subscription::batch([keys, keyboard::listen().filter_map(|e| match e {
            keyboard::Event::KeyPressed { key: Key::Named(Named::ArrowDown), .. } => Some(SwitcherMsg::Move(1)),
            keyboard::Event::KeyPressed { key: Key::Named(Named::ArrowUp), .. } => Some(SwitcherMsg::Move(-1)),
            keyboard::Event::KeyPressed { key: Key::Named(Named::Escape), .. } => Some(SwitcherMsg::Close),
            _ => None,
        })])
    } else {
        keys
    }
}

/// Ctrl+K, or Cmd+K on macOS.
pub fn shortcut(key: &Key, modifiers: Modifiers) -> Option<SwitcherMsg> {
    match key {
        Key::Character(c) if c.as_str().eq_ignore_ascii_case("k") && modifiers.command() => Some(SwitcherMsg::Open),
        _ => None,
    }
}
