//! Messaging: the open conversation's timeline (a server channel, a direct conversation or a group), its composer,
//! message actions, attachments, typing and read state. A port of the web UI's `components/chat/*`,
//! `components/dm/*`, `lib/chat.ts`, `lib/chat-actions.ts`, `lib/attachments.ts` and `lib/typing*.ts`, on the area
//! contract in `areas/mod.rs`. The app wires it in as `areas/chat/WIRING.md` says.
//!
//! Things the area cannot do itself (open a link or a file, join a server, go to another place, refresh the sidebar's
//! counts) leave it as [`Msg::Out`], which the app handles; the area never handles an `Out` itself.

pub mod attachments;
pub mod composer;
pub mod invite;
pub mod item;
mod overhang;
pub mod pictures;
pub mod poll;
pub mod rich;
pub mod target;
pub mod timeline;
pub mod typing;
mod view;

pub use view::{saved_row, Chrome};

#[cfg(test)]
mod frames;
#[cfg(test)]
mod opening;
#[cfg(test)]
mod poll_shots;
#[cfg(test)]
mod shots;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use dissent_core::{Engine, EngineEvent, Mentions, ReactionView, RootId};
use dissent_ui_model::history::{widen_step, Widen, HISTORY_CAP};
use dissent_ui_model::links::{self, MessageLink};
use dissent_ui_model::markdown;
use dissent_ui_model::mentions::{self, MentionMember};
use dissent_ui_model::ui_prefs::Density;
use iced::widget::{operation, text_editor};
use iced::{Subscription, Task};

use self::composer::{Composer, Drafts, Key2, Reply};
use self::item::Item;
use self::pictures::Pictures;
use self::rich::Link;
use self::target::{Staged, Target};
use self::timeline::Timeline;
use self::typing::{Signal, Throttle};
use super::Cx;
use crate::store::lru::Lru;
use crate::store::query::Query;
use crate::store::{fetch, limits};
use crate::ui::{Confirm, Icon, Item as MenuItem, Kit, Layer, Menu, MenuMsg, Outcome};

/// Reactions the menu's quick row remembers counts for.
const QUICK_KEPT: usize = 32;
/// The quick row before the user has reacted with anything (`lib/quick-reactions.ts`).
pub const QUICK_DEFAULTS: [&str; 4] = ["😆", "👍", "💡", "✅"];
/// How close to the top of the list (in pixels) an older page is read.
const OLDER_AT_PX: f32 = 240.0;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// What the open place is, for names, mentions, permissions and limits.
#[derive(Debug, Default)]
pub struct PlaceInfo {
    pub me: String,
    pub my_name: String,
    /// The channel's name ("general", shown after a `#`), or the person's or group's name.
    pub title: String,
    /// The other person, in a direct conversation.
    pub peer: Option<String>,
    /// A group's members (root id, name), in the order the engine lists them.
    pub group: Vec<(String, String)>,
    /// Display names by root id, for a conversation's messages, which carry none.
    pub names: HashMap<String, String>,
    /// Avatar picture paths by root id, for the app's picture cache (the shell loads them).
    pub avatars: HashMap<String, String>,
    pub members: Vec<MentionMember>,
    /// The user may mention everyone here.
    pub everyone: bool,
    /// Owner, admin or moderator of the server: may delete others' messages.
    pub moderator: bool,
    pub slowmode_s: u32,
    pub upload_limit: u64,
    pub pinned: Vec<String>,
    pub max_download: u64,
}

impl PlaceInfo {
    /// Reads the place. Blocking: run it on the blocking pool.
    pub fn read(engine: &Engine, target: &Target) -> Result<Self, String> {
        let me = engine.me();
        let limits = engine.size_limits();
        let mut info = PlaceInfo {
            me: me.root_id.clone(),
            my_name: me.display_name.clone(),
            upload_limit: limits.max_upload.min(dissent_ui_model::format::MAX_FILE_BYTES),
            max_download: limits.max_download,
            ..Default::default()
        };
        info.names.insert(me.root_id.clone(), me.display_name.clone());
        if let Some(a) = &me.avatar {
            info.avatars.insert(me.root_id.clone(), a.clone());
        }
        match target {
            Target::Channel { community, channel } => {
                let id = community.parse().map_err(|_| format!("bad id {community}"))?;
                let view = engine.community_view(id).map_err(|e| e.to_string())?;
                let ch = view.channels.iter().find(|c| c.id == *channel);
                info.title = ch.map_or_else(|| "unknown".into(), |c| c.name.clone());
                info.slowmode_s = ch.map_or(0, |c| c.slowmode_s);
                info.everyone = view.can_mention_everyone;
                info.moderator = matches!(view.my_role.as_str(), "owner" | "admin" | "moderator");
                info.upload_limit = info.upload_limit.min(view.max_file_size);
                for m in &view.members {
                    info.names.insert(m.root_id.clone(), m.display_name.clone());
                    if let Some(a) = &m.avatar {
                        info.avatars.insert(m.root_id.clone(), a.clone());
                    }
                    info.members.push(MentionMember {
                        root_id: m.root_id.clone(),
                        display_name: m.display_name.clone(),
                        handle: m.handle.clone(),
                        banned: m.banned,
                        online: None,
                        status: Some(format!("{:?}", m.status).to_lowercase()),
                    });
                }
                info.pinned = target.pinned(engine);
            }
            Target::Dm { peer } => {
                let conv = engine.conversations().into_iter().find(|c| c.kind == "dm" && c.peer == *peer);
                let name = conv.as_ref().map_or_else(|| peer.chars().take(8).collect(), |c| c.display_name.clone());
                info.title = name.clone();
                info.peer = Some(peer.clone());
                if let Some(a) = conv.as_ref().and_then(|c| c.avatar.clone()) {
                    info.avatars.insert(peer.clone(), a);
                }
                info.names.insert(peer.clone(), name.clone());
                info.members.push(MentionMember { root_id: peer.clone(), display_name: name, ..Default::default() });
            }
            Target::Group { id } => {
                let conv = engine.conversations().into_iter().find(|c| c.id == *id);
                if let Some(c) = conv {
                    info.title = if c.display_name.is_empty() { c.name.clone() } else { c.display_name.clone() };
                    for m in &c.members {
                        info.group.push((m.root_id.clone(), m.display_name.clone()));
                        if let Some(a) = &m.avatar {
                            info.avatars.insert(m.root_id.clone(), a.clone());
                        }
                        info.names.insert(m.root_id.clone(), m.display_name.clone());
                        info.members.push(MentionMember { root_id: m.root_id.clone(), display_name: m.display_name.clone(), ..Default::default() });
                    }
                }
            }
        }
        Ok(info)
    }

    /// The name a message shows for its author.
    pub fn name_of<'a>(&'a self, item: &'a Item) -> &'a str {
        if !item.author_name.is_empty() {
            return &item.author_name;
        }
        self.names.get(&item.author).map_or_else(|| item.author.get(..8).unwrap_or(&item.author), String::as_str)
    }
}

/// A question the chat asks before acting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// Delete a message.
    Delete(String),
    /// A masked link whose label names another site: show where it really goes.
    WrongSite { href: String, shown: String },
    /// Files over this device's download limit: fetch them anyway?
    DownloadAnyway { message: String, ids: Vec<String>, note: String },
}

