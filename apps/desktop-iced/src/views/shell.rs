//! The main window's frame: the server rail, the sidebar of the open place (Home with its direct messages, or a
//! server with its channel tree), the user panel, and the open place's pane beside them. Ported from the web UI's
//! `components/shell/{server-rail,sidebar,sidebar-rows,channel-tree,user-bar}.tsx` and
//! `components/menus/{server-rail-menu,server-menu,conversation-menu}.tsx`.
//!
//! The shell keeps only view state (open menu, confirm, the rail drag, the avatar cache) and one engine read,
//! [`snapshot::Snapshot`] (server preferences, pins, the call, the status, unread channels), refreshed on the engine
//! events that change it. Its own writes (mark read, a server's mute and notification settings, pin, close, status,
//! microphone and deafen, the rail order) run off the UI thread; what other areas own goes out as an [`Out`]
//! (people and alerts messages, or an [`Ask`] for the server, settings, calls and files areas). Wiring:
//! `src/areas/people/WIRING.md`, "Shell".

use std::sync::Arc;

use dissent_core::{CommunityId, CommunityView, Notify, ServerPrefs, Status, MUTED_FOREVER};
use dissent_ui_model::people::{self as rules, StatusChoice};
use dissent_ui_model::unread::channel_key;
use iced::keyboard::{self, key::Named, Key};
use iced::{Element, Subscription, Task, Vector};

use super::parts;
use super::snapshot::{self, Snapshot};
use crate::areas::{alerts, people, Cx};
use crate::store::query::Query;
use crate::store::{self, Route, Store};
use crate::ui::decorations::Motion;
use crate::ui::images::Loaded;
use crate::ui::organisms::{Confirm, Layer};
use crate::ui::templates::Pane;
use crate::ui::{templates, ImageCache, ImageKind, Kit, Menu, MenuMsg, Outcome};

/// What another area does for the shell. The app turns each into that area's message (see `areas/people/WIRING.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Rail "+": create a server.
    AddServer,
    /// The rail's update tile: open the update dialog on the found update.
    ViewUpdate,
    JoinServer,
    /// Server settings, optionally at a page ("Server Profile", "Privacy", "Boosts", "Members", "Invites", "Bans").
    ServerSettings { community: String, page: Option<&'static str> },
    CreateChannel { community: String, voice: bool, category: Option<String> },
    CreateCategory(String),
    RenameCategory { community: String, category: String, name: String },
    DeleteCategory { community: String, category: String, name: String },
    /// A channel moved one step, or into a category (`None` is no category).
    StepChannel { community: String, channel: String, up: bool },
    StepCategory { community: String, category: String, up: bool },
    MoveToCategory { community: String, channel: String, category: Option<String> },
    EditChannel { community: String, channel: String },
    Invite(String),
    ServerIcon(String),
    ClaimHandle(String),
    /// Confirmed already.
    LeaveServer { community: String, name: String },
    /// Join a voice channel (the calls area).
    JoinVoice { community: String, channel: String },
    /// Start a call with a person (the calls area).
    StartCall(String),
    /// A DM's "Set nickname" (the dialogs area).
    Nickname(String),
    UserSettings,
    /// Settings › Voice.
    VoiceSettings,
    EditProfile,
    InviteLinks,
    Transfers,
    SavedMessages,
    Files(String),
}

#[derive(Clone, Debug)]
pub enum Out {
    Navigate(Route),
    Toast(String),
    /// Read state changed: the store reads the counts again.
    CountsChanged,
    /// The rail order or a server changed: the store reads the server list again.
    CommunitiesChanged,
    /// A conversation was pinned, closed or changed: the store reads the conversation list again.
    ConversationsChanged,
    Ask(Ask),
    People(people::Msg),
    Alerts(alerts::Msg),
}

/// Which menu is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuFor {
    Server(String),
    Header(String),
    ChannelList(String),
    Channel(String, String),
    Category(String, String),
    Conversation(String),
    NewConversation,
    Status,
    /// The chevrons beside the microphone and headphone buttons.
    Mic,
    Output,
}

