//! People: the Friends page (tabs, search, add a contact, requests, block and unblock), the profile card with its
//! notes, mutual servers and moderation, the safety number, the new group dialog, a group's and a server's member
//! lists, and the quick switcher (Ctrl+K). The rules are `dissent_ui_model::{people, moderation, switcher}`; the
//! web UI's spec is `components/friends/*`, `components/profile/*`, `components/dialogs/{new-group,safety,quick-switcher}`
//! and `components/shell/right-panel.tsx`.
//!
//! Engine reads go through `store::fetch` into `Query`s: the contact list (stale on `ContactsChanged`,
//! `ContactRequest`, `PresenceChanged`), the open profile (an LRU of a few), the own contact link and, while the
//! switcher is open, every server's text channels. Writes run off the UI thread and come back as [`Msg::Done`]; the
//! contact list is read again after each. What other areas own goes out as an [`Out`]. See WIRING.md.

mod dm_panel;
mod friends;
pub mod group;
pub mod members;
pub mod look;
mod profile;
pub mod rows;
pub mod switcher;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use dissent_core::{CommunitySummary, CommunityView, ContactsView, ConversationSummary, Engine, EngineEvent, NoteKind, RootId, UserView};
use dissent_ui_model::moderation::Action as ModAction;
use dissent_ui_model::people::{self, FriendsTab};
use iced::{Element, Task};

use crate::areas::Cx;
use crate::store::lru::Lru;
use crate::store::query::Query;
use crate::store::{self, Route};
use crate::ui::organisms::{Confirm, Layer};
use crate::ui::templates::Pane;
use crate::ui::{ImageCache, Kit, Menu, MenuMsg, Outcome, Qr};

pub use dm_panel::dm_panel_view;
pub use friends::friends_view;
pub use group::group_members_view;
pub use profile::profile_card;
pub use members::members_view;
pub use switcher::Switcher;

/// What the people views read besides the area's state: the kit, the avatars, and the store's lists.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub kit: &'a Kit,
    pub images: &'a ImageCache,
    pub conversations: &'a [ConversationSummary],
    pub communities: &'a [CommunitySummary],
    /// The open server, for roles and moderation.
    pub community: Option<&'a CommunityView>,
    /// My root id, once read.
    pub me: Option<&'a str>,
}

/// An open profile card: whose, in which server, and where it was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub user: String,
    pub community: Option<String>,
    /// Opened from a voice participant in the server sidebar (the shell draws it there), not the member list.
    pub voice: bool,
}

impl Card {
    pub fn member(user: impl Into<String>, community: Option<String>) -> Self {
        Self { user: user.into(), community, voice: false }
    }

    pub fn voice(user: impl Into<String>, community: String) -> Self {
        Self { user: user.into(), community: Some(community), voice: true }
    }

    /// True when this is the card of `user` opened from the member list of `community`.
    pub fn is_member(&self, user: &str, community: Option<&str>) -> bool {
        !self.voice && self.user == user && self.community.as_deref() == community
    }
}

/// Profiles kept read at once.
pub const PROFILES: usize = 8;

/// What the area asks the app to do.
#[derive(Clone, Debug)]
pub enum Out {
    /// Go somewhere: a DM with someone (`Route::Dm`), a group, a server or a channel.
    Open(Route),
    Toast(String),
    /// The conversation list changed (a new group, a removed contact): the store reads it again.
    ConversationsChanged,
    /// The servers changed (a moderation action): the store reads the open server again.
    CommunityChanged(String),
}

/// An action from a menu, a card or a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Message(String),
    Profile(String),
    Verify(String),
    Moderate { community: String, user: String, action: ModAction },
    Accept(String),
    Decline(String),
    Cancel(String),
    Block(String),
    Unblock(String),
    Remove(String),
    Ignore(String),
    Unignore(String),
    CopyContactLink(String),
    CopyAddress(String),
    /// Confirms first.
    AskRemove { user: String, name: String },
    AskBlock { user: String, name: String },
    AskLeaveGroup { id: String, name: String },
    LeaveGroup(String),
    RemoveFromGroup { id: String, user: String },
    CopyGroupInvite(String),
    NewGroupWith(Vec<(String, String)>),
}

/// An open dialog of the area.
#[derive(Clone, Debug)]
pub enum Dialog {
    /// A person's profile; `community` is the server it was opened from, for its role and moderation.
    Profile { user: String, community: Option<String>, note: String, editing_note: bool },
    Safety { user: String, name: String, key_changed: bool, number: Option<Result<String, String>> },
    NewGroup(group::NewGroup),
    AddContact,
    /// "My contact link" (Home's "Invite links"): your contact link and address, to share.
    ContactLink,
    /// A nickname shown in place of their name, only on this device; `title` is "Nickname for {name}".
    Nickname { user: String, title: String, text: String },
}