/// What the area asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// Open an http(s) link, through the app's external-link confirm (dialogs/external-link.tsx).
    OpenLink(String),
    /// Open a saved file with the system's default app. The path was checked: Dissent saved it and it cannot run code.
    OpenFile(PathBuf),
    /// Show a saved file in its folder. Checked: Dissent saved it.
    RevealFile(PathBuf),
    /// Go to a server: the invite card's Joined button, and after its Join went through.
    OpenServer(String),
    /// Go to another conversation and show a message there.
    Jump { target: Target, message: String },
    /// Show a person's profile card.
    Profile(String),
    /// Read state changed: the sidebar's and rail's unread and mention counts need a read.
    CountsChanged,
    /// A short confirmation for the toaster ("Copied", "Saved").
    Toast(String),
    /// The header's member-list button: show or hide the member list beside the channel or group.
    ToggleMembers,
    /// The header's Phone (or, in a direct conversation, Video) button: call the open conversation.
    StartCall { video: bool },
    /// The header's "Add friends to group" in a direct conversation: a new group with this person (root id, name).
    NewGroupWith(String, String),
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// The app opened a conversation, or none.
    Open(Option<Target>),
    /// The user's "Convert emoticons to emoji" setting.
    SetConvertEmoticons(bool),
    /// Settings › Appearance › Message density: the rows' spacing.
    SetDensity(Density),

    Newest(Target, u64, Result<(Vec<Item>, Option<u64>), String>),
    Older(Target, u64, Result<Vec<Item>, String>),
    Place(Target, u64, Result<Arc<PlaceInfo>, String>),
    Typers(Target, u64, Result<Arc<Vec<String>>, String>),
    Picture(pictures::Loaded),

    Scrolled(iced::widget::scrollable::Viewport),
    Hover(Option<String>),
    /// Open a message's menu: at the right-click (its offset in the row), or under the toolbar's More (`None`).
    OpenMenu(String, Option<iced::Vector>),
    MenuNav(MenuMsg),
    /// The header's More: its menu, which shows or hides the member list (`true`: the list is open now).
    OpenHeaderMenu(bool),
    Link(String, Link),
    TogglePins,
    /// The header's search: messages that contain it, or whose author's name does.
    Filter(String),
    /// The composer's emoji button: open or close its picker.
    ComposerPicker(bool),
    /// An emoji from the composer's picker, inserted at the caret.
    InsertEmoji(String),

    Edit(text_editor::Action),
    Key(Key2),
    PickMention(usize),
    CancelReply,
    Sent(Target, u64, Result<String, String>),
    Unstage(usize),
    Attach,
    Picked(Vec<PathBuf>),
    Staged(Target, Result<Vec<Staged>, String>),
    FileDropped(PathBuf),
    DropHover(bool),

    Reply(String),
    StartEdit(String),
    EditAction(text_editor::Action),
    EditKey(Key2),
    Edited(Target, String, Result<(), String>, (String, bool)),
    AskDelete(String),
    React(String, String),
    Reacted(Target, String, Result<(), String>, Vec<ReactionView>),
    Picker(Option<String>),
    PickerQuery(String),
    CopyText(String),
    CopyLink(String),
    Pin(String, bool),
    Bookmark(String),
    MarkUnread(String),
    Retry(String),

    Download { message: String, attachment: String },
    DownloadAll(String),
    Downloaded { message: String, over: Vec<String>, note: String, error: Option<String> },
    Pause(String),
    Cancel(String),
    OpenFile(String),
    RevealFile(String),

    /// The invite card's Show preview (or Try again): ask a member for the preview.
    ShowInvite(String),
    InviteLoaded(String, Result<Arc<dissent_core::InvitePreviewView>, String>),
    /// The invite card's Join: join from the card, as `invite-card.tsx` does, with no dialog.
    JoinInvite(String),
    InviteJoined(String, Result<String, String>),
    JumpTo(MessageLink),

    Confirm,
    Dismiss,
    DismissError,
    Tick,
    /// An engine write finished: on failure its error shows; either way the timeline is read again.
    Done(Result<(), String>),
    /// Read state was written: the counts change.
    MarkedRead(Result<(), String>),
    /// The composer's "+": its menu (Upload a File, Create Poll).
    OpenComposerMenu,
    /// The Create a Poll dialog and the poll cards.
    Poll(poll::PollMsg),
    Out(Out),
}

pub struct State {
    open: Option<Target>,
    timelines: Lru<Target, Timeline>,
    place: Query<Arc<PlaceInfo>>,
    typers: Query<Arc<Vec<String>>>,
    composer: Composer,
    drafts: Drafts,
    throttle: Throttle,
    /// A message being edited in place, with its own editor.
    editing: Option<(String, Composer)>,
    hovered: Option<String>,
    menu: Option<MessageMenu>,
    picker: Option<String>,
    picker_query: String,
    dialog: Option<Confirm<Dialog>>,
    /// Revealed spoilers by message, for the open conversation.
    revealed: HashMap<String, Vec<u32>>,
    pictures: Pictures,
    invites: invite::Invites,
    quick: Vec<(String, u32)>,
    show_pins: bool,
    filter: String,
    composer_picker: bool,
    at_bottom: bool,
    list: iced::widget::Id,
    error: Option<String>,
    next_local: u64,
    /// The composer's content of each send in flight, to put back if it fails.
    unsent: HashMap<u64, composer::Draft>,
    convert_emoticons: bool,
    dropping: bool,
    slow_until: Option<u64>,
    /// The speed and stall clock of each file moving in the open conversation, by attachment id.
    pub(crate) meters: dissent_ui_model::transfer::Meters,
    /// When the meters were last read: the latest progress report or tick.
    pub(crate) meter_now: u64,
    density: Density,
    /// The Create a Poll dialog, while it is open.
    poll_form: Option<poll::Form>,
    /// The poll cards' picks and toggles.
    poll_cards: poll::Cards,
}

/// An open message menu: whose, and whether it opened at the pointer or under the toolbar's More.
struct MessageMenu {
    id: String,
    menu: Menu<Msg>,
    at_pointer: bool,
}

/// The kit confirm for one of the area's questions.
fn confirm_of(d: Dialog) -> Confirm<Dialog> {
    let (title, body, ok, danger) = match &d {
        Dialog::Delete(_) => ("Delete message".to_string(), "Delete this message for everyone? This can't be undone.".to_string(), "Delete".to_string(), true),
        Dialog::WrongSite { href, shown } => {
            ("This link goes somewhere else".into(), format!("The link says {shown}, but it opens {href}. Open it anyway?"), "Open link".into(), false)
        }
        Dialog::DownloadAnyway { ids, note, .. } => {
            let ok = if ids.len() == 1 { "Download anyway".to_string() } else { format!("Download {} anyway", ids.len()) };
            ("Download anyway?".into(), note.clone(), ok, false)
        }
    };
    let c = Confirm::new(title, body, ok, d);
    if danger {
        c.danger()
    } else {
        c
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: None,
            timelines: Lru::new(limits::TIMELINES),
            place: Query::default(),
            typers: Query::default(),
            composer: Composer::default(),
            drafts: Drafts::default(),
            throttle: Throttle::default(),
            editing: None,
            hovered: None,
            menu: None,
            picker: None,
            picker_query: String::new(),
            dialog: None,
            revealed: HashMap::new(),
            pictures: Pictures::default(),
            invites: invite::Invites::default(),
            quick: Vec::new(),
            show_pins: false,
            filter: String::new(),
            composer_picker: false,
            at_bottom: true,
            list: iced::widget::Id::unique(),
            error: None,
            next_local: 1,
            unsent: HashMap::new(),
            convert_emoticons: true,
            dropping: false,
            slow_until: None,
            meters: Default::default(),
            meter_now: 0,
            density: Density::default(),
            poll_form: None,
            poll_cards: poll::Cards::default(),
        }
    }
}

fn place_key(t: &Target) -> String {
    t.key()
}