/// What a menu row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    MarkServerRead(String),
    /// Mute for this long, or until turned back on (`None`).
    MuteServer(String, Option<u64>),
    UnmuteServer(String),
    Notify(String, Notify),
    SuppressEveryone(String, bool),
    HideMuted(String, bool),
    CopyServerAddress(String),
    AskLeaveServer(String, String),
    MarkConversationRead(String),
    Pin(String, bool),
    CloseConversation(String),
    MuteConversation(String, Option<u64>),
    UnmuteConversation(String),
    MarkChannelRead(String, String),
    Status(StatusChoice, Option<u64>),
    Ask(Ask),
    People(people::Act),
    OpenAddContact,
    NewGroup,
    /// A device picked in a device menu: the microphone or the output, `None` for the system default.
    Device { input: bool, name: Option<String> },
    InputProfile(dissent_app::voice_settings::Profile),
}

#[derive(Clone, Debug)]
pub enum Msg {
    Navigate(Route),
    Snapshot(u64, Arc<Snapshot>),
    /// Something the snapshot holds changed with no engine event, such as a conversation marked read: read it again.
    Reread,
    SnapshotFailed(u64, String),
    Image(Loaded),
    Decoration(crate::ui::decorations::Loaded),
    OpenMenu(MenuFor, Vector),
    Menu(MenuMsg),
    Act(Act),
    Confirmed(Act),
    CancelConfirm,
    ToggleCategory { community: String, category: String, collapsed: bool },
    /// Rail drag: press on a tile, enter another, release.
    Press(String),
    Enter(String),
    Release,
    /// Alt+Shift+Up or Down on the open server.
    MoveServer(i32),
    ToggleMute,
    ToggleDeafen,
    Disconnect,
    Done(Result<Option<String>, String>, Vec<Out>),
    /// A device menu's chevron; its devices once listed; its volume slider moving and let go.
    DeviceMenu(bool),
    Devices(Result<Arc<dissent_app::voice::AudioDevices>, String>),
    Volume(bool, u32),
    VolumeDone,
    /// The server's channel list scrolled to this offset.
    SidebarScrolled(String, f32),
    Out(Out),
}

/// What the device menus show: the devices (listed only with real audio) and the voice settings.
#[derive(Clone, Debug)]
pub struct VoiceMenu {
    pub devices: Option<Arc<dissent_app::voice::AudioDevices>>,
    pub settings: dissent_app::voice_settings::VoiceSettings,
}

/// A rail press, and the tile the pointer is over while it is held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drag {
    pub id: String,
    pub over: String,
}

/// What the shell reads besides its own state.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub store: &'a Store,
    pub alerts: &'a alerts::State,
    pub people: &'a people::State,
    /// Transfers running, paused or waiting: the sidebar's Transfers badge.
    pub transfers: usize,
    /// The version of an update ready to install: the rail's last tile offers it.
    pub update: Option<&'a str>,
}

#[derive(Default)]
pub struct State {
    /// Server icons and avatars for every view of the window (the people area's too).
    pub images: ImageCache,
    snapshot: Query<Arc<Snapshot>>,
    /// A change shown before the engine confirms it; the next read replaces it.
    shown: Option<Arc<Snapshot>>,
    pub menu: Option<(MenuFor, Menu<Act>)>,
    pub confirm: Option<Confirm<Act>>,
    pub drag: Option<Drag>,
    /// The device menus list the system's audio devices. Off in tests, which never touch a device.
    pub audio: bool,
    pub voice: Option<VoiceMenu>,
    /// How far the open server's channel list is scrolled, and which server that was: the banner collapses with it.
    sidebar_y: Option<(String, f32)>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn out(o: Out) -> Task<Msg> {
    Task::done(Msg::Out(o))
}

fn cid(id: &str) -> Result<CommunityId, String> {
    id.parse::<CommunityId>().map_err(|e| e.to_string())
}

fn write(cx: &Cx, f: impl FnOnce(dissent_core::Engine) -> Result<Option<String>, String> + Send + 'static, then: Vec<Out>) -> Task<Msg> {
    let engine = cx.engine.clone();
    Task::perform(
        async move { tokio::task::spawn_blocking(move || f(engine)).await.map_err(|e| e.to_string()).and_then(|r| r) },
        move |r| Msg::Done(r, then.clone()),
    )
}

/// The conversation key of a conversation summary.
pub fn conv_key(c: &dissent_core::ConversationSummary) -> String {
    if c.kind == "group" {
        format!("group:{}", c.id)
    } else {
        format!("dm:{}", c.peer)
    }
}

impl State {
    /// How far `community`'s channel list is scrolled (0 until it scrolls).
    pub fn sidebar_y(&self, community: &str) -> f32 {
        self.sidebar_y.as_ref().filter(|(c, _)| c == community).map_or(0.0, |(_, y)| *y)
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.shown.as_deref().or_else(|| self.snapshot.value().map(|s| &**s))
    }