#[derive(Clone, Debug)]
pub enum Msg {
    // Reads.
    Contacts(u64, Arc<ContactsView>),
    ContactLink(u64, Arc<String>),
    Profile(String, u64, Arc<UserView>),
    ReadFailed(&'static str, u64, String),
    // Friends page.
    Tab(FriendsTab),
    Query(String),
    /// The pointer entered (true) or left a friend's row, by id: the row shows its buttons while hovered.
    Hover(String, bool),
    ToggleAdd(bool),
    AddText(String),
    /// An edit in the Add contact dialog's box (a three-row text editor, so a long link wraps).
    AddEdit(iced::widget::text_editor::Action),
    AddSubmit,
    Added(Result<String, String>),
    // Menus and confirms.
    OpenMenu(String, Vec<Act>, iced::Vector),
    Menu(MenuMsg),
    Act(Act),
    Confirmed(Act),
    CancelConfirm,
    // Dialogs.
    ShowProfile { user: String, community: Option<String> },
    /// The DM panel's mutuals line: open or close the list of mutual friends or servers under it.
    PanelList(Option<dm_panel::Mutuals>),
    /// The compact profile card beside a member row or a voice participant (`profile-card.tsx`), or none.
    ShowCard(Option<Card>),
    CloseDialog,
    NoteText(String),
    EditNote(bool),
    SaveNote,
    Safety(Result<String, String>),
    SafetyMatch,
    Group(group::GroupMsg),
    OpenAddContact,
    OpenContactLink,
    OpenNickname { user: String, name: String },
    NicknameText(String),
    SaveNickname,
    // The switcher.
    Switcher(switcher::SwitcherMsg),
    /// A link to copy was made.
    Copied(Result<String, String>),
    /// A write finished: a toast on success when there is something to say, the error otherwise.
    Done(Result<Option<String>, String>, Vec<Out>),
    Out(Out),
}

pub struct State {
    pub tab: FriendsTab,
    pub query: String,
    pub add_open: bool,
    pub add_text: String,
    /// The Add contact dialog's box, kept equal to `add_text`.
    pub add_box: iced::widget::text_editor::Content,
    /// "Looking them up…" while adding, then the error if it failed.
    pub add_status: Option<String>,
    adding: bool,
    pub contacts: Query<Arc<ContactsView>>,
    pub contact_link: Query<Arc<String>>,
    /// The contact link as a QR code, encoded when the link changes.
    pub contact_qr: Qr,
    /// The open profile's address as a QR code, encoded when the profile opens.
    pub profile_qr: Qr,
    profiles: Lru<String, Query<Arc<UserView>>>,
    pub dialog: Option<Dialog>,
    pub confirm: Option<Confirm<Act>>,
    /// The open menu and the id it is for.
    pub menu: Option<(String, Menu<Act>)>,
    pub switcher: Option<Switcher>,
    /// The Friends row under the pointer, whose Message and More buttons show.
    pub hovered: Option<String>,
    /// The open profile card: the person and the server it was opened in.
    pub card: Option<Card>,
    /// The person whose DM profile panel shows in the right column (the app sets it from the route and the chat
    /// header's panel toggle); their profile is read like the card's.
    pub panel: Option<String>,
    /// The list open under the DM panel's mutuals line.
    pub panel_list: Option<dm_panel::Mutuals>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: FriendsTab::default(),
            query: String::new(),
            add_open: false,
            add_text: String::new(),
            add_box: iced::widget::text_editor::Content::new(),
            add_status: None,
            adding: false,
            contacts: Query::default(),
            contact_link: Query::default(),
            contact_qr: Qr::default(),
            profile_qr: Qr::default(),
            profiles: Lru::new(PROFILES),
            dialog: None,
            confirm: None,
            menu: None,
            switcher: None,
            hovered: None,
            card: None,
            panel: None,
            panel_list: None,
        }
    }
}

fn out(o: Out) -> Task<Msg> {
    Task::done(Msg::Out(o))
}

fn root(id: &str) -> Result<RootId, String> {
    id.parse::<RootId>().map_err(|e| e.to_string())
}

/// Runs a blocking engine write off the UI thread.
fn write(engine: &Engine, f: impl FnOnce(Engine) -> Result<Option<String>, String> + Send + 'static, then: Vec<Out>) -> Task<Msg> {
    let engine = engine.clone();
    Task::perform(
        async move { tokio::task::spawn_blocking(move || f(engine)).await.map_err(|e| e.to_string()).and_then(|r| r) },
        move |r| Msg::Done(r, then.clone()),
    )
}