/// The engine form of the mentions a text still carries.
fn mentions_of(text: &str, picks: &[mentions::MentionPick]) -> Mentions {
    let kept = mentions::picks_in_text(text, picks);
    match mentions::mention_arg(&kept) {
        Some(arg) => Mentions {
            users: arg.users.iter().filter_map(|id| id.parse::<RootId>().ok()).map(|r| *r.as_bytes()).collect(),
            everyone: arg.everyone,
        },
        None => Mentions::default(),
    }
}

impl State {
    pub fn open(&self) -> Option<&Target> {
        self.open.as_ref()
    }

    /// The open conversation's timeline.
    pub fn timeline(&self) -> Option<&Timeline> {
        self.timelines.get(self.open.as_ref()?)
    }

    fn timeline_mut(&mut self) -> Option<&mut Timeline> {
        let t = self.open.clone()?;
        self.timelines.get_mut(&t)
    }

    pub fn place(&self) -> Option<&PlaceInfo> {
        self.place.value().map(|p| &**p)
    }

    pub fn composer_text(&self) -> String {
        self.composer.text()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref().map(|c| &c.action)
    }

    pub fn density(&self) -> Density {
        self.density
    }

    /// The open message menu, if it is `id`'s.
    pub fn menu_for(&self, id: &str) -> Option<&Menu<Msg>> {
        self.menu.as_ref().filter(|m| m.id == id).map(|m| &m.menu)
    }

    fn pointer_menu_for(&self, id: &str) -> Option<&Menu<Msg>> {
        self.menu.as_ref().filter(|m| m.id == id && m.at_pointer).map(|m| &m.menu)
    }

    fn button_menu_for(&self, id: &str) -> Option<&Menu<Msg>> {
        self.menu.as_ref().filter(|m| m.id == id && !m.at_pointer).map(|m| &m.menu)
    }