    /// Marks what an event makes stale. Returns true when the shell wants a flush.
    pub fn on_event(&mut self, event: &dissent_core::EngineEvent, store: &Store) -> bool {
        use dissent_core::EngineEvent as E;
        match event {
            E::CommunitiesChanged
            | E::CommunityUpdated { .. }
            | E::Message { .. }
            | E::MessagesChanged { .. }
            | E::CallUpdated
            | E::StatusChanged { .. }
            | E::ConversationChanged { .. } => {
                self.snapshot.invalidate();
                true
            }
            E::AvatarChanged { root_id, community_id } => {
                // The file at the known path changed or was fetched: read it again.
                for p in avatar_paths(store, root_id.as_deref(), community_id.as_deref()) {
                    self.images.forget(std::path::Path::new(&p));
                }
                true
            }
            _ => false,
        }
    }

    /// After a lagged event stream or an engine restart: the snapshot is read again, and the pictures on screen.
    pub fn resync(&mut self, cx: &Cx, store: &Store, extra: &[String], banners: &[String]) -> Task<Msg> {
        self.snapshot.invalidate();
        self.shown = None;
        self.flush(cx, store, extra, banners)
    }

    /// Reads the snapshot when stale, and loads the pictures on screen that are not cached (with `extra`, the
    /// people area's `wanted_avatars`), and the banners on profile cards (with `banners`, the people area's).
    pub fn flush(&mut self, cx: &Cx, store: &Store, extra: &[String], banners: &[String]) -> Task<Msg> {
        let mut tasks = Vec::new();
        if self.snapshot.needs_fetch() {
            tasks.push(store::fetch(&mut self.snapshot, cx.engine, |e| Ok(Arc::new(snapshot::read(&e))), Msg::Snapshot, Msg::SnapshotFailed));
        }
        for path in avatar_paths(store, None, None).into_iter().chain(extra.iter().cloned()) {
            let p = std::path::PathBuf::from(path);
            if self.images.wants(ImageKind::Avatar, &p) {
                tasks.push(self.images.load(cx.engine, ImageKind::Avatar, p).map(Msg::Image));
            }
        }
        let mine = store.me.value().and_then(|m| crate::areas::people::look::ProfileLook::of_me(m).picture().map(str::to_string));
        // The open server's banner, at the top of its channel list.
        let server = store.community().and_then(|v| v.banner_poster.clone().or_else(|| v.banner.clone()));
        for path in mine.into_iter().chain(server).chain(banners.iter().cloned()) {
            let p = std::path::PathBuf::from(path);
            if self.images.wants(ImageKind::Picture, &p) {
                tasks.push(self.images.load(cx.engine, ImageKind::Picture, p).map(Msg::Image));
            }
        }
        Task::batch(tasks)
    }