/// Runs an async engine write.
fn write_async<F>(engine: &Engine, f: impl FnOnce(Engine) -> F + Send + 'static, then: Vec<Out>) -> Task<Msg>
where
    F: std::future::Future<Output = Result<Option<String>, String>> + Send + 'static,
{
    let engine = engine.clone();
    Task::perform(async move { f(engine).await }, move |r| Msg::Done(r, then.clone()))
}

impl State {
    /// The profile read for `user`, if it landed.
    pub fn profile(&self, user: &str) -> Option<&UserView> {
        self.profiles.get(&user.to_string()).and_then(|q| q.value()).map(|v| &**v)
    }

    /// The contact link was read: keep it, and its QR code (encoded only when the link changed).
    fn link_read(&mut self, generation: u64, link: Arc<String>) {
        self.contact_link.finish(generation, link);
        if let Some(link) = self.contact_link.value() {
            self.contact_qr.set(link);
        }
    }

    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        match event {
            EngineEvent::ContactsChanged | EngineEvent::ContactRequest { .. } | EngineEvent::PresenceChanged { .. } => {
                self.contacts.invalidate();
                for (_, q) in self.profiles.iter_mut() {
                    q.invalidate();
                }
                true
            }
            EngineEvent::IdentityChanged { user, .. } => {
                if let Some(q) = self.profiles.get_mut(user) {
                    q.invalidate();
                }
                true
            }
            EngineEvent::AvatarChanged { root_id: Some(_), .. } => {
                self.contacts.invalidate();
                true
            }
            EngineEvent::CommunitiesChanged => {
                if self.switcher.is_some() {
                    if let Some(s) = &mut self.switcher {
                        s.channels.invalidate();
                    }
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        let mut tasks = Vec::new();
        if self.contacts.needs_fetch() {
            tasks.push(store::fetch(&mut self.contacts, cx.engine, |e| Ok(Arc::new(e.list_contacts())), Msg::Contacts, |g, e| Msg::ReadFailed("contacts", g, e)));
        }
        if self.contact_link.needs_fetch() && (self.add_open || matches!(self.dialog, Some(Dialog::AddContact | Dialog::ContactLink))) {
            tasks.push(store::fetch(&mut self.contact_link, cx.engine, |e| Ok(Arc::new(e.contact_link())), Msg::ContactLink, |g, e| Msg::ReadFailed("link", g, e)));
        }
        let wanted = match (&self.dialog, &self.card) {
            (Some(Dialog::Profile { user, .. } | Dialog::Safety { user, .. }), _) => Some(user.clone()),
            (_, Some(card)) => Some(card.user.clone()),
            _ => None,
        };
        let panel = self.panel.clone().filter(|p| wanted.as_ref() != Some(p));
        for user in wanted.into_iter().chain(panel) {
            let q = self.profiles.touch(user.clone(), Query::default);
            if q.needs_fetch() {
                let id = user.clone();
                let key = user.clone();
                tasks.push(store::fetch(
                    q,
                    cx.engine,
                    move |e| Ok(Arc::new(e.user_profile(root(&id)?))),
                    move |g, v| Msg::Profile(key.clone(), g, v),
                    |g, e| Msg::ReadFailed("profile", g, e),
                ));
            }
        }
        if let Some(s) = &mut self.switcher {
            tasks.push(s.flush(cx).map(Msg::Switcher));
        }
        Task::batch(tasks)
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        match msg {
            Msg::Contacts(g, v) => {
                self.contacts.finish(g, v);
                Task::none()
            }
            Msg::ContactLink(g, v) => {
                self.link_read(g, v);
                Task::none()
            }
            Msg::Profile(user, g, v) => {
                if let Some(q) = self.profiles.get_mut(&user) {
                    q.finish(g, v.clone());
                }
                // The note field starts from the saved note.
                if let Some(Dialog::Profile { user: u, note, editing_note: false, .. }) = &mut self.dialog {
                    if *u == user {
                        *note = v.note.clone().unwrap_or_default();
                    }
                }
                Task::none()
            }
            Msg::ReadFailed(what, g, e) => {
                tracing::debug!(what, error = %e, "a people read failed");
                match what {
                    "contacts" => self.contacts.fail(g),
                    "link" => self.contact_link.fail(g),
                    _ => {}
                }
                Task::none()
            }
            Msg::Tab(tab) => {
                self.tab = tab;
                self.add_open = false;
                Task::none()
            }
            Msg::Query(q) => {
                self.query = q;
                Task::none()
            }
            Msg::Hover(id, entered) => {
                // Moving between rows, the next row's enter can come before this row's leave: a leave clears only its own.
                if entered {
                    self.hovered = Some(id);
                } else if self.hovered.as_deref() == Some(id.as_str()) {
                    self.hovered = None;
                }
                Task::none()
            }
            Msg::ToggleAdd(open) => {
                self.add_open = open;
                self.add_status = None;
                self.flush(cx)
            }
            Msg::OpenAddContact => {
                self.dialog = Some(Dialog::AddContact);
                self.add_status = None;
                self.flush(cx)
            }
            Msg::OpenContactLink => {
                self.dialog = Some(Dialog::ContactLink);
                self.flush(cx)
            }
            Msg::OpenNickname { user, name } => {
                self.dialog = Some(Dialog::Nickname { user, title: format!("Nickname for {name}"), text: String::new() });
                Task::none()
            }
            Msg::NicknameText(t) => {
                if let Some(Dialog::Nickname { text, .. }) = &mut self.dialog {
                    *text = t.chars().take(dissent_core::MAX_NOTE_CHARS).collect();
                }
                Task::none()
            }
            Msg::SaveNickname => {
                let Some(Dialog::Nickname { user, text, .. }) = self.dialog.take() else { return Task::none() };
                if let Some(q) = self.profiles.get_mut(&user) {
                    q.invalidate();
                }
                // The new name shows in the conversation list, so the store reads it again.
                write(cx.engine, move |e| e.set_note(root(&user)?, NoteKind::Nickname, text).map(|_| None).map_err(|e| e.to_string()), vec![Out::ConversationsChanged])
            }
            Msg::AddText(t) => {
                self.add_box = iced::widget::text_editor::Content::with_text(&t);
                self.add_text = t;
                self.add_status = None;
                Task::none()
            }
            Msg::AddEdit(action) => {
                self.add_box.perform(action);
                self.add_text = self.add_box.text();
                self.add_status = None;
                Task::none()
            }
            Msg::AddSubmit => {
                let link = self.add_text.trim().to_string();
                if link.is_empty() || self.adding {
                    return Task::none();
                }
                self.adding = true;
                self.add_status = Some("Looking them up…".into());
                let engine = cx.engine.clone();
                Task::perform(async move { engine.add_contact(&link).await.map(|u| u.display_name).map_err(|e| e.to_string()) }, Msg::Added)
            }
            Msg::Added(r) => {
                self.adding = false;
                match r {
                    Ok(name) => {
                        self.add_text.clear();
                        self.add_box = iced::widget::text_editor::Content::new();
                        self.add_status = None;
                        self.add_open = false;
                        self.tab = FriendsTab::Pending;
                        if matches!(self.dialog, Some(Dialog::AddContact)) {
                            self.dialog = None;
                        }
                        self.contacts.invalidate();
                        Task::batch([self.flush(cx), out(Out::Toast(format!("Friend request sent to {name}")))])
                    }
                    Err(e) => {
                        self.add_status = Some(e);
                        Task::none()
                    }
                }
            }
            Msg::OpenMenu(id, acts, at) => {
                self.menu = Some((id, menu_of(&acts, cx).at(at)));
                Task::none()
            }
            Msg::Menu(m) => {
                let Some((_, menu)) = &mut self.menu else { return Task::none() };
                match menu.update(m) {
                    Outcome::Stay => Task::none(),
                    Outcome::Close => {
                        self.menu = None;
                        Task::none()
                    }
                    Outcome::Pick(a) => {
                        self.menu = None;
                        self.act(a, cx)
                    }
                }
            }
            Msg::Act(a) => {
                // An action from the profile card closes it first.
                self.card = None;
                self.act(a, cx)
            }
            Msg::Confirmed(a) => {
                self.confirm = None;
                self.act(a, cx)
            }
            Msg::CancelConfirm => {
                self.confirm = None;
                Task::none()
            }
            Msg::PanelList(list) => {
                self.panel_list = list;
                Task::none()
            }
            Msg::ShowProfile { user, community } => {
                self.profile_qr.set(&root(&user).map(|r| r.address()).unwrap_or_default());
                self.dialog = Some(Dialog::Profile { user: user.clone(), community, note: String::new(), editing_note: false });
                if let Some(q) = self.profiles.get_mut(&user) {
                    q.invalidate();
                }
                self.flush(cx)
            }
            Msg::ShowCard(card) => {
                if let Some(q) = card.as_ref().and_then(|c| self.profiles.get_mut(&c.user)) {
                    q.invalidate();
                }
                self.card = card;
                self.flush(cx)
            }
            Msg::CloseDialog => {
                self.dialog = None;
                Task::none()
            }
            Msg::NoteText(t) => {
                if let Some(Dialog::Profile { note, .. }) = &mut self.dialog {
                    *note = t.chars().take(dissent_core::MAX_NOTE_CHARS).collect();
                }
                Task::none()
            }
            Msg::EditNote(on) => {
                if let Some(Dialog::Profile { editing_note, note, user, .. }) = &mut self.dialog {
                    *editing_note = on;
                    if !on {
                        *note = self.profiles.get(user).and_then(|q| q.value()).and_then(|v| v.note.clone()).unwrap_or_default();
                    }
                }
                Task::none()
            }
            Msg::SaveNote => {
                let Some(Dialog::Profile { user, note, editing_note, .. }) = &mut self.dialog else { return Task::none() };
                *editing_note = false;
                let (user, text) = (user.clone(), note.clone());
                if let Some(q) = self.profiles.get_mut(&user) {
                    q.invalidate();
                }
                write(cx.engine, move |e| e.set_note(root(&user)?, NoteKind::Note, text).map(|_| Some("Note saved".into())).map_err(|e| e.to_string()), Vec::new())
            }
            Msg::Safety(r) => {
                if let Some(Dialog::Safety { number, .. }) = &mut self.dialog {
                    *number = Some(r);
                }
                Task::none()
            }
            Msg::SafetyMatch => {
                let Some(Dialog::Safety { user, .. }) = &self.dialog else { return Task::none() };
                let user = user.clone();
                self.dialog = None;
                if let Some(q) = self.profiles.get_mut(&user) {
                    q.invalidate();
                }
                write(cx.engine, move |e| e.mark_safety_verified(root(&user)?).map(|_| Some("Safety number marked as compared".into())).map_err(|e| e.to_string()), Vec::new())
            }
            Msg::Group(m) => {
                let Some(Dialog::NewGroup(g)) = &mut self.dialog else { return Task::none() };
                match g.update(m) {
                    group::Step::Stay => Task::none(),
                    group::Step::Cancel => {
                        self.dialog = None;
                        Task::none()
                    }
                    group::Step::Create { name, members } => {
                        let engine = cx.engine.clone();
                        Task::perform(
                            async move {
                                let ids: Result<Vec<RootId>, String> = members.iter().map(|m| root(m)).collect();
                                engine.create_group(name, ids?).await.map_err(|e| e.to_string())
                            },
                            |r| Msg::Group(group::GroupMsg::Created(r.map(|c| c.id))),
                        )
                    }
                    group::Step::Created(id) => {
                        self.dialog = None;
                        Task::batch([out(Out::ConversationsChanged), out(Out::Open(Route::Group { id }))])
                    }
                }
            }
            Msg::Switcher(m) => {
                let Some(s) = &mut self.switcher else {
                    if matches!(m, switcher::SwitcherMsg::Open) {
                        self.switcher = Some(Switcher::default());
                        return Task::batch([self.flush(cx), switcher::focus()]);
                    }
                    return Task::none();
                };
                match s.update(m) {
                    switcher::Step::Stay => Task::none(),
                    switcher::Step::Close => {
                        self.switcher = None;
                        Task::none()
                    }
                    switcher::Step::Go(route) => {
                        self.switcher = None;
                        out(Out::Open(route))
                    }
                }
            }
            Msg::Done(r, then) => {
                self.contacts.invalidate();
                let mut tasks = vec![self.flush(cx)];
                match r {
                    Ok(Some(text)) => tasks.push(out(Out::Toast(text))),
                    Ok(None) => {}
                    Err(e) => tasks.push(out(Out::Toast(e))),
                }
                tasks.extend(then.into_iter().map(out));
                Task::batch(tasks)
            }
            Msg::Copied(Ok(link)) => Task::batch([iced::clipboard::write(link), out(Out::Toast("Link copied".into()))]),
            Msg::Copied(Err(e)) => out(Out::Toast(e)),
            Msg::Out(_) => Task::none(),
        }
    }

    fn act(&mut self, a: Act, cx: &Cx) -> Task<Msg> {
        let e = cx.engine;
        let simple = |f: fn(&Engine, RootId) -> dissent_core::Result<()>, user: String, said: Option<&'static str>, then: Vec<Out>| {
            write(e, move |e| f(&e, root(&user)?).map(|_| said.map(String::from)).map_err(|e| e.to_string()), then)
        };
        match a {
            Act::Message(user) => {
                self.dialog = None;
                out(Out::Open(Route::Dm { peer: user }))
            }
            Act::Profile(user) => self.update(Msg::ShowProfile { user, community: route_community(cx.route) }, cx),
            Act::Verify(user) => {
                let (name, key_changed) = self.profile(&user).map_or_else(
                    || (self.name_of(&user).unwrap_or_else(|| "them".into()), false),
                    |p| (p.display_name.clone(), p.key_changed_ms.is_some()),
                );
                self.dialog = Some(Dialog::Safety { user: user.clone(), name, key_changed, number: None });
                let number = match cx.services {
                    Some(s) => dissent_app::identity::safety_number(s, &user).map_err(|e| e.to_string()),
                    None => Err("Safety numbers need a profile.".into()),
                };
                Task::batch([Task::done(Msg::Safety(number)), self.flush(cx)])
            }
            Act::Moderate { community, user, action } => {
                let cid = community.clone();
                write_async(
                    e,
                    move |e| async move {
                        let c = cid.parse::<dissent_core::CommunityId>().map_err(|e| e.to_string())?;
                        e.moderate(c, core_action(action), root(&user)?).await.map(|_| None).map_err(|e| e.to_string())
                    },
                    vec![Out::CommunityChanged(community)],
                )
            }
            Act::Accept(user) => write_async(
                e,
                move |e| async move { e.accept_request(root(&user)?).await.map(|u| Some(format!("You and {} are now friends", u.display_name))).map_err(|e| e.to_string()) },
                vec![Out::ConversationsChanged],
            ),
            Act::Decline(user) => simple(Engine::decline_request, user, None, Vec::new()),
            Act::Cancel(user) => simple(Engine::cancel_contact_request, user, None, Vec::new()),
            Act::Block(user) => simple(Engine::block_user, user, Some("Blocked"), vec![Out::ConversationsChanged]),
            Act::Unblock(user) => simple(Engine::unblock_user, user, Some("Unblocked"), Vec::new()),
            Act::Remove(user) => simple(Engine::remove_contact, user, Some("Contact removed"), vec![Out::ConversationsChanged]),
            Act::Ignore(user) => simple(Engine::ignore_user, user, Some("Ignored"), Vec::new()),
            Act::Unignore(user) => simple(Engine::unignore_user, user, None, Vec::new()),
            Act::CopyContactLink(user) => {
                let engine = e.clone();
                Task::perform(
                    async move { tokio::task::spawn_blocking(move || root(&user).and_then(|r| engine.peer_contact_link(r).map_err(|e| e.to_string()))).await.map_err(|e| e.to_string()).and_then(|r| r) },
                    Msg::Copied,
                )
            }
            Act::CopyAddress(user) => match root(&user) {
                Ok(r) => Task::batch([iced::clipboard::write(r.address().to_string()), out(Out::Toast("Address copied".into()))]),
                Err(e) => out(Out::Toast(e)),
            },
            Act::AskRemove { user, name } => {
                let (t, b, ok) = people::remove_contact_confirm(&name);
                self.confirm = Some(Confirm::new(t, b, ok, Act::Remove(user)).danger());
                Task::none()
            }
            Act::AskBlock { user, name } => {
                let (t, b, ok) = people::block_confirm(&name);
                self.confirm = Some(Confirm::new(t, b, ok, Act::Block(user)).danger());
                Task::none()
            }
            Act::AskLeaveGroup { id, name } => {
                let (t, b, ok) = people::leave_group_confirm(&name);
                self.confirm = Some(Confirm::new(t, b, ok, Act::LeaveGroup(id)).danger());
                Task::none()
            }
            Act::LeaveGroup(id) => write_async(
                e,
                move |e| async move {
                    let conv = id.parse::<dissent_core::ConvId>().map_err(|e| e.to_string())?;
                    e.group_leave(conv).await.map(|_| Some("You left the group".into())).map_err(|e| e.to_string())
                },
                vec![Out::ConversationsChanged, Out::Open(Route::Home)],
            ),
            Act::RemoveFromGroup { id, user } => write_async(
                e,
                move |e| async move {
                    let conv = id.parse::<dissent_core::ConvId>().map_err(|e| e.to_string())?;
                    e.group_remove(conv, root(&user)?).await.map(|_| None).map_err(|e| e.to_string())
                },
                vec![Out::ConversationsChanged],
            ),
            Act::CopyGroupInvite(id) => {
                let engine = e.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let conv = id.parse::<dissent_core::ConvId>().map_err(|e| e.to_string())?;
                            engine.create_group_invite(conv).map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                    },
                    Msg::Copied,
                )
            }
            Act::NewGroupWith(preselect) => {
                self.dialog = Some(Dialog::NewGroup(group::NewGroup::new(preselect)));
                self.contacts.invalidate();
                self.flush(cx)
            }
        }
    }

    /// The name the contact list knows for `user`.
    pub fn name_of(&self, user: &str) -> Option<String> {
        let c = self.contacts.value()?;
        c.contacts.iter().chain(&c.incoming).chain(&c.outgoing).chain(&c.blocked).find(|p| p.root_id == user).map(|p| p.display_name.clone())
    }

    /// Opens the new group dialog with nobody picked.
    pub fn new_group(&mut self, cx: &Cx) -> Task<Msg> {
        self.act(Act::NewGroupWith(Vec::new()), cx)
    }

    /// The area's dialogs, menus and confirms over everything, for `templates::host`.
    pub fn layers<'a>(&'a self, look: Look<'a>) -> Vec<Layer<'a, Msg>> {
        let mut layers = Vec::new();
        match &self.dialog {
            Some(Dialog::Profile { user, community, note, editing_note }) => {
                layers.push(Layer::new(profile::profile_dialog(self, look, user, community.as_deref(), note, *editing_note), Some(Msg::CloseDialog)));
            }
            Some(Dialog::Safety { name, key_changed, number, .. }) => {
                layers.push(Layer::new(profile::safety_dialog(look.kit, name, *key_changed, number.as_ref()), Some(Msg::CloseDialog)));
            }
            Some(Dialog::NewGroup(g)) => {
                let contacts = self.contacts.value().map_or(&[][..], |c| c.contacts.as_slice());
                layers.push(Layer::new(g.view(look, contacts).map(Msg::Group), Some(Msg::CloseDialog)));
            }
            Some(Dialog::AddContact) => layers.push(Layer::new(friends::add_dialog(self, look.kit), Some(Msg::CloseDialog))),
            Some(Dialog::ContactLink) => layers.push(Layer::new(friends::contact_dialog(self, look), Some(Msg::CloseDialog))),
            Some(Dialog::Nickname { title, text, .. }) => layers.push(Layer::new(profile::nickname_dialog(look.kit, title, text), Some(Msg::CloseDialog))),
            None => {}
        }
        if let Some(s) = &self.switcher {
            layers.push(Layer::new(s.view(look).map(Msg::Switcher), Some(Msg::Switcher(switcher::SwitcherMsg::Close))));
        }
        if let Some(c) = &self.confirm {
            layers.push(c.layer(Msg::Confirmed, Msg::CancelConfirm));
        }
        layers
    }

    /// Avatar files the area's views show, for the shell's image cache to load.
    pub fn wanted_avatars(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if let Some(c) = self.contacts.value() {
            out.extend(c.contacts.iter().chain(&c.incoming).chain(&c.outgoing).chain(&c.blocked).filter_map(|p| p.avatar.clone()));
        }
        let dialog = match &self.dialog {
            Some(Dialog::Profile { user, .. }) => Some(user),
            _ => None,
        };
        for user in dialog.into_iter().chain(self.panel.as_ref()) {
            if let Some(p) = self.profile(user) {
                out.extend(p.avatar.clone());
                out.extend(p.mutual_friends.iter().filter_map(|f| f.avatar.clone()));
            }
        }
        out
    }

    /// Puts a read profile in place (screenshot tests show a profile no engine has).
    #[cfg(test)]
    pub fn set_profile(&mut self, view: Arc<UserView>) {
        let q = self.profiles.touch(view.root_id.clone(), Query::default);
        let (task, handle) = Task::<()>::none().abortable();
        drop(task);
        let g = q.begin(handle);
        q.finish(g, view);
    }

    /// The banner pictures on screen: the open profile card's and the profile dialog's.
    pub fn wanted_banners(&self) -> Vec<String> {
        let dialog = match &self.dialog {
            Some(Dialog::Profile { user, .. }) => Some(user),
            _ => None,
        };
        let card = self.card.as_ref().map(|c| &c.user);
        dialog.into_iter().chain(card).chain(self.panel.as_ref()).filter_map(|u| self.profile(u)).filter_map(|v| look::ProfileLook::of_user(v).picture().map(str::to_string)).collect()
    }

    /// The decorations this area shows, by root id, each with whether it is shown large (and loops): the contacts'
    /// in lists, and the open profile card's, profile dialog's and DM panel's large.
    pub fn wanted_decorations(&self) -> Vec<(String, Option<dissent_core::DecorationView>, bool)> {
        let mut out = Vec::new();
        if let Some(c) = self.contacts.value() {
            out.extend(c.contacts.iter().chain(&c.incoming).chain(&c.outgoing).map(|p| (p.root_id.clone(), p.decoration.clone(), false)));
        }
        let dialog = match &self.dialog {
            Some(Dialog::Profile { user, .. }) => Some(user),
            _ => None,
        };
        let card = self.card.as_ref().map(|c| &c.user);
        for v in dialog.into_iter().chain(card).chain(self.panel.as_ref()).filter_map(|u| self.profile(u)) {
            out.push((v.root_id.clone(), v.decoration.clone(), true));
        }
        out
    }

    /// Ctrl+K, and the switcher's keys while it is open.
    pub fn subscription(&self) -> iced::Subscription<Msg> {
        switcher::subscription(self.switcher.is_some()).map(Msg::Switcher)
    }

    /// The menu open for `id`, if any.
    pub fn menu_for(&self, id: &str) -> Option<&Menu<Act>> {
        self.menu.as_ref().filter(|(m, _)| m == id).map(|(_, m)| m)
    }
}