    /// The area's question as a dialog layer, for the app to host over the window.
    pub fn layers(&self, kit: &Kit) -> Vec<Layer<'_, Msg>> {
        let mut out: Vec<Layer<'_, Msg>> = self.poll_layer(kit).into_iter().collect();
        out.extend(self.dialog.iter().map(|c| c.layer(|_| Msg::Confirm, Msg::Dismiss)));
        out
    }

    /// Opens the composer's "+" menu: Upload a File and Create Poll, as Discord's menu has them.
    fn open_composer_menu(&mut self) {
        self.picker = None;
        self.composer_picker = false;
        let entries = vec![
            MenuItem::new("Upload a File", Msg::Attach).icon(Icon::Upload).into(),
            MenuItem::new("Create Poll", Msg::Poll(poll::PollMsg::Open)).icon(Icon::ChartBar).into(),
        ];
        self.menu = Some(MessageMenu { id: view::COMPOSER_MENU.into(), at_pointer: false, menu: Menu::new(entries) });
    }

    /// The Create a Poll dialog's content, while it is open.
    pub fn poll_form(&self) -> Option<&poll::Form> {
        self.poll_form.as_ref()
    }

    pub fn typers(&self) -> &[String] {
        self.typers.value().map_or(&[], |v| v.as_slice())
    }

    pub fn staged(&self) -> &[Staged] {
        &self.composer.staged
    }

    pub fn timelines_len(&self) -> usize {
        self.timelines.len()
    }

    pub fn drafts_len(&self) -> usize {
        self.drafts.len()
    }

    /// Marks what an engine event makes stale. Returns true when the area wants a flush.
    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        let open = self.open.clone();
        let stale = |this: &mut Self, t: Target| {
            if let Some(tl) = this.timelines.get_mut(&t) {
                tl.newest.invalidate();
            }
            open.as_ref() == Some(&t)
        };
        match event {
            EngineEvent::Message { community_id, channel_id } | EngineEvent::MessagesChanged { community_id, channel_id } => {
                stale(self, Target::Channel { community: community_id.clone(), channel: channel_id.clone() })
            }
            EngineEvent::Dm { peer } | EngineEvent::DmChanged { peer } => stale(self, Target::Dm { peer: peer.clone() }),
            EngineEvent::Group { group_id } => stale(self, Target::Group { id: group_id.clone() }),
            EngineEvent::ConversationChanged { id } => {
                let here = stale(self, Target::Group { id: id.clone() });
                if here {
                    self.place.invalidate();
                }
                here
            }
            EngineEvent::AttachmentProgress { message_id, attachment_id, progress } => {
                let now = now_ms();
                if let Some(tl) = self.timeline_mut() {
                    tl.progress(message_id, attachment_id, *progress);
                    if let Some(size) = tl.attachment_size(message_id, attachment_id) {
                        self.meters.note(attachment_id, now, (progress.clamp(0.0, 1.0) * size as f64) as u64);
                        self.meter_now = now;
                    }
                }
                false
            }
            EngineEvent::UploadPreparing { path, progress } => {
                if let Some(tl) = self.timeline_mut() {
                    tl.preparing(path, *progress);
                }
                false
            }
            EngineEvent::UploadProgress { attachment_id, upload } => {
                if let Some(tl) = self.timeline_mut() {
                    tl.upload(attachment_id, upload);
                }
                false
            }
            EngineEvent::AttachmentChanged { .. } => match self.timeline_mut() {
                Some(tl) => {
                    tl.newest.invalidate();
                    true
                }
                None => false,
            },
            EngineEvent::TransfersChanged => match self.timeline_mut() {
                Some(tl) if tl.shows_moving_file() => {
                    tl.newest.invalidate();
                    true
                }
                _ => false,
            },
            EngineEvent::TypingChanged { target } => {
                let here = open.as_ref().is_some_and(|t| t.is_typing_target(target));
                if here {
                    self.typers.invalidate();
                }
                here
            }
            EngineEvent::CommunityUpdated { community_id } => {
                let here = open.as_ref().and_then(Target::community) == Some(community_id.as_str());
                if here {
                    self.place.invalidate();
                }
                here
            }
            EngineEvent::CommunitiesChanged | EngineEvent::ContactsChanged => {
                self.place.invalidate();
                open.is_some()
            }
            _ => false,
        }
    }

    /// The server icons and banners the invite cards show, for the shell's image cache to load: (avatars, pictures).
    pub fn wanted_pictures(&self) -> (Vec<String>, Vec<String>) {
        self.invites.wanted_pictures()
    }

    /// Reads the open conversation's stale queries through `store::fetch`. Called once per coalesced flush, and by
    /// the area itself after its own writes.
    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        let engine = cx.engine;
        let mut tasks = Vec::new();
        if let Some(tl) = self.timelines.get_mut(&target).filter(|t| t.newest.needs_fetch()) {
            let (t, k) = (target.clone(), target.clone());
            tasks.push(read_page(
                &mut tl.newest,
                engine,
                move |e| {
                    let page = t.page(&e, None, dissent_ui_model::history::MSG_LIMIT)?;
                    Ok((page, e.read_marker(&place_key(&t))))
                },
                move |g, r| Msg::Newest(k, g, r),
            ));
        }
        if self.place.needs_fetch() {
            let (t, k, k2) = (target.clone(), target.clone(), target.clone());
            tasks.push(fetch(
                &mut self.place,
                engine,
                move |e| PlaceInfo::read(&e, &t).map(Arc::new),
                move |g, v| Msg::Place(k, g, Ok(v)),
                move |g, e| Msg::Place(k2, g, Err(e)),
            ));
        }
        if self.typers.needs_fetch() {
            let (t, k, k2) = (target.clone(), target.clone(), target);
            tasks.push(fetch(
                &mut self.typers,
                engine,
                move |e| Ok(Arc::new(e.typing_in(t.typing()?))),
                move |g, v| Msg::Typers(k, g, Ok(v)),
                move |g, e| Msg::Typers(k2, g, Err(e)),
            ));
        }
        Task::batch(tasks)
    }

    /// Reads the next older page when the list is near its top.
    fn read_older(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        let Some(tl) = self.timelines.get_mut(&target).filter(|t| t.wants_older()) else { return Task::none() };
        let Some(before) = tl.oldest_id().map(str::to_owned) else { return Task::none() };
        let (t, k) = (target.clone(), target);
        read_page(
            tl.older.insert(Query::default()),
            cx.engine,
            move |e| t.page(&e, Some(&before), dissent_ui_model::history::MSG_LIMIT),
            move |g, r| Msg::Older(k, g, r),
        )
    }

    /// Starts reading the pictures the newest messages show.
    fn want_pictures(&mut self, engine: &Engine) -> Task<Msg> {
        let Some(tl) = self.timeline() else { return Task::none() };
        let mut sources = Vec::new();
        for m in tl.items.iter().rev().take(60) {
            for a in &m.attachments {
                if let Some(s) = attachments::picture_of(a) {
                    sources.push(s);
                }
            }
            for e in &m.embeds {
                if let Some(p) = &e.image {
                    sources.push(pictures::Source::Sealed(p.into()));
                }
            }
        }
        Task::batch(sources.into_iter().filter_map(|s| self.pictures.load(engine, s)).map(|t| t.map(Msg::Picture)))
    }

    fn mark_read(&mut self, engine: &Engine) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        let Some(tl) = self.timelines.get_mut(&target) else { return Task::none() };
        let newest = tl.newest_id().map(str::to_owned);
        if newest.is_none() || tl.read_up_to == newest {
            return Task::none();
        }
        tl.read_up_to = newest;
        let engine = engine.clone();
        Task::perform(
            async move { tokio::task::spawn_blocking(move || target.mark_read(&engine)).await.map_err(|e| e.to_string()).and_then(|r| r) },
            Msg::MarkedRead,
        )
    }

    fn signal(&mut self, engine: &Engine, signal: Signal) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        if signal == Signal::None {
            return Task::none();
        }
        let engine = engine.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let t = target.typing()?;
                    if signal == Signal::Typing { engine.typing(t) } else { engine.stop_typing(t) }.map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r)
            },
            // A typing signal that did not go out is not worth a word to the user.
            |_| Msg::Done(Ok(())),
        )
    }

    /// Runs a blocking engine call and reports it as `Done`.
    fn blocking(engine: &Engine, f: impl FnOnce(&Engine) -> Result<(), String> + Send + 'static) -> Task<Msg> {
        let engine = engine.clone();
        Task::perform(
            async move { tokio::task::spawn_blocking(move || f(&engine)).await.map_err(|e| e.to_string()).and_then(|r| r) },
            Msg::Done,
        )
    }

    fn find(&self, id: &str) -> Option<&Item> {
        self.timeline()?.find(id)
    }

    fn is_mine(&self, item: &Item) -> bool {
        self.place().is_some_and(|p| p.me == item.author)
    }

    /// Whether a message can be edited, once it is ours: sent, readable, not deleted, and not a poll (its author
    /// ends a poll instead).
    fn editable(&self, item: &Item) -> bool {
        !item.locked && !item.deleted && !item.pending && item.local.is_none() && item.poll.is_none()
    }

    /// Our newest editable message in the open conversation.
    fn last_editable(&self) -> Option<&Item> {
        self.timeline()?.items.iter().rev().find(|m| self.is_mine(m) && self.editable(m))
    }

    /// The quick row: the four reactions used most, then the defaults.
    pub fn quick_reactions(&self) -> Vec<String> {
        let mut used = self.quick.clone();
        used.sort_by_key(|a| std::cmp::Reverse(a.1));
        let mut out: Vec<String> = used.into_iter().map(|(e, _)| e).take(4).collect();
        for d in QUICK_DEFAULTS {
            if out.len() == 4 {
                break;
            }
            if !out.iter().any(|e| e == d) {
                out.push(d.to_string());
            }
        }
        out
    }

    fn note_reaction(&mut self, emoji: &str) {
        match self.quick.iter_mut().find(|(e, _)| e == emoji) {
            Some((_, n)) => *n += 1,
            None => {
                if self.quick.len() >= QUICK_KEPT {
                    self.quick.sort_by_key(|a| std::cmp::Reverse(a.1));
                    self.quick.pop();
                }
                self.quick.push((emoji.to_string(), 1));
            }
        }
    }

    fn slowmode_left(&self, now: u64) -> Option<u64> {
        self.slow_until.filter(|&u| u > now).map(|u| (u - now).div_ceil(1000))
    }

    /// Opens a conversation: the current draft is kept, the next one's draft comes back, its timeline is read.
    fn switch(&mut self, next: Option<Target>, cx: &Cx) -> Task<Msg> {
        if next == self.open {
            return Task::none();
        }
        let mut tasks = Vec::new();
        if let Some(prev) = self.open.take() {
            let draft = std::mem::take(&mut self.composer).to_draft();
            self.drafts.put(prev.clone(), draft);
            let stop = self.throttle.stop(&prev.key());
            self.open = Some(prev);
            tasks.push(self.signal(cx.engine, stop));
        }
        self.open = next.clone();
        self.place = Query::default();
        self.typers = Query::default();
        self.editing = None;
        self.hovered = None;
        self.menu = None;
        self.picker = None;
        self.dialog = None;
        self.revealed.clear();
        self.show_pins = false;
        self.filter.clear();
        self.composer_picker = false;
        self.at_bottom = true;
        self.error = None;
        self.slow_until = None;
        let Some(target) = next else {
            return Task::batch(tasks);
        };
        self.composer = Composer::from_draft(self.drafts.take(&target));
        let tl = self.timelines.touch(target.clone(), Timeline::default);
        tl.newest.invalidate();
        tl.focus = None;
        tl.read_up_to = None;
        tasks.push(self.to_newest());
        tasks.push(self.flush(cx));
        Task::batch(tasks)
    }

    /// Scrolls the list to its newest message. The list is anchored at the bottom, so its offsets count up from the
    /// newest row: 0 is the newest message whatever loads above it.
    fn to_newest(&self) -> Task<Msg> {
        operation::scroll_to(self.list.clone(), operation::AbsoluteOffset { x: None, y: Some(0.0) })
    }

    fn send(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        let now = now_ms();
        if let Some(left) = self.slowmode_left(now) {
            self.error = Some(format!("Slowmode is on. You can send again in {left} s."));
            return Task::none();
        }
        let snap = composer::snapshot(&self.composer.content);
        if snap.text.trim().is_empty() && self.composer.staged.is_empty() {
            return Task::none();
        }
        let limit = self.place().map_or(dissent_ui_model::format::DEFAULT_LIMIT, |p| p.upload_limit);
        if self.composer.staged.iter().any(|f| composer::over_limit(f, limit)) {
            self.error = Some(format!("Remove the files over {} to send.", dissent_ui_model::format::limit_label(limit)));
            return Task::none();
        }
        let text = if self.convert_emoticons { dissent_ui_model::emoticons::convert_emoticons(&snap.text, false) } else { snap.text.clone() };
        let text = dissent_ui_model::text::js_trim(&text).to_string();
        let mentions = mentions_of(&text, &self.composer.picks);
        let reply = self.composer.reply.clone();
        let files = std::mem::take(&mut self.composer.staged);
        let draft = composer::Draft { text: snap.text, caret: snap.caret, picks: self.composer.picks.clone(), reply: reply.clone(), staged: files.clone() };
        let local = self.next_local;
        self.next_local += 1;
        self.unsent.insert(local, draft);
        let me = self.place().map(|p| p.me.clone()).unwrap_or_default();
        let preview = reply.as_ref().map(|r| dissent_core::ReplyPreview {
            id: r.id.clone(),
            author: String::new(),
            author_name: r.author_name.clone(),
            text: self.find(&r.id).map(|m| m.text.chars().take(120).collect()),
            locked: false,
        });
        let shown = if files.is_empty() { text.clone() } else if text.is_empty() { item::files_label(files.len()) } else { text.clone() };
        let preparing = files.iter().enumerate().map(|(i, f)| attachments::preparing(f, format!("local-{local}-{i}"))).collect();
        if let Some(tl) = self.timeline_mut() {
            tl.push_sending(local, &me, shown, now, preview);
            tl.stage_sending_files(local, preparing);
        }
        self.composer.clear();
        self.error = None;
        let stop = self.throttle.stop(&target.key());
        let engine = cx.engine.clone();
        let t = target.clone();
        let reply_id = reply.map(|r| r.id);
        let send = Task::perform(
            async move {
                if files.is_empty() {
                    t.send(engine, text, reply_id, mentions).await
                } else {
                    let outgoing = files.into_iter().map(|f| dissent_core::OutgoingFile { path: f.path, scrub: None }).collect();
                    t.send_files(engine, outgoing, text, mentions).await
                }
            },
            move |r| Msg::Sent(target.clone(), local, r),
        );
        self.at_bottom = true;
        Task::batch([
            send,
            self.signal(cx.engine, stop),
            self.to_newest(),
        ])
    }

    /// Everything on screen is stale (the event stream lagged): read it all again.
    pub fn resync(&mut self, cx: &Cx) -> Task<Msg> {
        self.place.invalidate();
        self.typers.invalidate();
        self.reread(cx)
    }

    fn reread(&mut self, cx: &Cx) -> Task<Msg> {
        if let Some(tl) = self.timeline_mut() {
            tl.newest.invalidate();
        }
        self.flush(cx)
    }

    /// Asks for every fetchable file of a message; those over the download limit are asked about once, together.
    fn download(&mut self, cx: &Cx, message: String, ids: Vec<String>, anyway: bool) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        let engine = cx.engine.clone();
        Task::perform(
            async move {
                let (mut over, mut note, mut error) = (Vec::new(), String::new(), None);
                for id in ids {
                    match target.download(engine.clone(), message.clone(), id.clone(), anyway).await {
                        Ok(()) => {}
                        Err(e) if e.contains(dissent_core::OVER_DOWNLOAD_LIMIT) => {
                            note = e.rsplit_once(&format!("{}: ", dissent_core::OVER_DOWNLOAD_LIMIT)).map_or(e.clone(), |(_, n)| n.to_string());
                            over.push(id);
                        }
                        Err(e) => error = Some(e),
                    }
                }
                Msg::Downloaded { message, over, note, error }
            },
            |m| m,
        )
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        let engine = cx.engine;
        match msg {
            Msg::Open(next) => self.switch(next, cx),
            Msg::SetConvertEmoticons(on) => {
                self.convert_emoticons = on;
                Task::none()
            }
            Msg::SetDensity(d) => {
                self.density = d;
                Task::none()
            }

            Msg::Newest(target, g, result) => {
                let Some(tl) = self.timelines.get_mut(&target) else { return Task::none() };
                match result {
                    Ok((page, seen)) => {
                        if !tl.loaded() {
                            tl.seen_before = seen;
                        }
                        let arrived = tl.land_newest(g, page, target.is_channel());
                        if self.open.as_ref() != Some(&target) {
                            return Task::none();
                        }
                        let first_read = self.timeline().is_some_and(|t| t.read_up_to.is_none());
                        let mut tasks = vec![self.want_pictures(engine)];
                        if self.at_bottom && (arrived || first_read) {
                            tasks.push(self.mark_read(engine));
                        }
                        tasks.push(self.continue_jump(cx));
                        // An event that came in while this read ran left the query stale: read again.
                        tasks.push(self.flush(cx));
                        Task::batch(tasks)
                    }
                    Err(e) => {
                        tl.newest.fail(g);
                        tracing::warn!(%e, "chat page read failed");
                        Task::none()
                    }
                }
            }
            Msg::Older(target, g, result) => {
                let Some(tl) = self.timelines.get_mut(&target) else { return Task::none() };
                match result {
                    Ok(page) => {
                        tl.land_older(g, page);
                        if self.open.as_ref() == Some(&target) {
                            return Task::batch([self.want_pictures(engine), self.continue_jump(cx)]);
                        }
                        Task::none()
                    }
                    Err(e) => {
                        tl.older_failed(g);
                        self.error = Some(e);
                        Task::none()
                    }
                }
            }
            Msg::Place(target, g, result) => {
                if self.open.as_ref() == Some(&target) {
                    match result {
                        Ok(v) => {
                            if self.place.finish(g, v) {
                                return self.flush(cx);
                            }
                        }
                        Err(e) => {
                            tracing::warn!(%e, "chat place read failed");
                            self.place.fail(g);
                        }
                    }
                }
                Task::none()
            }
            Msg::Typers(target, g, result) => {
                if self.open.as_ref() == Some(&target) {
                    match result {
                        Ok(v) => {
                            if self.typers.finish(g, v) {
                                return self.flush(cx);
                            }
                        }
                        Err(_) => self.typers.fail(g),
                    }
                }
                Task::none()
            }
            Msg::Picture(loaded) => {
                self.pictures.on_loaded(loaded);
                Task::none()
            }

            Msg::Scrolled(viewport) => {
                let from_bottom = viewport.absolute_offset().y;
                let from_top = viewport.absolute_offset_reversed().y;
                let was = self.at_bottom;
                self.at_bottom = from_bottom < 8.0;
                let mut tasks = Vec::new();
                if from_top < OLDER_AT_PX {
                    tasks.push(self.read_older(cx));
                }
                if self.at_bottom && !was {
                    tasks.push(self.mark_read(engine));
                }
                Task::batch(tasks)
            }
            Msg::Hover(id) => {
                self.hovered = id;
                Task::none()
            }
            Msg::OpenMenu(id, at) => {
                self.picker = None;
                self.menu = view::menu_entries(self, &id).map(|entries| {
                    let menu = Menu::new(entries);
                    MessageMenu { id, at_pointer: at.is_some(), menu: match at {
                        Some(at) => menu.at(at),
                        None => menu,
                    } }
                });
                Task::none()
            }
            Msg::OpenComposerMenu => {
                self.open_composer_menu();
                Task::none()
            }
            Msg::Poll(m) => self.update_poll(m, cx),
            Msg::OpenHeaderMenu(members_open) => {
                self.picker = None;
                let label = if members_open { "Hide member list" } else { "Show member list" };
                let entries = vec![MenuItem::new(label, Msg::Out(Out::ToggleMembers)).icon(Icon::UsersRound).into()];
                self.menu = Some(MessageMenu { id: view::HEADER_MENU.into(), at_pointer: false, menu: Menu::new(entries) });
                Task::none()
            }
            Msg::MenuNav(m) => {
                let Some(open) = &mut self.menu else { return Task::none() };
                match open.menu.update(m) {
                    Outcome::Stay => Task::none(),
                    Outcome::Close => {
                        self.menu = None;
                        Task::none()
                    }
                    Outcome::Pick(msg) => {
                        self.menu = None;
                        self.update(msg, cx)
                    }
                }
            }
            Msg::TogglePins => {
                self.show_pins = !self.show_pins;
                Task::none()
            }
            Msg::Filter(q) => {
                self.filter = q;
                Task::none()
            }
            Msg::ComposerPicker(open) => {
                self.composer_picker = open;
                self.picker = None;
                self.picker_query.clear();
                Task::none()
            }
            Msg::InsertEmoji(e) => {
                self.composer_picker = false;
                self.picker_query.clear();
                let paste = text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(e)));
                self.composer.perform(paste, false);
                operation::focus(composer_id())
            }
            Msg::Link(message, link) => match link {
                Link::Spoiler(n) => {
                    let r = self.revealed.entry(message).or_default();
                    if !r.contains(&n) {
                        r.push(n);
                    }
                    Task::none()
                }
                Link::Url(href) => Task::done(Msg::Out(Out::OpenLink(href))),
                Link::Masked { href, label } => match markdown::mismatched_host(&label, &href) {
                    Some(shown) => {
                        self.dialog = Some(confirm_of(Dialog::WrongSite { href, shown }));
                        Task::none()
                    }
                    None => Task::done(Msg::Out(Out::OpenLink(href))),
                },
                Link::Mention(id) => Task::done(Msg::Out(Out::Profile(id))),
            },

            Msg::Edit(action) => {
                let changed = self.composer.perform(action, self.convert_emoticons);
                if !changed {
                    return Task::none();
                }
                if let Some(p) = self.place.value().cloned() {
                    self.composer.refresh_mentions(&p.members, p.everyone && self.open.as_ref().is_some_and(Target::is_channel), Some(&p.me));
                }
                // Editing a sent message is not typing a new one.
                if self.composer.editing.is_some() {
                    return Task::none();
                }
                let Some(key) = self.open.as_ref().map(Target::key) else { return Task::none() };
                let signal = self.throttle.typed(&key, &self.composer.text(), now_ms());
                self.signal(engine, signal)
            }
            Msg::Key(k) => match k {
                Key2::Enter if markdown::open_fence(&self.composer.text()) => self.update(Msg::Edit(text_editor::Action::Edit(text_editor::Edit::Enter)), cx),
                Key2::Send | Key2::Enter if self.composer.editing.is_some() => {
                    let id = self.composer.editing.take().unwrap_or_default();
                    let raw = std::mem::take(&mut self.composer).text();
                    self.save_text(cx, id, raw)
                }
                Key2::Send | Key2::Enter => self.send(cx),
                Key2::EditLast => {
                    let Some((id, text)) = self.last_editable().map(|m| (m.id.clone(), m.text.clone())) else { return Task::none() };
                    self.composer = Composer { editing: Some(id), ..Composer::default() };
                    composer::set_text(&mut self.composer.content, &text, text.len(), None);
                    operation::focus(composer_id())
                }
                Key2::Wrap(marker) => {
                    self.composer.wrap(marker);
                    Task::none()
                }
                Key2::MentionMove(by) => {
                    self.composer.move_mention(by);
                    Task::none()
                }
                Key2::MentionPick => {
                    self.composer.pick_mention(None);
                    Task::none()
                }
                Key2::Escape => {
                    if self.composer.mention.is_some() {
                        self.composer.mention = None;
                    } else if self.composer.editing.is_some() {
                        self.composer = Composer::default();
                    } else {
                        self.composer.reply = None;
                    }
                    Task::none()
                }
                Key2::PasteFiles => self.paste_files(cx),
            },
            Msg::PickMention(i) => {
                self.composer.pick_mention(Some(i));
                operation::focus(composer_id())
            }
            Msg::CancelReply => {
                self.composer.reply = None;
                Task::none()
            }
            Msg::Sent(target, local, result) => {
                let draft = self.unsent.remove(&local);
                let Some(tl) = self.timelines.get_mut(&target) else { return Task::none() };
                match result {
                    Ok(id) => {
                        tl.sent(local, id);
                        tl.newest.invalidate();
                        let slow = self.place().filter(|p| !p.moderator).map_or(0, |p| p.slowmode_s);
                        if slow > 0 && self.open.as_ref() == Some(&target) {
                            self.slow_until = Some(now_ms() + u64::from(slow) * 1000);
                        }
                        if self.open.as_ref() == Some(&target) {
                            if let Some(tl) = self.timeline_mut() {
                                tl.read_up_to = None;
                            }
                        }
                        self.flush(cx)
                    }
                    Err(e) => {
                        tl.rollback(local);
                        if let Some(d) = draft {
                            if self.open.as_ref() == Some(&target) && self.composer.is_empty() {
                                self.composer = Composer::from_draft(d);
                            } else {
                                self.drafts.put(target, d);
                            }
                        }
                        self.error = Some(e);
                        Task::none()
                    }
                }
            }
            Msg::Unstage(i) => {
                if i < self.composer.staged.len() {
                    self.composer.staged.remove(i);
                }
                Task::none()
            }
            Msg::Attach => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .pick_files()
                        .await
                        .map(|files| files.into_iter().map(|f| f.path().to_path_buf()).collect())
                        .unwrap_or_default()
                },
                Msg::Picked,
            ),
            Msg::Picked(paths) => self.stage_paths(paths),
            Msg::FileDropped(path) => {
                self.dropping = false;
                self.stage_paths(vec![path])
            }
            Msg::DropHover(on) => {
                self.dropping = on && self.open.is_some();
                Task::none()
            }
            Msg::Staged(target, result) => {
                match result {
                    Ok(files) if self.open.as_ref() == Some(&target) => self.composer.stage(files),
                    Ok(files) => {
                        let mut d = self.drafts.take(&target);
                        d.staged.extend(files);
                        self.drafts.put(target, d);
                    }
                    Err(e) => self.error = Some(e),
                }
                Task::none()
            }

            Msg::Reply(id) => {
                let Some(item) = self.find(&id) else { return Task::none() };
                let author_name = self.place().map_or_else(|| item.author_name.clone(), |p| p.name_of(item).to_string());
                self.composer.reply = Some(Reply { id, author_name });
                self.menu = None;
                operation::focus(composer_id())
            }
            Msg::StartEdit(id) => {
                let Some(item) = self.find(&id).filter(|m| m.poll.is_none()) else { return Task::none() };
                let mut c = Composer::default();
                composer::set_text(&mut c.content, &item.text, item.text.len(), None);
                self.editing = Some((id, c));
                self.menu = None;
                operation::focus(edit_id())
            }
            Msg::EditAction(action) => {
                if let Some((_, c)) = &mut self.editing {
                    c.perform(action, self.convert_emoticons);
                }
                Task::none()
            }
            Msg::EditKey(k) => match k {
                Key2::Enter if self.editing.as_ref().is_some_and(|(_, c)| markdown::open_fence(&c.text())) => {
                    self.update(Msg::EditAction(text_editor::Action::Edit(text_editor::Edit::Enter)), cx)
                }
                Key2::Send | Key2::Enter => self.save_edit(cx),
                Key2::Escape => {
                    self.editing = None;
                    Task::none()
                }
                Key2::Wrap(marker) => {
                    if let Some((_, c)) = &mut self.editing {
                        c.wrap(marker);
                    }
                    Task::none()
                }
                _ => Task::none(),
            },
            Msg::Edited(target, id, result, before) => {
                if let Err(e) = result {
                    if let Some(tl) = self.timelines.get_mut(&target) {
                        tl.restore_edit(&id, before);
                    }
                    self.error = Some(e);
                    return Task::none();
                }
                self.reread(cx)
            }
            Msg::AskDelete(id) => {
                self.dialog = Some(confirm_of(Dialog::Delete(id)));
                self.menu = None;
                Task::none()
            }
            Msg::React(id, emoji) => {
                let Some(target) = self.open.clone() else { return Task::none() };
                let me_name = self.place().map(|p| p.my_name.clone()).unwrap_or_default();
                let mine = self.find(&id).and_then(|m| m.reactions.iter().find(|r| r.emoji == emoji)).is_some_and(|r| r.me);
                if !mine {
                    self.note_reaction(&emoji);
                }
                let Some(before) = self.timeline_mut().and_then(|tl| tl.toggle_reaction(&id, &emoji, &me_name)) else { return Task::none() };
                self.menu = None;
                self.picker = None;
                let engine = engine.clone();
                let t = target.clone();
                let mid = id.clone();
                Task::perform(async move { t.react(engine, mid, emoji, !mine).await }, move |r| Msg::Reacted(target.clone(), id.clone(), r, before.clone()))
            }
            Msg::Reacted(target, id, result, before) => {
                if let Err(e) = result {
                    if let Some(tl) = self.timelines.get_mut(&target) {
                        tl.restore_reactions(&id, before);
                    }
                    self.error = Some(e);
                    return Task::none();
                }
                self.reread(cx)
            }
            Msg::Picker(id) => {
                self.picker = id;
                self.composer_picker = false;
                self.picker_query.clear();
                self.menu = None;
                Task::none()
            }
            Msg::PickerQuery(q) => {
                self.picker_query = q;
                Task::none()
            }
            Msg::CopyText(id) => {
                self.menu = None;
                let Some(item) = self.find(&id) else { return Task::none() };
                let plain = markdown::markdown_plain(&item.text);
                Task::batch([iced::clipboard::write(plain), Task::done(Msg::Out(Out::Toast("Copied".into())))])
            }
            Msg::CopyLink(id) => {
                self.menu = None;
                let Some(target) = &self.open else { return Task::none() };
                let link = links::message_link(&target.place(), &id);
                Task::batch([iced::clipboard::write(link), Task::done(Msg::Out(Out::Toast("Link copied".into())))])
            }
            Msg::Pin(id, pinned) => {
                self.menu = None;
                let Some(target) = self.open.clone() else { return Task::none() };
                self.place.invalidate();
                Self::blocking(engine, move |e| target.pin(e, &id, pinned))
            }
            Msg::Bookmark(id) => {
                self.menu = None;
                let (Some(target), Some(item)) = (self.open.clone(), self.find(&id)) else { return Task::none() };
                let name = self.place().map_or_else(|| item.author_name.clone(), |p| p.name_of(item).to_string());
                let r = target.bookmark_ref(item, &name);
                Task::batch([
                    Self::blocking(engine, move |e| e.add_bookmark(r).map_err(|e| e.to_string())),
                    Task::done(Msg::Out(Out::Toast("Saved to Saved Messages".into()))),
                ])
            }
            Msg::MarkUnread(id) => {
                self.menu = None;
                let (Some(target), Some(item)) = (self.open.clone(), self.find(&id)) else { return Task::none() };
                let ms = item.ms;
                let engine = engine.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || engine.mark_unread(target.key(), ms).map_err(|e| e.to_string()))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r)
                    },
                    Msg::MarkedRead,
                )
            }
            Msg::Retry(id) => {
                let engine = engine.clone();
                Task::perform(async move { engine.retry_message(&id).await.map_err(|e| e.to_string()) }, Msg::Done)
            }

            Msg::Download { message, attachment } => self.download(cx, message, vec![attachment], false),
            Msg::DownloadAll(message) => {
                let ids = self.find(&message).and_then(|m| attachments::download_all(&m.attachments)).map(|(ids, _)| ids).unwrap_or_default();
                self.download(cx, message, ids, false)
            }
            Msg::Downloaded { message, over, note, error } => {
                if let Some(e) = error {
                    self.error = Some(e);
                }
                if !over.is_empty() {
                    let note = if over.len() == 1 {
                        format!("{note}. You can change it in Settings › Downloads.")
                    } else {
                        format!("{} files are over your download limit. You can change it in Settings › Downloads.", over.len())
                    };
                    self.dialog = Some(confirm_of(Dialog::DownloadAnyway { message, ids: over, note }));
                }
                self.reread(cx)
            }
            Msg::Pause(id) => Self::blocking(engine, move |e| e.pause_transfer(&id).map_err(|e| e.to_string())),
            Msg::Cancel(id) => Self::blocking(engine, move |e| e.cancel_transfer(&id).map_err(|e| e.to_string())),
            Msg::OpenFile(path) => {
                let engine = engine.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || dissent_app::attachments::openable(&engine, std::path::Path::new(&path)))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                    },
                    |r| match r {
                        Ok(p) => Msg::Out(Out::OpenFile(p)),
                        Err(e) => Msg::Done(Err(e)),
                    },
                )
            }
            Msg::RevealFile(path) => {
                let engine = engine.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || dissent_app::attachments::revealable(&engine, std::path::Path::new(&path)))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                    },
                    |r| match r {
                        Ok(p) => Msg::Out(Out::RevealFile(p)),
                        Err(e) => Msg::Done(Err(e)),
                    },
                )
            }

            Msg::ShowInvite(link) => {
                self.invites.show(link.clone());
                let engine = engine.clone();
                Task::perform(
                    async move {
                        let r = engine.invite_preview(&link).await.map(Arc::new).map_err(|e| e.to_string());
                        (link, r)
                    },
                    |(l, r)| Msg::InviteLoaded(l, r),
                )
            }
            Msg::InviteLoaded(link, r) => {
                self.invites.loaded(link, r);
                Task::none()
            }
            Msg::JoinInvite(link) => {
                if !self.invites.start_join(&link) {
                    return Task::none();
                }
                let engine = engine.clone();
                Task::perform(
                    async move {
                        let r = engine.join_community(&link).await.map(|c| c.id).map_err(|e| e.to_string());
                        (link, r)
                    },
                    |(l, r)| Msg::InviteJoined(l, r),
                )
            }
            Msg::InviteJoined(link, r) => {
                self.invites.joined(&link, r.is_ok());
                match r {
                    Ok(community) => Task::done(Msg::Out(Out::OpenServer(community))),
                    Err(e) => Task::done(Msg::Out(Out::Toast(e))),
                }
            }
            Msg::JumpTo(link) => {
                let target = Target::of_place(&link.place);
                if self.open.as_ref() != Some(&target) {
                    return Task::done(Msg::Out(Out::Jump { target, message: link.message_id }));
                }
                if let Some(tl) = self.timeline_mut() {
                    tl.focus = Some(link.message_id);
                }
                self.continue_jump(cx)
            }

            Msg::Confirm => match self.dialog.take().map(|c| c.action) {
                Some(Dialog::Delete(id)) => {
                    let Some(target) = self.open.clone() else { return Task::none() };
                    let engine = engine.clone();
                    Task::perform(async move { target.delete(engine, id).await }, Msg::Done)
                }
                Some(Dialog::WrongSite { href, .. }) => Task::done(Msg::Out(Out::OpenLink(href))),
                Some(Dialog::DownloadAnyway { message, ids, .. }) => self.download(cx, message, ids, true),
                None => Task::none(),
            },
            Msg::Dismiss => {
                self.dialog = None;
                self.menu = None;
                self.picker = None;
                self.composer_picker = false;
                Task::none()
            }
            Msg::DismissError => {
                self.error = None;
                Task::none()
            }
            Msg::Tick => {
                if self.slowmode_left(now_ms()).is_none() {
                    self.slow_until = None;
                }
                self.tick_meters(now_ms());
                Task::none()
            }
            Msg::Done(result) => {
                if let Err(e) = result {
                    self.error = Some(e);
                }
                self.reread(cx)
            }
            Msg::MarkedRead(result) => match result {
                Ok(()) => Task::done(Msg::Out(Out::CountsChanged)),
                Err(e) => {
                    tracing::warn!(%e, "marking read failed");
                    Task::none()
                }
            },
            Msg::Out(_) => Task::none(),
        }
    }

    fn save_edit(&mut self, cx: &Cx) -> Task<Msg> {
        let Some((id, c)) = self.editing.take() else { return Task::none() };
        self.save_text(cx, id, c.text())
    }

    /// Saves `raw` as the new text of our message `id`, unless it is empty or unchanged.
    fn save_text(&mut self, cx: &Cx, id: String, raw: String) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        let text = if self.convert_emoticons { dissent_ui_model::emoticons::convert_emoticons(&raw, false) } else { raw };
        let text = dissent_ui_model::text::js_trim(&text).to_string();
        if text.is_empty() || self.find(&id).is_some_and(|m| m.text == text) {
            return Task::none();
        }
        let Some(before) = self.timeline_mut().and_then(|tl| tl.apply_edit(&id, &text)) else { return Task::none() };
        let engine = cx.engine.clone();
        let (t, mid) = (target.clone(), id.clone());
        Task::perform(async move { t.edit(engine, mid, text).await }, move |r| Msg::Edited(target.clone(), id.clone(), r, before.clone()))
    }

    /// Paging back to a jumped-to message: read older pages until it is loaded, at the first message, or at the cap.
    fn continue_jump(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(tl) = self.timeline() else { return Task::none() };
        let Some(focus) = tl.focus.clone() else { return Task::none() };
        if !tl.loaded() || tl.older.is_some() {
            return Task::none();
        }
        match widen_step(&tl.items, &focus, tl.history_start || tl.capped, HISTORY_CAP) {
            Widen::Found => Task::none(),
            Widen::NotFound => {
                if let Some(tl) = self.timeline_mut() {
                    tl.focus = None;
                }
                self.error = Some("That message is not in the history this device has.".into());
                Task::none()
            }
            Widen::LoadOlder => self.read_older(cx),
        }
    }

    fn stage_paths(&mut self, paths: Vec<PathBuf>) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        if paths.is_empty() {
            return Task::none();
        }
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || paths.iter().map(|p| Staged::describe(p)).collect::<Result<Vec<_>, _>>())
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r)
            },
            move |r| Msg::Staged(target.clone(), r),
        )
    }

    /// Ctrl+V: a picture on the clipboard, with no text beside it, is saved and staged as a file. Text is left to the
    /// editor's own paste.
    fn paste_files(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(target) = self.open.clone() else { return Task::none() };
        let data_dir = cx.services.map_or_else(|| std::env::temp_dir().join("dissent-pasted"), |s| s.data_dir().to_path_buf());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || paste_picture(&data_dir)).await.map_err(|e| e.to_string()).and_then(|r| r)
            },
            move |r| Msg::Staged(target.clone(), r),
        )
    }

    /// Timers, only while they matter: the slowmode countdown. File drops, while a conversation is open.
    /// Once a second while files move: every moving file of the open conversation has a meter (so one that never
    /// reports still shows as stalled), and files no longer moving lose theirs.
    fn tick_meters(&mut self, now: u64) {
        let moving: Vec<(String, u64)> = self
            .timeline()
            .map(|t| t.moving_files().map(|a| (a.id.clone(), (a.progress.clamp(0.0, 1.0) * a.size as f64) as u64)).collect())
            .unwrap_or_default();
        for (id, bytes) in &moving {
            self.meters.ensure(id, now, *bytes);
        }
        self.meters.retain(|id| moving.iter().any(|(m, _)| m == id));
        self.meter_now = now;
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        if self.open.is_none() {
            return Subscription::none();
        }
        let drops = iced::event::listen_with(|event, _status, _window| match event {
            iced::Event::Window(iced::window::Event::FileDropped(p)) => Some(Msg::FileDropped(p)),
            iced::Event::Window(iced::window::Event::FileHovered(_)) => Some(Msg::DropHover(true)),
            iced::Event::Window(iced::window::Event::FilesHoveredLeft) => Some(Msg::DropHover(false)),
            _ => None,
        });
        let moving = self.timeline().is_some_and(|t| t.shows_moving_file()) || !self.meters.is_empty();
        let tick = if self.slow_until.is_some() || moving {
            iced::time::every(std::time::Duration::from_secs(1)).map(|_| Msg::Tick)
        } else {
            Subscription::none()
        };
        Subscription::batch([drops, tick])
    }

    /// The pane, its header showing what `chrome` says. Its questions are [`State::layers`], which the app hosts
    /// over the window.
    pub fn view<'a>(&'a self, _cx: &Cx<'a>, kit: &'a Kit, chrome: Chrome<'a>) -> iced::Element<'a, Msg> {
        view::pane(self, kit, chrome)
    }

    /// The pane's header alone (see [`view::pane_header`]); the pane under it is `view` with `chrome.header` off.
    pub fn view_header<'a>(&'a self, kit: &'a Kit, chrome: Chrome<'a>) -> Option<iced::Element<'a, Msg>> {
        view::pane_header(self, kit, chrome)
    }

    /// The pane without its header, for below a call's stage, where the call's header heads the page
    /// (`dm-call-split.tsx` renders `<ChatBody />`).
    pub fn view_body<'a>(&'a self, _cx: &Cx<'a>, kit: &'a Kit, images: Option<&'a crate::ui::ImageCache>) -> iced::Element<'a, Msg> {
        view::pane(self, kit, Chrome { header: false, images, ..Chrome::default() })
    }
}