    /// Notes who wears which avatar decoration (everyone the store knows, then `extra`, the people area's
    /// `wanted_decorations`), and decodes what is not yet: every worn piece's still, and the loop of the people shown
    /// large (you, for Settings, and `extra`'s entries marked large).
    pub fn decorations(&mut self, cx: &Cx, store: &Store, extra: &[(String, Option<dissent_core::DecorationView>, bool)]) -> Task<Msg> {
        let mut worn: Vec<(&str, Option<&dissent_core::DecorationView>, bool)> = Vec::new();
        if let Some(list) = store.conversations.value() {
            for c in list.iter() {
                if c.kind != "group" {
                    worn.push((c.peer.as_str(), c.decoration.as_ref(), false));
                }
                worn.extend(c.members.iter().map(|m| (m.root_id.as_str(), m.decoration.as_ref(), false)));
            }
        }
        if let Some(view) = store.community() {
            worn.extend(view.members.iter().map(|m| (m.root_id.as_str(), m.decoration.as_ref(), false)));
        }
        if let Some(me) = store.me.value() {
            worn.push((me.root_id.as_str(), me.decoration.as_ref(), true));
        }
        worn.extend(extra.iter().map(|(r, d, large)| (r.as_str(), d.as_ref(), *large)));
        let decorations = &mut self.images.decorations;
        let mut tasks = Vec::new();
        for (root, view, large) in worn {
            decorations.wear(root, view);
            tasks.push(decorations.load(cx.engine, root, Motion::Still).map(Msg::Decoration));
            if large {
                tasks.push(decorations.load(cx.engine, root, Motion::Moving).map(Msg::Decoration));
            }
        }
        Task::batch(tasks)
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx, around: Around<'_>) -> Task<Msg> {
        match msg {
            Msg::Navigate(route) => out(Out::Navigate(route)),
            Msg::SidebarScrolled(community, y) => {
                self.sidebar_y = Some((community, y));
                Task::none()
            }
            Msg::Snapshot(g, s) => {
                if self.snapshot.finish(g, s) {
                    self.shown = None;
                }
                Task::none()
            }
            Msg::SnapshotFailed(g, e) => {
                tracing::debug!(error = %e, "the shell's read failed");
                self.snapshot.fail(g);
                Task::none()
            }
            Msg::Image(loaded) => {
                self.images.on_loaded(loaded);
                Task::none()
            }
            Msg::Decoration(loaded) => {
                self.images.decorations.on_loaded(loaded);
                Task::none()
            }
            Msg::OpenMenu(for_, at) => {
                let entries = super::menus::entries(&for_, around, self.snapshot(), now_ms());
                self.menu = Some((for_, Menu::new(entries).at(at)));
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
                        self.act(a, cx, around)
                    }
                }
            }
            Msg::Act(a) => self.act(a, cx, around),
            Msg::Confirmed(a) => {
                self.confirm = None;
                self.act(a, cx, around)
            }
            Msg::CancelConfirm => {
                self.confirm = None;
                Task::none()
            }
            Msg::ToggleCategory { community, category, collapsed } => out(Out::Alerts(alerts::Msg::SetCollapsed { community, category, collapsed })),
            Msg::Press(id) => {
                self.drag = Some(Drag { over: id.clone(), id });
                Task::none()
            }
            Msg::Enter(id) => {
                if let Some(d) = &mut self.drag {
                    d.over = id;
                }
                Task::none()
            }
            Msg::Release => {
                let Some(d) = self.drag.take() else { return Task::none() };
                if d.over == d.id {
                    return out(Out::Navigate(Route::Server { community: d.id, channel: None }));
                }
                let ids = rail_ids(around.store);
                match reorder(&ids, &d.id, ids.iter().position(|i| *i == d.over)) {
                    Some(order) => self.save_order(cx, order),
                    None => Task::none(),
                }
            }
            Msg::MoveServer(step) => {
                let Some(open) = around.store.open_community() else { return Task::none() };
                let ids = rail_ids(around.store);
                let Some(at) = ids.iter().position(|i| i == open) else { return Task::none() };
                let to = at as i64 + i64::from(step);
                if to < 0 || to as usize >= ids.len() {
                    return Task::none();
                }
                match reorder(&ids, open, Some(to as usize)) {
                    Some(order) => self.save_order(cx, order),
                    None => Task::none(),
                }
            }
            Msg::ToggleMute => {
                let Some(muted) = self.snapshot().and_then(|s| s.call.as_ref()).map(|c| !c.muted) else { return Task::none() };
                self.patch(|s| {
                    if let Some(c) = &mut s.call {
                        c.muted = muted;
                    }
                });
                let engine = cx.engine.clone();
                Task::perform(async move { engine.set_mute(muted).await.map(|_| None).map_err(|e| e.to_string()) }, |r| Msg::Done(r, Vec::new()))
            }
            Msg::ToggleDeafen => {
                let Some(deafened) = self.snapshot().and_then(|s| s.call.as_ref()).map(|c| !c.deafened) else { return Task::none() };
                self.patch(|s| {
                    if let Some(c) = &mut s.call {
                        c.deafened = deafened;
                    }
                });
                write(cx, move |e| e.set_deafened(deafened).map(|_| None).map_err(|e| e.to_string()), Vec::new())
            }
            Msg::Disconnect => {
                let engine = cx.engine.clone();
                Task::perform(async move { engine.leave_call().await.map(|_| None).map_err(|e| e.to_string()) }, |r| Msg::Done(r, Vec::new()))
            }
            Msg::DeviceMenu(input) => {
                let services = cx.services.cloned();
                let settings = services.as_ref().map(|s| dissent_app::voice_settings::voice_settings(s.voice())).unwrap_or_default();
                let devices = self.voice.as_ref().and_then(|v| v.devices.clone());
                let for_ = if input { MenuFor::Mic } else { MenuFor::Output };
                self.menu = Some((for_, Menu::new(super::menus::devices(input, devices.as_deref(), &settings))));
                self.voice = Some(VoiceMenu { devices, settings });
                let Some(services) = services.filter(|_| self.audio) else { return Task::none() };
                Task::perform(async move { services.voice().audio_devices().await.map(Arc::new).map_err(|e| e.to_string()) }, Msg::Devices)
            }
            Msg::Devices(r) => {
                match r {
                    Ok(d) => {
                        if let Some(v) = &mut self.voice {
                            v.devices = Some(d);
                        }
                        self.refresh_device_menu();
                        Task::none()
                    }
                    Err(e) => out(Out::Toast(e)),
                }
            }
            Msg::Volume(input, value) => {
                if let Some(v) = &mut self.voice {
                    let value = value.min(dissent_app::voice_settings::MAX_VOLUME);
                    if input {
                        v.settings.input_volume = value;
                    } else {
                        v.settings.output_volume = value;
                    }
                }
                Task::none()
            }
            Msg::Reread => {
                self.snapshot.invalidate();
                self.flush(cx, around.store, &[], &[])
            }
            Msg::VolumeDone => match (&self.voice, cx.services) {
                (Some(v), Some(services)) => self.save_voice(services, v.settings.clone()),
                _ => Task::none(),
            },
            Msg::Done(r, then) => {
                self.snapshot.invalidate();
                let mut tasks = vec![self.flush(cx, around.store, &[], &[])];
                match r {
                    Ok(Some(t)) => tasks.push(out(Out::Toast(t))),
                    Ok(None) => {}
                    Err(e) => {
                        // A refused change shows the engine's value again.
                        self.shown = None;
                        tasks.push(out(Out::Toast(e)));
                    }
                }
                tasks.extend(then.into_iter().map(out));
                Task::batch(tasks)
            }
            Msg::Out(_) => Task::none(),
        }
    }

    /// Shows `f`'s change at once, until the next read.
    fn patch(&mut self, f: impl FnOnce(&mut Snapshot)) {
        let mut next = self.snapshot().cloned().unwrap_or_default();
        f(&mut next);
        self.shown = Some(Arc::new(next));
    }

    fn save_order(&mut self, cx: &Cx, order: Vec<String>) -> Task<Msg> {
        write(
            cx,
            move |e| {
                let ids: Result<Vec<CommunityId>, String> = order.iter().map(|i| cid(i)).collect();
                e.set_server_order(ids?).map(|_| None).map_err(|e| e.to_string())
            },
            vec![Out::CommunitiesChanged],
        )
    }

    fn set_prefs(&mut self, cx: &Cx, community: String, f: impl FnOnce(&mut ServerPrefs)) -> Task<Msg> {
        let mut prefs = self.snapshot().map(|s| s.prefs(&community)).unwrap_or_default();
        f(&mut prefs);
        let key = community.clone();
        self.patch(|s| {
            s.prefs.insert(key, prefs);
        });
        write(cx, move |e| e.set_server_prefs(cid(&community)?, prefs).map(|_| None).map_err(|e| e.to_string()), vec![Out::CountsChanged])
    }

    /// The open device menu built again from what is known now (a device list that landed).
    fn refresh_device_menu(&mut self) {
        let (Some((for_, menu)), Some(v)) = (&mut self.menu, &self.voice) else { return };
        let input = match for_ {
            MenuFor::Mic => true,
            MenuFor::Output => false,
            _ => return,
        };
        *menu = Menu::new(super::menus::devices(input, v.devices.as_deref(), &v.settings));
    }

    /// Saves the voice settings (`set_voice_settings`); the running call takes them on its next tick.
    fn save_voice(&self, services: &Arc<dissent_app::Services>, settings: dissent_app::voice_settings::VoiceSettings) -> Task<Msg> {
        let services = services.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || dissent_app::voice_settings::set_voice_settings(services.voice(), settings).map(|_| None).map_err(|e| e.to_string()))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r)
            },
            |r| Msg::Done(r, Vec::new()),
        )
    }

    fn act(&mut self, a: Act, cx: &Cx, around: Around<'_>) -> Task<Msg> {
        let now = now_ms();
        match a {
            Act::Device { input, name } => {
                let (Some(services), Some(v)) = (cx.services.cloned(), &self.voice) else { return Task::none() };
                // The other direction keeps its saved device (`chooseDevice` in `lib/voice.ts`).
                let d = v.devices.clone();
                let (i, o) = match &d {
                    Some(d) if input => (name, d.output.clone()),
                    Some(d) => (d.input.clone(), name),
                    None if input => (name, None),
                    None => (None, name),
                };
                let engine = cx.engine.clone();
                Task::perform(
                    async move { services.voice().set_audio_devices(Some(engine), i, o).await.map(|()| None).map_err(|e| e.to_string()) },
                    |r| Msg::Done(r, Vec::new()),
                )
            }
            Act::InputProfile(p) => {
                let (Some(services), Some(v)) = (cx.services, &mut self.voice) else { return Task::none() };
                v.settings.profile = p;
                let settings = v.settings.clone();
                self.save_voice(services, settings)
            }
            Act::MarkServerRead(c) => write(
                cx,
                move |e| {
                    let id = cid(&c)?;
                    let view = e.community_view(id).map_err(|e| e.to_string())?;
                    for ch in view.channels.iter().filter(|ch| !ch.voice) {
                        e.mark_read(channel_key(&c, &ch.id)).map_err(|e| e.to_string())?;
                        if let Ok(chid) = ch.id.parse() {
                            e.mark_mentions_read(id, chid).map_err(|e| e.to_string())?;
                        }
                    }
                    Ok(None)
                },
                vec![Out::CountsChanged, Out::CommunitiesChanged],
            ),
            Act::MuteServer(c, d) => self.set_prefs(cx, c, |p| p.muted_until = Some(d.map_or(MUTED_FOREVER, |d| now + d))),
            Act::UnmuteServer(c) => self.set_prefs(cx, c, |p| p.muted_until = None),
            Act::Notify(c, n) => self.set_prefs(cx, c, |p| p.notify = n),
            Act::SuppressEveryone(c, on) => self.set_prefs(cx, c, |p| p.suppress_everyone = on),
            Act::HideMuted(c, on) => self.set_prefs(cx, c, |p| p.hide_muted_channels = on),
            Act::CopyServerAddress(c) => match cid(&c) {
                Ok(id) => Task::batch([iced::clipboard::write(id.address()), out(Out::Toast("Server address copied".into()))]),
                Err(e) => out(Out::Toast(e)),
            },
            Act::AskLeaveServer(community, name) => {
                let (t, b, ok) = rules::leave_server_confirm(&name);
                self.confirm = Some(Confirm::new(t, b, ok, Act::Ask(Ask::LeaveServer { community, name })).danger());
                Task::none()
            }
            Act::MarkConversationRead(key) => write(cx, move |e| e.mark_read(key).map(|_| None).map_err(|e| e.to_string()), vec![Out::CountsChanged, Out::ConversationsChanged]),
            Act::Pin(key, on) => {
                let k = key.clone();
                self.patch(|s| {
                    s.pinned.retain(|p| *p != k);
                    if on {
                        s.pinned.push(k);
                    }
                });
                write(cx, move |e| e.pin_conversation(key, on).map(|_| None).map_err(|e| e.to_string()), vec![Out::ConversationsChanged])
            }
            Act::CloseConversation(key) => {
                let mut then = vec![Out::ConversationsChanged];
                if route_key(&around.store.route).as_deref() == Some(key.as_str()) {
                    then.push(Out::Navigate(Route::Home));
                }
                write(cx, move |e| e.close_conversation(key).map(|_| None).map_err(|e| e.to_string()), then)
            }
            Act::MuteConversation(key, d) => out(Out::Alerts(alerts::Msg::Mute { key, until_ms: d.map(|d| now + d) })),
            Act::UnmuteConversation(key) => out(Out::Alerts(alerts::Msg::Unmute(key))),
            Act::MarkChannelRead(c, ch) => write(
                cx,
                move |e| {
                    e.mark_read(channel_key(&c, &ch)).map_err(|e| e.to_string())?;
                    if let (Ok(id), Ok(chid)) = (cid(&c), ch.parse()) {
                        e.mark_mentions_read(id, chid).map_err(|e| e.to_string())?;
                    }
                    Ok(None)
                },
                vec![Out::CountsChanged, Out::CommunitiesChanged],
            ),
            Act::Status(choice, d) => {
                let status = match choice {
                    StatusChoice::Online => Status::Online,
                    StatusChoice::Idle => Status::Idle,
                    StatusChoice::Dnd => Status::Dnd,
                    StatusChoice::Invisible => Status::Invisible,
                };
                let until = d.map(|d| now + d);
                self.patch(|s| s.status = Some((status, until)));
                match cx.services {
                    // Through the services, so the tray and the idle watcher follow.
                    Some(s) => Task::done(Msg::Done(s.set_status(status, until).map(|_| None).map_err(|e| e.to_string()), Vec::new())),
                    None => write(cx, move |e| e.set_status(status, until).map(|_| None).map_err(|e| e.to_string()), Vec::new()),
                }
            }
            Act::Ask(ask) => out(Out::Ask(ask)),
            Act::People(a) => out(Out::People(people::Msg::Act(a))),
            Act::OpenAddContact => out(Out::People(people::Msg::OpenAddContact)),
            Act::NewGroup => out(Out::People(people::Msg::Act(people::Act::NewGroupWith(Vec::new())))),
        }
    }

    /// A server icon or avatar at `path`, once decoded.
    pub fn picture(&self, path: Option<&str>) -> Option<&iced::widget::image::Handle> {
        self.images.get(ImageKind::Avatar, std::path::Path::new(path?))
    }

    /// Alt+Shift+Up and Down move the open server on the rail.
    pub fn subscription(&self) -> Subscription<Msg> {
        keyboard::listen().filter_map(|e| match e {
            keyboard::Event::KeyPressed { key: Key::Named(Named::ArrowUp), modifiers, .. } if modifiers.alt() && modifiers.shift() => Some(Msg::MoveServer(-1)),
            keyboard::Event::KeyPressed { key: Key::Named(Named::ArrowDown), modifiers, .. } if modifiers.alt() && modifiers.shift() => Some(Msg::MoveServer(1)),
            _ => None,
        })
    }

    /// The shell around `pane` (and `right`, the open place's right panel, if any), with the shell's confirm over it.
    pub fn view<'a, M: Clone + 'a>(&'a self, around: Around<'a>, kit: &'a Kit, pane: Pane<'a, M>, right: Option<Element<'a, M>>, wrap: fn(Msg) -> M) -> Element<'a, M> {
        self.view_with_bar(around, kit, pane, right, None, wrap)
    }

    /// [`State::view`] with another area's call bar above the user panel, in place of the shell's own call line.
    pub fn view_with_bar<'a, M: Clone + 'a>(
        &'a self,
        around: Around<'a>,
        kit: &'a Kit,
        pane: Pane<'a, M>,
        right: Option<Element<'a, M>>,
        call_bar: Option<Element<'a, M>>,
        wrap: fn(Msg) -> M,
    ) -> Element<'a, M> {
        let rail = parts::rail(self, around, kit).map(wrap);
        let strip = call_bar.is_none();
        let in_call = self.snapshot().is_some_and(|s| s.call.is_some());
        let panel_h = parts::panel_height(strip && in_call, call_bar.is_some());
        let sidebar = crate::ui::organisms::sidebar_frame(parts::sidebar_body(self, around, kit).map(wrap), panel_h);
        let panel = crate::ui::organisms::floating_panel(parts::user_panel(self, around, kit, strip, call_bar, wrap));
        let base = crate::ui::templates::app_shell(rail, sidebar, pane, right, panel);
        match &self.confirm {
            Some(c) => templates::host(base, vec![map_layer(c.layer(Msg::Confirmed, Msg::CancelConfirm), wrap)]),
            None => base,
        }
    }

    /// The open menu, if it is `for_`.
    pub fn menu_for(&self, for_: &MenuFor) -> Option<&Menu<Act>> {
        self.menu.as_ref().filter(|(f, _)| f == for_).map(|(_, m)| m)
    }
}