fn route_community(route: &Route) -> Option<String> {
    match route {
        Route::Server { community, .. } => Some(community.clone()),
        _ => None,
    }
}

fn core_action(a: ModAction) -> dissent_core::ModAction {
    match a {
        ModAction::Ban => dissent_core::ModAction::Ban,
        ModAction::Unban => dissent_core::ModAction::Unban,
        ModAction::GrantModerator => dissent_core::ModAction::GrantModerator,
        ModAction::RevokeModerator => dissent_core::ModAction::RevokeModerator,
        ModAction::GrantAdmin => dissent_core::ModAction::GrantAdmin,
        ModAction::RevokeAdmin => dissent_core::ModAction::RevokeAdmin,
    }
}

/// A menu of actions, labelled as the web UI labels them.
fn menu_of(acts: &[Act], _cx: &Cx) -> Menu<Act> {
    use crate::ui::{Entry, Icon, Item};
    let entries = acts
        .iter()
        .map(|a| -> Entry<Act> {
            let item = |label: &str, icon: Icon| Item::new(label.to_string(), a.clone()).icon(icon);
            match a {
                Act::Message(_) => item("Message", Icon::MessageSquare).into(),
                Act::Profile(_) => item("Profile", Icon::User).into(),
                Act::Verify(_) => item("Verify safety number", Icon::ShieldCheck).into(),
                Act::Moderate { action, .. } => {
                    let icon = match action {
                        ModAction::Ban => Icon::Ban,
                        ModAction::Unban => Icon::Undo2,
                        ModAction::GrantModerator | ModAction::GrantAdmin => Icon::ShieldPlus,
                        ModAction::RevokeModerator | ModAction::RevokeAdmin => Icon::ShieldMinus,
                    };
                    let i = item(action.label(), icon);
                    if action.danger() { i.danger().into() } else { i.into() }
                }
                Act::Accept(_) => item("Accept", Icon::Check).into(),
                Act::Decline(_) => item("Ignore", Icon::X).into(),
                Act::Cancel(_) => item("Cancel request", Icon::X).into(),
                Act::Block(_) | Act::AskBlock { .. } => item("Block", Icon::Ban).danger().into(),
                Act::Unblock(_) => item("Unblock", Icon::Undo2).into(),
                Act::Remove(_) | Act::AskRemove { .. } => item("Remove contact", Icon::Trash2).into(),
                Act::Ignore(_) => Item::new("Ignore", a.clone()).subtitle("Hide their messages without telling them").into(),
                Act::Unignore(_) => Item::new("Unignore", a.clone()).into(),
                Act::CopyContactLink(_) => item("Copy contact link", Icon::Link).into(),
                Act::CopyAddress(_) => item("Copy user address", Icon::Copy).into(),
                Act::AskLeaveGroup { .. } | Act::LeaveGroup(_) => item("Leave group", Icon::LogOut).danger().into(),
                Act::RemoveFromGroup { .. } => item("Remove from group", Icon::Trash2).danger().into(),
                Act::CopyGroupInvite(_) => item("Copy group invite link", Icon::Link).into(),
                Act::NewGroupWith(_) => item("Add friends to group", Icon::UserPlus).into(),
            }
        })
        .collect();
    Menu::new(entries)
}

/// The Friends page, for the Home route's main pane.
pub fn view<'a>(state: &'a State, look: Look<'a>) -> Pane<'a, Msg> {
    friends_view(state, look.kit, look.images, look.conversations)
}

/// The Friends page's right column (Active Now), beside [`view`].
pub fn friends_aside<'a>(state: &'a State, look: Look<'a>) -> Element<'a, Msg> {
    friends::active_now_column(state, look.images, look.conversations)
}