/// `store::fetch` for a timeline's page reads: the page lands in the timeline, not in the query, so the query only
/// tracks staleness, generation and the in-flight read (aborted when superseded).
fn read_page<V: Send + 'static>(
    query: &mut Query<()>,
    engine: &Engine,
    f: impl FnOnce(Engine) -> Result<V, String> + Send + 'static,
    done: impl FnOnce(u64, Result<V, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    use std::sync::atomic::{AtomicU64, Ordering};
    let generation = Arc::new(AtomicU64::new(0));
    let g = generation.clone();
    let engine = engine.clone();
    let (task, handle) = Task::perform(
        async move { tokio::task::spawn_blocking(move || f(engine)).await.map_err(|e| e.to_string()).and_then(|r| r) },
        move |r| done(g.load(Ordering::Acquire), r),
    )
    .abortable();
    generation.store(query.begin(handle), Ordering::Release);
    task
}

/// The composer's widget id, to focus it after a pick or a reply.
pub fn composer_id() -> iced::widget::Id {
    iced::widget::Id::new("chat-composer")
}

pub fn edit_id() -> iced::widget::Id {
    iced::widget::Id::new("chat-edit")
}

/// Reads a picture from the clipboard and saves it as a pasted file. Nothing for text, or for an empty clipboard.
fn paste_picture(data_dir: &std::path::Path) -> Result<Vec<Staged>, String> {
    let mut clip = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    if clip.get_text().is_ok_and(|t| !t.trim().is_empty()) {
        return Ok(Vec::new());
    }
    let Ok(img) = clip.get_image() else { return Ok(Vec::new()) };
    let raw = img.bytes.len() as u64;
    if raw > composer::MAX_PASTE_BYTES {
        return Err("Large files: use the attach button or drag and drop".into());
    }
    let rgba = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()).ok_or("the clipboard picture is damaged")?;
    let mut png = Vec::new();
    rgba.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let name = composer::pasted_name(chrono::Local::now());
    let saved = dissent_app::attachments::save_pasted(data_dir, &name, &png).map_err(|e| e.to_string())?;
    Ok(vec![Staged::of(saved)])
}