/// A layer of another message type, mapped.
pub fn map_layer<'a, A: 'a, M: 'a>(l: Layer<'a, A>, wrap: fn(A) -> M) -> Layer<'a, M> {
    Layer { content: l.content.map(wrap), on_close: l.on_close.map(wrap) }
}

/// The key of the conversation a route shows.
pub fn route_key(route: &Route) -> Option<String> {
    alerts::route_key(route)
}

/// The rail's ids in their shown order.
fn rail_ids(store: &Store) -> Vec<String> {
    store.communities.value().map_or_else(Vec::new, |l| l.iter().map(|c| c.id.clone()).collect())
}

/// `ids` with `id` moved to index `to`. `None` when nothing moves.
pub fn reorder(ids: &[String], id: &str, to: Option<usize>) -> Option<Vec<String>> {
    let from = ids.iter().position(|i| i == id)?;
    let to = to?.min(ids.len().saturating_sub(1));
    if from == to {
        return None;
    }
    let mut out = ids.to_vec();
    let moved = out.remove(from);
    out.insert(to, moved);
    Some(out)
}

/// Avatar and icon files the store's lists name: server icons, conversation pictures, the open server's members,
/// mine. With `root` or `community`, only that person's or server's.
fn avatar_paths(store: &Store, root: Option<&str>, community: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let all = root.is_none() && community.is_none();
    if let Some(list) = store.communities.value() {
        out.extend(list.iter().filter(|c| all || community == Some(c.id.as_str())).filter_map(|c| c.icon.clone()));
    }
    if let Some(list) = store.conversations.value() {
        out.extend(list.iter().filter(|c| all || root == Some(c.peer.as_str())).filter_map(|c| c.avatar.clone()));
        for c in list.iter() {
            out.extend(c.members.iter().filter(|m| all || root == Some(m.root_id.as_str())).filter_map(|m| m.avatar.clone()));
        }
    }
    if let Some(view) = store.community() {
        out.extend(view.members.iter().filter(|m| all || root == Some(m.root_id.as_str())).filter_map(|m| m.avatar.clone()));
    }
    if let Some(me) = store.me.value() {
        if all || root == Some(me.root_id.as_str()) {
            out.extend(me.avatar.clone());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The open server's view, when it is `community`.
pub fn open_view<'a>(store: &'a Store, community: &str) -> Option<&'a CommunityView> {
    store.community().filter(|v| v.id == community)
}
