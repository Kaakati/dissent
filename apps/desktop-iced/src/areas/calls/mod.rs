//! Calls: voice channels, direct and group calls, ringing, the call screen with its video tiles, screen sharing with
//! the source picker and the pop-out stream window, the lobby of a live call, the voice rows of the sidebar and the
//! call bar shown while browsing elsewhere. A port of the web UI's `components/call/*` and `lib/calls.ts` on the area
//! contract in `areas/mod.rs`; the app wires it in as `areas/calls/WIRING.md` says.
//!
//! Video: after every message the area works out which tiles are drawn and how wide (`layout::plan`) and hands
//! exactly that set to `VideoHub::set_shown`, so a stream is decoded only while its tile is on screen; when the call
//! ends or the call screen goes away the set is empty.

pub mod layout;
pub mod ringing;
pub mod share;
mod view;

#[cfg(test)]
mod shots;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dissent_app::voice::{AudioDevices, MicLevel};
use dissent_app::Services;
use dissent_core::{
    CallScope, CallView, ChannelId, CommunityId, ConvId, Engine, EngineEvent, LiveCallView, RootId, ShareSource,
};
use dissent_ui_model::call_end::{self, CallKind, EndFacts, EndReason, RosterSound};
use iced::widget::image;
use iced::{keyboard, window, Point, Size, Subscription, Task};

use self::layout::{Mode, Person, Plan};
use self::ringing::Ringing;
use self::share::Settings;
use super::Cx;
use crate::store::lru::Lru;
use crate::store::query::Query;
use crate::store::{fetch, Route};
use crate::video::{StreamKey, VideoHub};

pub use self::view::stream_window_settings;

/// Sharers whose stream volume this device remembers.
pub const VOLUMES: usize = 64;
/// A tile whose decoder has made no picture for this long shows the avatar again (the camera went off).
pub const STALE_AFTER: Duration = Duration::from_secs(3);
/// Through Tor a call is slow and video cannot keep up.
pub const TOR_NO_VIDEO: &str = "Not available while your IP is hidden through Tor";
pub const TOR_CALL_NOTE: &str = "Calls go through Tor and may lag or drop.";
/// How long the engine lets this device be alone in a call before it leaves (`Timings::alone_leave_after`, which a
/// core unit test pins at 3 minutes). The call's alone strip counts down to it.
pub const ALONE_AFTER_MS: u64 = 180_000;
/// How long the call bar keeps saying a call ended before it goes, so it does not vanish under the pointer.
pub const ENDED_BAR_MS: u64 = 6_000;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Where a call of this device is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Channel { community: String, channel: String },
    Dm { peer: String },
    Group { id: String },
}

impl Place {
    pub fn route(&self) -> Route {
        match self {
            Place::Channel { community, channel } => Route::Server { community: community.clone(), channel: Some(channel.clone()) },
            Place::Dm { peer } => Route::Dm { peer: peer.clone() },
            Place::Group { id } => Route::Group { id: id.clone() },
        }
    }

    pub fn of_route(route: &Route) -> Option<Place> {
        match route {
            Route::Server { community, channel: Some(channel) } => Some(Place::Channel { community: community.clone(), channel: channel.clone() }),
            Route::Dm { peer } => Some(Place::Dm { peer: peer.clone() }),
            Route::Group { id } => Some(Place::Group { id: id.clone() }),
            _ => None,
        }
    }

    /// The live-call lobby key of a conversation route.
    fn conversation_key(route: &Route) -> Option<String> {
        match route {
            Route::Dm { peer } => Some(format!("dm:{peer}")),
            Route::Group { id } => Some(format!("group:{id}")),
            _ => None,
        }
    }
}

/// The call on this device and who this device is, read together.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub call: Option<CallView>,
    pub me_root: String,
    pub me_name: String,
}

/// The open conversation's live call, for the lobby.
#[derive(Clone, Debug)]
pub struct LiveInfo {
    pub live: Option<LiveCallView>,
    pub name: String,
    pub group: bool,
    pub members: usize,
}

/// Settings read once per call from the app's services.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub tor: bool,
    pub ptt_key: Option<String>,
}

/// What the main column shows for the open place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Board {
    /// The call screen of this device's call.
    Call,
    /// A join is on its way.
    Joining,
    /// A live call in the open conversation this device is not in.
    Lobby,
    /// A voice channel nobody here is connected to: its Join board.
    Idle,
    /// The call of this place just ended on this device: its summary with Rejoin or Call back.
    Ended,
}

/// A call that ended on this device, as its summary shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub place: Place,
    pub kind: CallKind,
    /// The channel ("#general"), the person or the group.
    pub name: String,
    pub reason: EndReason,
    pub lasted_ms: u64,
    /// Everyone else who was in the call at some point: root id and name.
    pub people: Vec<(String, String)>,
    pub at_ms: u64,
    /// Its place has been on screen since it ended, so navigating away dismisses it.
    shown: bool,
}

/// What a call has seen so far, for its summary when it ends.
#[derive(Clone, Debug, Default)]
struct Seen {
    people: Vec<(String, String)>,
    /// Since when nobody else has been in the call.
    alone_since: Option<u64>,
    /// The engine said it left this call for being alone.
    left_alone: bool,
    /// The engine said the person called declined this call.
    declined: bool,
    /// Where the call was, kept after Leave forgets `connection`.
    place: Option<Place>,
    name: String,
}

pub fn kind_of(scope: CallScope) -> CallKind {
    match scope {
        CallScope::Dm => CallKind::Direct,
        CallScope::Group => CallKind::Group,
        CallScope::Channel => CallKind::Channel,
    }
}

/// The call controls whose state shows at once and is confirmed by the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Toggle {
    Mute,
    Deafen,
    Camera,
    Screen,
}

#[derive(Clone, Copy, Debug, Default)]
struct Pending {
    value: Option<bool>,
    seq: u64,
    in_flight: u32,
}

/// The screen pop-out (`call/stream-window.tsx`): one shared screen in its own window.
#[derive(Clone, Debug)]
pub struct Popout {
    pub window: Option<window::Id>,
    pub root_id: String,
    pub name: String,
    pub size: Option<Size>,
    pub scale: f32,
    pub fullscreen: bool,
    pub on_top: bool,
}

/// What the area asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Toast(String),
    /// Go to a place (the call bar's name, a voice channel's row).
    Navigate(Route),
    /// Open the pop-out window with [`stream_window_settings`] and send back [`Msg::StreamWindowOpened`].
    OpenStreamWindow { title: String },
    /// The call header's search: filter the conversation's messages (`chat::Msg::Filter`).
    Search(String),
    /// Play the join or leave sound (the alerts area owns sounds and their settings).
    Sound(RosterSound),
}

#[derive(Clone, Debug)]
pub enum Msg {
    // From the app.
    /// The route changed (or the voice channel list did): the boards and the shown streams are worked out again.
    Navigated,
    MainWindow(window::Id),
    /// The main window was hidden to the tray or shown again.
    MainVisible(bool),
    /// The push-to-talk key went down or up.
    PushToTalk(bool),
    StreamWindowOpened(window::Id),
    WindowClosed(window::Id),

    // Engine reads.
    Loaded(u64, Result<Arc<Snapshot>, String>),
    EnvLoaded(Arc<Env>),
    LiveLoaded(String, u64, Result<Arc<LiveInfo>, String>),
    RingLoaded(Box<Ringing>),
    Devices(Result<Arc<AudioDevices>, String>),
    Level(Option<MicLevel>),
    Thumb(usize, Result<Vec<u8>, String>),
    Sources(Result<Vec<ShareSource>, String>),
    SoundAvailable(bool),

    // Timers and windows.
    Tick,
    Rescaled(window::Id, f32),
    KeyEnter,
    KeyEscape,

    // Joining and leaving.
    JoinChannel { community: String, channel: String, name: String },
    StartCall(Place),
    StartVideoCall(String),
    JoinLive,
    Joined { place: Place, name: String, video: bool, result: Result<(), String> },
    Leave,
    Left(Result<(), String>),
    /// The ended call's Rejoin or Call back.
    Again,
    /// Close the ended call's summary.
    DismissEnded,

    // Ringing.
    Answer { video: bool },
    Decline,
    QuickReply(String),
    StartMuted(bool),
    Settled(String, Option<Place>, Result<(), String>),

    // Controls.
    Toggle(Toggle),
    Toggled(Toggle, u64, Result<(), String>),
    ToggleStats,
    Spotlight(Option<String>),
    PickSharer(String),
    ToggleStrip,
    ToggleFullscreen,
    ToggleOnTop,
    StageSize(Size),
    ScreenVolume(String, u32),
    ToggleStreamMute(String),

    // The DM and group call split.
    SplitSize(Size),
    DragStart,
    DragMove(Point),
    DragEnd,
    SplitReset,
    ToggleCollapsed,

    // The pop-out.
    PopOut(String),
    BringBack,
    PopoutSize(Size),
    PopoutFullscreen,
    PopoutOnTop,

    // The share dialog.
    OpenShare,
    OpenStreamSettings,
    CloseShare,
    ShareTab(share::Tab),
    ShareChoose(bool),
    SharePick(usize),
    ShareSound(bool),
    SoundSet(Result<(), String>),
    SharePreset(String),
    ShareHeight(u32),
    ShareFps(u32),
    ShareKbps(u32),
    ShareSend(u64),
    GoLive,

    // The lobby.
    LobbyMic,
    LobbyCamera,
    LobbyCameraSet(Result<(), String>),
    LobbyDismiss,
    ChooseInput(String),
    ChooseOutput(String),

    Done,
    /// The call header's search box changed.
    Search(String),
    Out(Out),
}

pub struct State {
    /// What the call header's search box holds; cleared on every navigation, as the chat's filter is.
    pub(crate) search: String,
    snapshot: Query<Arc<Snapshot>>,
    env: Option<Arc<Env>>,
    env_asked: bool,
    /// Where this device's call is. A channel or group room carries no id, so the join remembers it.
    connection: Option<Place>,
    /// A join on its way, and the name of where it goes.
    joining: Option<(Place, String)>,
    /// Leave was pressed: the call is gone from view until the engine agrees.
    leaving: bool,
    /// What the current call has seen, for its summary.
    seen: Seen,
    /// The call that just ended here, until it is dismissed, replaced or left behind.
    ended: Option<Ended>,
    pending: HashMap<Toggle, Pending>,
    /// What this device shares, while it does.
    sharing: Option<Option<ShareSource>>,
    sharing_sound: bool,

    ringing: Option<Ringing>,
    settling: bool,
    /// A group call's name, from the ringing call or the lobby: the room does not carry it.
    group_name: Option<String>,
    start_muted: bool,

    pub(crate) mode: Mode,
    picked: Option<String>,
    strip_open: bool,
    fullscreen: bool,
    on_top: bool,
    stats_open: bool,
    stage: Option<Size>,
    scale: f32,
    main_window: Option<window::Id>,
    main_visible: bool,

    split: f32,
    split_height: f32,
    dragging: bool,
    collapsed: bool,

    popout: Option<Popout>,
    share: Option<share::Dialog>,
    share_settings: Settings,
    volumes: Lru<String, u32>,
    muted_volume: HashMap<String, u32>,

    self_camera: Option<image::Handle>,
    self_screen: Option<image::Handle>,

    live: Option<(String, Query<Arc<LiveInfo>>)>,
    lobby_dismissed: Option<String>,
    lobby_mic_on: bool,
    lobby_camera: bool,
    devices: Option<Arc<AudioDevices>>,
    devices_asked: bool,
    level: Option<MicLevel>,
    meter_on: bool,

    ptt_held: bool,
    /// Decoded picture count per shown stream and when it last moved, so a tile whose camera went off shows the
    /// avatar again.
    frames: HashMap<StreamKey, (u64, Instant)>,
    /// The streams handed to the hub at the last sync, with their widths.
    pub(crate) shown: Vec<(StreamKey, u32)>,
    now_ms: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            snapshot: Query::default(),
            env: None,
            env_asked: false,
            connection: None,
            joining: None,
            leaving: false,
            seen: Seen::default(),
            ended: None,
            pending: HashMap::new(),
            sharing: None,
            sharing_sound: false,
            ringing: None,
            settling: false,
            group_name: None,
            start_muted: false,
            mode: Mode::Grid,
            picked: None,
            strip_open: true,
            fullscreen: false,
            on_top: false,
            stats_open: false,
            stage: None,
            scale: 1.0,
            main_window: None,
            main_visible: true,
            split: layout::DEFAULT_SPLIT,
            split_height: 0.0,
            dragging: false,
            collapsed: false,
            popout: None,
            share: None,
            share_settings: Settings::default(),
            volumes: Lru::new(VOLUMES),
            muted_volume: HashMap::new(),
            self_camera: None,
            self_screen: None,
            live: None,
            lobby_dismissed: None,
            search: String::new(),
            lobby_mic_on: true,
            lobby_camera: false,
            devices: None,
            devices_asked: false,
            level: None,
            meter_on: false,
            ptt_held: false,
            frames: HashMap::new(),
            shown: Vec::new(),
            now_ms: now_ms(),
        }
    }
}

fn out(o: Out) -> Task<Msg> {
    Task::done(Msg::Out(o))
}

fn toast(text: impl Into<String>) -> Task<Msg> {
    out(Out::Toast(text.into()))
}

/// Runs a blocking engine call on the blocking pool.
fn blocking<T: Send + 'static>(
    engine: &Engine,
    f: impl FnOnce(Engine) -> Result<T, String> + Send + 'static,
    then: impl FnOnce(Result<T, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    let engine = engine.clone();
    Task::perform(async move { tokio::task::spawn_blocking(move || f(engine)).await.map_err(|e| e.to_string()).and_then(|r| r) }, then)
}

fn parse<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad id {s}"))
}

impl State {
    // ----- Reading -----

    /// The call on this device, unless Leave was pressed.
    pub fn call(&self) -> Option<&CallView> {
        if self.leaving {
            return None;
        }
        self.snapshot.value().and_then(|s| s.call.as_ref())
    }

    pub fn me(&self) -> Option<(&str, &str)> {
        self.snapshot.value().filter(|s| !s.me_root.is_empty()).map(|s| (s.me_root.as_str(), s.me_name.as_str()))
    }

    pub fn ringing(&self) -> Option<&Ringing> {
        self.ringing.as_ref()
    }

    pub fn connection(&self) -> Option<&Place> {
        self.connection.as_ref()
    }

    pub fn joining(&self) -> Option<&Place> {
        self.joining.as_ref().map(|(p, _)| p)
    }

    /// The call that just ended here, while its summary shows.
    pub fn ended(&self) -> Option<&Ended> {
        self.ended.as_ref()
    }

    /// How long nobody else has been in the call, while that is so.
    pub fn alone_ms(&self) -> Option<u64> {
        self.seen.alone_since.map(|t| self.now_ms.saturating_sub(t))
    }

    /// Whether anyone else has been in the current call.
    pub fn had_others(&self) -> bool {
        !self.seen.people.is_empty()
    }

    /// The ended call while the call bar still shows it.
    pub fn ended_recently(&self) -> Option<&Ended> {
        self.ended.as_ref().filter(|e| self.now_ms.saturating_sub(e.at_ms) < ENDED_BAR_MS)
    }

    pub fn popout(&self) -> Option<&Popout> {
        self.popout.as_ref()
    }

    /// Whether `id` is the pop-out window, whose view is [`State::stream_window`].
    pub fn owns_window(&self, id: window::Id) -> bool {
        self.popout.as_ref().and_then(|p| p.window) == Some(id)
    }

    /// The main stage is full screen: the app shows [`State::pane`] as the whole window.
    pub fn covers_window(&self) -> bool {
        self.fullscreen && self.call().is_some()
    }

    fn shown_value(&self, t: Toggle) -> bool {
        if let Some(v) = self.pending.get(&t).and_then(|p| p.value) {
            return v;
        }
        let call = self.call();
        match t {
            Toggle::Mute => call.is_some_and(|c| c.muted),
            Toggle::Deafen => call.is_some_and(|c| c.deafened),
            Toggle::Camera => call.is_some_and(|c| c.camera),
            Toggle::Screen => self.sharing.is_some(),
        }
    }

    pub fn muted(&self) -> bool {
        self.shown_value(Toggle::Mute)
    }

    pub fn deafened(&self) -> bool {
        self.shown_value(Toggle::Deafen)
    }

    pub fn camera(&self) -> bool {
        self.shown_value(Toggle::Camera)
    }

    pub fn screen(&self) -> bool {
        self.shown_value(Toggle::Screen)
    }

    /// Whether calls and connections go through Tor with the IP hidden (every link relayed), from the app's network
    /// settings read once per call.
    pub(crate) fn tor(&self) -> bool {
        self.env.as_ref().is_some_and(|e| e.tor)
    }

    /// What the main column shows for `route`. `voice_channel` says the route's channel is a voice channel.
    pub fn board(&self, route: &Route, voice_channel: bool) -> Option<Board> {
        let place = Place::of_route(route)?;
        if self.joining().is_some_and(|p| *p == place) {
            return Some(Board::Joining);
        }
        let call = self.call();
        let here = match (&place, call) {
            (Place::Dm { peer }, Some(c)) => c.scope == CallScope::Dm && c.peer.as_deref() == Some(peer.as_str()),
            (Place::Group { .. }, Some(c)) => c.scope == CallScope::Group && self.connection.as_ref() == Some(&place),
            (Place::Channel { .. }, Some(c)) => c.scope == CallScope::Channel && self.connection.as_ref() == Some(&place),
            (_, None) => false,
        };
        if here {
            return Some(Board::Call);
        }
        if call.is_none() && self.ended.as_ref().is_some_and(|e| e.place == place) {
            return Some(Board::Ended);
        }
        match place {
            Place::Channel { .. } => voice_channel.then_some(Board::Idle),
            Place::Dm { .. } | Place::Group { .. } => {
                let key = Place::conversation_key(route)?;
                let live = self.live.as_ref().filter(|(k, _)| *k == key)?.1.value()?;
                (live.live.is_some() && self.lobby_dismissed.as_deref() != Some(key.as_str())).then_some(Board::Lobby)
            }
        }
    }

    /// The people on the stage, you first.
    fn people(&self) -> Vec<Person> {
        let Some(call) = self.call() else { return Vec::new() };
        let mut out = Vec::with_capacity(call.participants.len() + 1);
        if let Some((root, name)) = self.me() {
            out.push(Person { root_id: root.into(), name: name.into(), me: true, screen: self.screen() });
        }
        out.extend(call.participants.iter().map(|p| Person { root_id: p.root_id.clone(), name: p.display_name.clone(), me: false, screen: p.screen }));
        out
    }

    fn compact(&self) -> bool {
        self.collapsed && self.call().is_some_and(|c| c.scope != CallScope::Channel)
    }

    /// The layout of the stage now.
    pub fn plan(&self, route: &Route) -> Plan {
        let people = self.people();
        let visible = self.main_visible && self.board(route, false) == Some(Board::Call);
        let popped = self.popout.as_ref().filter(|p| p.window.is_some()).map(|p| p.root_id.as_str());
        layout::plan(&layout::Input {
            people: &people,
            mode: &self.mode,
            picked: self.picked.as_deref(),
            strip_open: self.strip_open,
            stage: self.stage,
            scale: self.scale,
            visible,
            compact: self.compact(),
            popped,
        })
    }

    /// Whether a shown stream has a recent picture, so its tile draws video over the avatar.
    pub fn has_picture(&self, video: &VideoHub, key: &StreamKey) -> bool {
        let decoded = video.stats(key).map_or(0, |s| s.decoded);
        decoded > 0 && self.frames.get(key).is_none_or(|(count, at)| *count != decoded || at.elapsed() < STALE_AFTER)
    }

    // ----- Engine events -----

    /// Marks what an engine event makes stale. Returns true when the area wants a flush.
    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        match event {
            EngineEvent::CallUpdated | EngineEvent::CallSpeaking | EngineEvent::CommunitiesChanged | EngineEvent::AvatarChanged { .. } => {
                self.snapshot.invalidate();
                true
            }
            EngineEvent::IncomingCall { .. } => true,
            EngineEvent::CallMissed { call_id, .. } | EngineEvent::CallAnsweredElsewhere { call_id } => {
                if self.ringing.as_ref().is_some_and(|r| r.call_id == *call_id) {
                    self.ringing = None;
                    self.settling = false;
                }
                false
            }
            EngineEvent::ConversationChanged { .. }
            | EngineEvent::Dm { .. }
            | EngineEvent::Group { .. }
            | EngineEvent::DmChanged { .. }
            | EngineEvent::ContactsChanged => match &mut self.live {
                Some((_, q)) => {
                    q.invalidate();
                    true
                }
                None => false,
            },
            EngineEvent::VideoFrame { root_id, screen, jpeg, .. } => {
                let mine = self.me().is_some_and(|(me, _)| me == root_id);
                let wanted = if *screen { self.sharing.is_some() } else { self.camera() || self.lobby_camera };
                if mine && wanted {
                    if let Some(bytes) = share::base64(jpeg) {
                        let handle = image::Handle::from_bytes(bytes);
                        if *screen {
                            self.self_screen = Some(handle);
                        } else {
                            self.self_camera = Some(handle);
                        }
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// An engine event the area needs more than a re-read for. The app calls this for every event, before
    /// `on_event`; it returns the ringing read for an incoming call.
    pub fn on_event_task(&mut self, event: &EngineEvent, cx: &Cx) -> Task<Msg> {
        match event {
            EngineEvent::IncomingCall { call_id, from, scope, conv } if self.ringing.is_none() => {
                let (call_id, from, scope, conv) = (call_id.clone(), from.clone(), *scope, conv.clone());
                blocking(cx.engine, move |e| Ok(Ringing::read(&e, call_id, from, scope, conv)), |r: Result<Ringing, String>| match r {
                    Ok(r) => Msg::RingLoaded(Box::new(r)),
                    Err(_) => Msg::Done,
                })
            }
            // The engine left the call itself; the `CallUpdated` that came with it clears the call view. Whichever lands
            // first, the summary says why: an end already noted as a drop is this one.
            EngineEvent::CallLeftAlone { .. } => {
                self.seen.left_alone = true;
                match self.ended.as_mut().filter(|e| e.reason == EndReason::Dropped) {
                    Some(e) => {
                        e.reason = EndReason::Alone;
                        let elsewhere = Place::of_route(cx.route).as_ref() != Some(&e.place);
                        match call_end::toast_elsewhere(e.reason, e.kind, &e.name, ALONE_AFTER_MS / 1000).filter(|_| elsewhere) {
                            Some(t) => toast(t),
                            None => Task::none(),
                        }
                    }
                    None => Task::none(),
                }
            }
            // Comes before the `CallUpdated` that ends the call; should the summary already be written, it is this one.
            EngineEvent::CallDeclined { .. } => {
                self.seen.declined = true;
                if let Some(e) = self.ended.as_mut().filter(|e| e.reason == EndReason::NoAnswer) {
                    e.reason = EndReason::Declined;
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Reads what is stale. Called once per coalesced flush.
    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        let mut tasks = Vec::new();
        if self.snapshot.needs_fetch() {
            tasks.push(fetch(
                &mut self.snapshot,
                cx.engine,
                |e| {
                    let me = e.me();
                    Ok(Arc::new(Snapshot { call: e.call_state(), me_root: me.root_id, me_name: me.display_name }))
                },
                |g, v| Msg::Loaded(g, Ok(v)),
                |g, e| Msg::Loaded(g, Err(e)),
            ));
        }
        if let Some(key) = Place::conversation_key(cx.route) {
            if self.live.as_ref().is_none_or(|(k, _)| *k != key) {
                self.live = Some((key.clone(), Query::default()));
            }
            if let Some((_, q)) = self.live.as_mut().filter(|(_, q)| q.needs_fetch()) {
                let route = cx.route.clone();
                let (k1, k2) = (key.clone(), key);
                tasks.push(fetch(q, cx.engine, move |e| read_live(&e, &route).map(Arc::new), move |g, v| Msg::LiveLoaded(k1, g, Ok(v)), move |g, e| Msg::LiveLoaded(k2, g, Err(e))));
            }
        } else {
            self.live = None;
        }
        if !self.env_asked {
            if let Some(services) = cx.services {
                self.env_asked = true;
                let s = services.clone();
                tasks.push(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let net = s.network_settings();
                            Env { tor: net.tor && net.hide_ip, ptt_key: s.voice().prefs().voice.ptt_binding().map(str::to_owned) }
                        })
                        .await
                        .unwrap_or_default()
                    },
                    |env| Msg::EnvLoaded(Arc::new(env)),
                ));
            }
        }
        Task::batch(tasks)
    }

    /// After a lagged event stream or an engine restart: everything is read again.
    pub fn resync(&mut self, cx: &Cx) -> Task<Msg> {
        self.snapshot.invalidate();
        if let Some((_, q)) = &mut self.live {
            q.invalidate();
        }
        self.env_asked = false;
        self.flush(cx)
    }

    // ----- Updates -----

    pub fn update(&mut self, msg: Msg, cx: &Cx, video: Option<&mut VideoHub>) -> Task<Msg> {
        let task = self.handle(msg, cx);
        let follow = self.after(cx, video);
        Task::batch([task, follow])
    }

    fn toggle(&mut self, t: Toggle, cx: &Cx) -> Task<Msg> {
        if self.call().is_none() {
            return Task::none();
        }
        if matches!(t, Toggle::Camera | Toggle::Screen) && self.tor() && !self.shown_value(t) {
            return toast(TOR_NO_VIDEO);
        }
        if t == Toggle::Screen && !self.shown_value(t) {
            return self.handle(Msg::OpenShare, cx);
        }
        let next = !self.shown_value(t);
        let p = self.pending.entry(t).or_default();
        p.value = Some(next);
        p.seq += 1;
        p.in_flight += 1;
        let seq = p.seq;
        let done = move |r: Result<(), String>| Msg::Toggled(t, seq, r);
        match t {
            Toggle::Mute => {
                let e = cx.engine.clone();
                Task::perform(async move { e.set_mute(next).await.map_err(|e| e.to_string()) }, done)
            }
            Toggle::Deafen => blocking(cx.engine, move |e| e.set_deafened(next).map_err(|e| e.to_string()), done),
            Toggle::Camera => {
                if !next {
                    self.self_camera = None;
                }
                blocking(cx.engine, move |e| e.set_camera(next).map_err(|e| e.to_string()), done)
            }
            Toggle::Screen => {
                if !next {
                    self.self_screen = None;
                }
                blocking(cx.engine, move |e| e.set_screen_share(false, None).map_err(|e| e.to_string()), done)
            }
        }
    }

    fn join(&mut self, place: Place, name: String, video: bool, cx: &Cx) -> Task<Msg> {
        if self.joining.is_some() {
            return Task::none();
        }
        let leave_first = self.call().is_some();
        self.joining = Some((place.clone(), name.clone()));
        self.leaving = false;
        let e = cx.engine.clone();
        let p = place.clone();
        let work = async move {
            if leave_first {
                e.leave_call().await.map_err(|e| e.to_string())?;
            }
            match &p {
                Place::Channel { community, channel } => {
                    e.join_call(parse::<CommunityId>(community)?, parse::<ChannelId>(channel)?).await.map_err(|e| e.to_string())
                }
                Place::Dm { peer } => e.call_dm(parse::<RootId>(peer)?).await.map_err(|e| e.to_string()),
                Place::Group { id } => e.join_group_call(parse::<ConvId>(id)?).await.map_err(|e| e.to_string()),
            }
        };
        Task::perform(work, move |result| Msg::Joined { place, name, video, result })
    }

    fn handle(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        match msg {
            Msg::Navigated => {
                self.search.clear();
                // An ended call's summary goes once its place has been on screen and the user moves on.
                let here = Place::of_route(cx.route);
                if let Some(e) = &mut self.ended {
                    if here.as_ref() == Some(&e.place) {
                        e.shown = true;
                    } else if e.shown {
                        self.ended = None;
                    }
                }
                let key = Place::conversation_key(cx.route);
                if self.lobby_dismissed.is_some() && self.lobby_dismissed != key {
                    self.lobby_dismissed = None;
                }
                self.flush(cx)
            }
            Msg::MainWindow(id) => {
                self.main_window = Some(id);
                window::scale_factor(id).map(move |f| Msg::Rescaled(id, f))
            }
            Msg::MainVisible(on) => {
                self.main_visible = on;
                Task::none()
            }
            Msg::PushToTalk(held) => {
                self.ptt_held = held;
                Task::none()
            }
            Msg::StreamWindowOpened(id) => match &mut self.popout {
                Some(p) => {
                    p.window = Some(id);
                    window::scale_factor(id).map(move |f| Msg::Rescaled(id, f))
                }
                // The pop-out was given up before its window came: close it.
                None => window::close(id),
            },
            Msg::WindowClosed(id) => {
                if self.owns_window(id) {
                    self.popout = None;
                }
                Task::none()
            }
            Msg::Loaded(g, Ok(v)) => {
                let before = self.snapshot.value().and_then(|s| s.call.clone());
                let had = before.is_some();
                let was_leaving = self.leaving;
                if self.snapshot.finish(g, v) {
                    let noted = self.note_change(before.as_ref(), was_leaving, cx);
                    Task::batch([noted, self.landed(had, cx)])
                } else {
                    Task::none()
                }
            }
            Msg::Loaded(g, Err(e)) => {
                tracing::warn!(error = %e, "call state read failed");
                self.snapshot.fail(g);
                Task::none()
            }
            Msg::EnvLoaded(env) => {
                self.env = Some(env);
                Task::none()
            }
            Msg::LiveLoaded(key, g, r) => {
                if let Some((k, q)) = &mut self.live {
                    if *k == key {
                        match r {
                            Ok(v) => {
                                q.finish(g, v);
                            }
                            Err(e) => {
                                tracing::warn!(error = %e, "live call read failed");
                                q.fail(g);
                            }
                        }
                    }
                }
                Task::none()
            }
            Msg::RingLoaded(r) => {
                if self.ringing.is_none() {
                    self.ringing = Some(*r);
                    self.settling = false;
                    self.start_muted = false;
                }
                Task::none()
            }
            Msg::Devices(r) => {
                match r {
                    Ok(d) => self.devices = Some(d),
                    Err(e) => tracing::warn!(error = %e, "audio devices not listed"),
                }
                Task::none()
            }
            Msg::Level(l) => {
                self.level = l;
                Task::none()
            }
            Msg::Tick => {
                self.now_ms = now_ms();
                Task::none()
            }
            Msg::Rescaled(id, f) => {
                match &mut self.popout {
                    Some(p) if p.window == Some(id) => p.scale = f,
                    _ => self.scale = f,
                }
                Task::none()
            }
            Msg::KeyEnter if self.ringing.is_some() => self.handle(Msg::Answer { video: false }, cx),
            Msg::KeyEnter => Task::none(),
            Msg::KeyEscape => {
                if self.popout.as_ref().is_some_and(|p| p.fullscreen) {
                    return self.handle(Msg::PopoutFullscreen, cx);
                }
                if self.fullscreen {
                    return self.handle(Msg::ToggleFullscreen, cx);
                }
                Task::none()
            }

            Msg::JoinChannel { community, channel, name } => {
                let place = Place::Channel { community, channel };
                let nav = out(Out::Navigate(place.route()));
                if self.connection.as_ref() == Some(&place) && self.call().is_some() {
                    return nav;
                }
                if self.joining.is_some() {
                    return nav;
                }
                Task::batch([nav, self.join(place, format!("#{name}"), false, cx)])
            }
            Msg::StartCall(place) => {
                let name = match &place {
                    Place::Channel { .. } => "the voice channel".to_string(),
                    _ => "the call".to_string(),
                };
                self.join(place, name, false, cx)
            }
            Msg::StartVideoCall(peer) => self.join(Place::Dm { peer }, "the call".into(), true, cx),
            Msg::JoinLive => {
                let Some(place) = Place::of_route(cx.route) else { return Task::none() };
                if matches!(place, Place::Group { .. }) {
                    self.group_name = self.live.as_ref().and_then(|(_, q)| q.value()).map(|l| l.name.clone());
                }
                let muted = !self.lobby_mic_on;
                let preview = if self.lobby_camera {
                    self.lobby_camera = false;
                    self.self_camera = None;
                    blocking(cx.engine, |e| e.set_camera_preview(false).map_err(|e| e.to_string()), |_| Msg::Done)
                } else {
                    Task::none()
                };
                if muted {
                    self.pending.entry(Toggle::Mute).or_default().value = Some(true);
                }
                Task::batch([preview, self.join(place, "the call".into(), false, cx)])
            }
            Msg::Joined { place, name, video, result } => {
                self.joining = None;
                match result {
                    Ok(()) => {
                        self.connection = Some(place);
                        self.snapshot.invalidate();
                        let mut tasks = vec![self.flush(cx)];
                        if video {
                            tasks.push(self.handle(Msg::Toggle(Toggle::Camera), cx));
                        }
                        // The lobby's "mic off" holds the mute once the call is there.
                        if self.pending.get(&Toggle::Mute).and_then(|p| p.value) == Some(true) {
                            let e = cx.engine.clone();
                            let p = self.pending.entry(Toggle::Mute).or_default();
                            p.seq += 1;
                            p.in_flight += 1;
                            let seq = p.seq;
                            tasks.push(Task::perform(async move { e.set_mute(true).await.map_err(|e| e.to_string()) }, move |r| {
                                Msg::Toggled(Toggle::Mute, seq, r)
                            }));
                        }
                        Task::batch(tasks)
                    }
                    Err(e) => {
                        self.pending.remove(&Toggle::Mute);
                        toast(format!("Could not join {name}: {e}"))
                    }
                }
            }
            Msg::Leave => {
                let Some(call) = self.call().cloned() else { return Task::none() };
                // The summary shows at once, not after the engine has told every peer.
                let summary = self.summarize(&call, true, cx);
                self.leaving = true;
                let e = cx.engine.clone();
                Task::batch([summary, Task::perform(async move { e.leave_call().await.map_err(|e| e.to_string()) }, Msg::Left)])
            }
            Msg::Left(r) => match r {
                Ok(()) => {
                    self.connection = None;
                    self.snapshot.invalidate();
                    self.flush(cx)
                }
                Err(e) => {
                    self.leaving = false;
                    self.ended = None;
                    self.snapshot.invalidate();
                    Task::batch([self.flush(cx), toast(format!("Could not leave the call: {e}"))])
                }
            },
            Msg::Again => {
                let Some(e) = self.ended.clone() else { return Task::none() };
                match e.place {
                    Place::Channel { community, channel } => self.handle(Msg::JoinChannel { community, channel, name: e.name.trim_start_matches('#').to_owned() }, cx),
                    Place::Group { .. } => {
                        self.group_name = Some(e.name.clone());
                        self.join(e.place, "the call".into(), false, cx)
                    }
                    Place::Dm { .. } => self.join(e.place, "the call".into(), false, cx),
                }
            }
            Msg::DismissEnded => {
                self.ended = None;
                Task::none()
            }

            Msg::Answer { video } => {
                let Some(r) = self.ringing.clone().filter(|_| !self.settling) else { return Task::none() };
                self.settling = true;
                if r.is_group() {
                    self.group_name = Some(r.name.clone());
                }
                let muted = self.start_muted;
                let place = match &r.group {
                    Some(id) => Place::Group { id: id.clone() },
                    None => Place::Dm { peer: r.caller.root_id.clone() },
                };
                let e = cx.engine.clone();
                let id = r.call_id.clone();
                let work = async move {
                    let leave_first = e.call_state().is_some();
                    if leave_first {
                        e.leave_call().await.map_err(|e| e.to_string())?;
                    }
                    e.accept_call(id).await.map_err(|e| e.to_string())?;
                    if muted {
                        if let Err(err) = e.set_mute(true).await {
                            tracing::warn!(error = %err, "could not start muted");
                        }
                    }
                    if video {
                        let cam = e.clone();
                        let started = tokio::task::spawn_blocking(move || cam.set_camera(true)).await;
                        if let Ok(Err(err)) = started {
                            tracing::warn!(error = %err, "camera did not start");
                        }
                    }
                    Ok(())
                };
                Task::perform(work, move |res| Msg::Settled(r.call_id.clone(), Some(place.clone()), res))
            }
            Msg::Decline => {
                let Some(r) = self.ringing.clone().filter(|_| !self.settling) else { return Task::none() };
                self.settling = true;
                let e = cx.engine.clone();
                let id = r.call_id.clone();
                Task::perform(async move { e.decline_call(id).await.map_err(|e| e.to_string()) }, move |res| Msg::Settled(r.call_id.clone(), None, res))
            }
            Msg::QuickReply(text) => {
                let Some(r) = self.ringing.clone().filter(|_| !self.settling) else { return Task::none() };
                self.settling = true;
                let e = cx.engine.clone();
                let id = r.call_id.clone();
                let (group, caller) = (r.group.clone(), r.caller.root_id.clone());
                let work = async move {
                    match group {
                        Some(g) => e.send_to_conversation(parse(&g)?, text).await.map(|_| ()).map_err(|e| e.to_string())?,
                        None => e.send_dm(parse(&caller)?, text).await.map(|_| ()).map_err(|e| e.to_string())?,
                    }
                    e.decline_call(id).await.map_err(|e| e.to_string())
                };
                Task::perform(work, move |res| Msg::Settled(r.call_id.clone(), None, res))
            }
            Msg::StartMuted(on) => {
                self.start_muted = on;
                Task::none()
            }
            Msg::Settled(call_id, place, r) => {
                let current = self.ringing.as_ref().is_some_and(|x| x.call_id == call_id);
                match r {
                    Ok(()) => {
                        if current {
                            self.ringing = None;
                        }
                        self.settling = false;
                        if let Some(place) = place {
                            self.leaving = false;
                            self.connection = Some(place.clone());
                            self.snapshot.invalidate();
                            return Task::batch([out(Out::Navigate(place.route())), self.flush(cx)]);
                        }
                        Task::none()
                    }
                    Err(e) => {
                        self.settling = false;
                        toast(e)
                    }
                }
            }

            Msg::Toggle(t) => self.toggle(t, cx),
            Msg::Toggled(t, seq, r) => {
                let p = self.pending.entry(t).or_default();
                p.in_flight = p.in_flight.saturating_sub(1);
                match r {
                    Ok(()) => {
                        if t == Toggle::Screen && p.seq == seq && p.value == Some(false) {
                            self.sharing = None;
                            self.sharing_sound = false;
                            p.value = None;
                        } else if t == Toggle::Screen && p.seq == seq && p.value == Some(true) {
                            p.value = None;
                        }
                        self.snapshot.invalidate();
                        self.flush(cx)
                    }
                    Err(e) => {
                        if p.seq == seq {
                            p.value = None;
                        }
                        if t == Toggle::Screen {
                            self.sharing = None;
                        }
                        toast(e)
                    }
                }
            }
            Msg::ToggleStats => {
                self.stats_open = !self.stats_open;
                Task::none()
            }
            Msg::Spotlight(root) => {
                self.mode = root.map_or(Mode::Grid, Mode::Spotlight);
                Task::none()
            }
            Msg::PickSharer(root) => {
                self.picked = Some(root);
                Task::none()
            }
            Msg::ToggleStrip => {
                self.strip_open = !self.strip_open;
                Task::none()
            }
            Msg::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen && self.call().is_some();
                let mode = if self.fullscreen { window::Mode::Fullscreen } else { window::Mode::Windowed };
                self.main_window.map_or_else(Task::none, |id| window::set_mode(id, mode))
            }
            Msg::ToggleOnTop => {
                self.on_top = !self.on_top && self.call().is_some();
                let level = if self.on_top { window::Level::AlwaysOnTop } else { window::Level::Normal };
                self.main_window.map_or_else(Task::none, |id| window::set_level(id, level))
            }
            Msg::StageSize(size) => {
                self.stage = Some(size);
                Task::none()
            }
            Msg::ScreenVolume(root, percent) => {
                let percent = percent.min(200);
                *self.volumes.touch(root.clone(), || 100) = percent;
                blocking(cx.engine, move |e| {
                    e.set_screen_volume(&root, percent);
                    Ok(())
                }, |_: Result<(), String>| Msg::Done)
            }
            Msg::ToggleStreamMute(root) => {
                let now = self.volume_of(&root);
                let next = if now > 0 {
                    self.muted_volume.insert(root.clone(), now);
                    0
                } else {
                    self.muted_volume.remove(&root).unwrap_or(100)
                };
                self.handle(Msg::ScreenVolume(root, next), cx)
            }

            Msg::SplitSize(size) => {
                self.split_height = size.height;
                Task::none()
            }
            Msg::DragStart => {
                self.dragging = true;
                Task::none()
            }
            Msg::DragMove(p) => {
                if self.dragging {
                    self.split = layout::split_at(p.y, self.split_height);
                }
                Task::none()
            }
            Msg::DragEnd => {
                self.dragging = false;
                Task::none()
            }
            Msg::SplitReset => {
                self.split = layout::clamp_split(layout::DEFAULT_SPLIT, self.split_height);
                Task::none()
            }
            Msg::ToggleCollapsed => {
                self.collapsed = !self.collapsed;
                Task::none()
            }

            Msg::PopOut(root) => {
                let name = self.call().and_then(|c| c.participants.iter().find(|p| p.root_id == root)).map(|p| p.display_name.clone()).unwrap_or_default();
                let close = self.close_popout();
                self.popout = Some(Popout { window: None, root_id: root, name: name.clone(), size: None, scale: self.scale, fullscreen: false, on_top: false });
                Task::batch([close, out(Out::OpenStreamWindow { title: format!("{name}\u{2019}s screen") })])
            }
            Msg::BringBack => self.close_popout(),
            Msg::PopoutSize(size) => {
                if let Some(p) = &mut self.popout {
                    p.size = Some(size);
                }
                Task::none()
            }
            Msg::PopoutFullscreen => match &mut self.popout {
                Some(Popout { window: Some(id), fullscreen, .. }) => {
                    *fullscreen = !*fullscreen;
                    window::set_mode(*id, if *fullscreen { window::Mode::Fullscreen } else { window::Mode::Windowed })
                }
                _ => Task::none(),
            },
            Msg::PopoutOnTop => match &mut self.popout {
                Some(Popout { window: Some(id), on_top, .. }) => {
                    *on_top = !*on_top;
                    window::set_level(*id, if *on_top { window::Level::AlwaysOnTop } else { window::Level::Normal })
                }
                _ => Task::none(),
            },

            Msg::OpenShare | Msg::OpenStreamSettings => {
                if self.call().is_none() {
                    return Task::none();
                }
                if self.tor() {
                    return toast(TOR_NO_VIDEO);
                }
                let live = matches!(msg, Msg::OpenStreamSettings) && self.sharing.is_some();
                self.share = Some(share::Dialog::new(live, self.sharing.clone().flatten(), self.sharing_sound));
                let mut tasks = vec![
                    Task::perform(
                        async { tokio::task::spawn_blocking(dissent_core::list_share_sources).await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) },
                        Msg::Sources,
                    ),
                    Task::perform(async { tokio::task::spawn_blocking(dissent_core::screen_audio_available).await.unwrap_or(false) }, Msg::SoundAvailable),
                ];
                if !live {
                    // A new share starts without sound, whatever the last one did.
                    self.sharing_sound = false;
                    tasks.push(blocking(cx.engine, |e| e.set_screen_audio(false).map_err(|e| e.to_string()), |_| Msg::Done));
                }
                Task::batch(tasks)
            }
            Msg::CloseShare => {
                self.share = None;
                Task::none()
            }
            Msg::Sources(r) => {
                let Some(d) = &mut self.share else { return Task::none() };
                let r = r.map(|mut list| {
                    list.truncate(share::MAX_SOURCES);
                    list
                });
                d.thumbs = vec![None; r.as_ref().map_or(0, Vec::len)];
                if let (Ok(list), None) = (&r, &d.source) {
                    if !d.live {
                        d.source = list.iter().find(|s| s.primary).cloned();
                    }
                }
                d.sources = Some(r);
                d.thumbs_asked = 0;
                self.ask_thumbs(cx, share::THUMBS_AT_ONCE)
            }
            Msg::Thumb(i, r) => {
                let Some(d) = &mut self.share else { return Task::none() };
                if let (Ok(bytes), Some(slot)) = (r, d.thumbs.get_mut(i)) {
                    *slot = Some(image::Handle::from_bytes(bytes));
                }
                self.ask_thumbs(cx, 1)
            }
            Msg::SoundAvailable(on) => {
                if let Some(d) = &mut self.share {
                    d.sound_available = Some(on);
                }
                Task::none()
            }
            Msg::ShareTab(tab) => {
                if let Some(d) = &mut self.share {
                    d.tab = tab;
                }
                Task::none()
            }
            Msg::ShareChoose(on) => {
                if let Some(d) = &mut self.share {
                    d.choosing = on;
                }
                Task::none()
            }
            Msg::SharePick(i) => {
                let Some(d) = &mut self.share else { return Task::none() };
                let Some(source) = d.sources.as_ref().and_then(|r| r.as_ref().ok()).and_then(|l| l.get(i)).cloned() else { return Task::none() };
                d.source = Some(source.clone());
                d.choosing = false;
                if d.live {
                    // Replaces what is shared, with no gap in the call for anyone else.
                    self.sharing = Some(Some(source.clone()));
                    let target = source.target;
                    return blocking(cx.engine, move |e| e.set_screen_share(true, Some(target)).map_err(|e| e.to_string()), |r| match r {
                        Ok(()) => Msg::Done,
                        Err(e) => Msg::Out(Out::Toast(e)),
                    });
                }
                Task::none()
            }
            Msg::ShareSound(on) => {
                let Some(d) = &mut self.share else { return Task::none() };
                d.sound = on;
                d.sound_failed = None;
                self.sharing_sound = on;
                blocking(cx.engine, move |e| e.set_screen_audio(on).map_err(|e| e.to_string()), Msg::SoundSet)
            }
            Msg::SoundSet(r) => {
                if let (Err(e), Some(d)) = (r, &mut self.share) {
                    d.sound = false;
                    d.sound_failed = Some(e);
                    self.sharing_sound = false;
                }
                Task::none()
            }
            Msg::SharePreset(name) => {
                let next = self.share_settings.with_preset(&name);
                self.change_settings(next)
            }
            Msg::ShareHeight(h) => self.change_settings(Settings { height: h, ..self.share_settings }),
            Msg::ShareFps(f) => self.change_settings(Settings { fps: f, ..self.share_settings }),
            Msg::ShareKbps(k) => {
                let next = self.share_settings.with_kbps(k);
                self.change_settings(next)
            }
            Msg::ShareSend(g) => {
                if self.share.as_ref().is_some_and(|d| d.live && d.send_generation == g) {
                    return self.send_quality(cx);
                }
                Task::none()
            }
            Msg::GoLive => {
                let Some(d) = self.share.take() else { return Task::none() };
                let Some(source) = d.source else {
                    self.share = Some(d);
                    return Task::none();
                };
                self.sharing = Some(Some(source.clone()));
                let p = self.pending.entry(Toggle::Screen).or_default();
                p.value = Some(true);
                p.seq += 1;
                p.in_flight += 1;
                let seq = p.seq;
                let (s, target) = (self.share_settings, source.target);
                blocking(
                    cx.engine,
                    move |e| {
                        e.set_screen_bitrate(s.kbps);
                        let (h, f) = s.quality();
                        e.set_screen_quality(h, f);
                        e.set_screen_share(true, Some(target)).map_err(|e| e.to_string())
                    },
                    move |r| Msg::Toggled(Toggle::Screen, seq, r),
                )
            }

            Msg::LobbyMic => {
                self.lobby_mic_on = !self.lobby_mic_on;
                Task::none()
            }
            Msg::LobbyCamera => {
                if self.tor() && !self.lobby_camera {
                    return toast(TOR_NO_VIDEO);
                }
                self.lobby_camera = !self.lobby_camera;
                let on = self.lobby_camera;
                if !on {
                    self.self_camera = None;
                }
                blocking(cx.engine, move |e| e.set_camera_preview(on).map_err(|e| e.to_string()), Msg::LobbyCameraSet)
            }
            Msg::LobbyCameraSet(r) => {
                if let Err(e) = r {
                    self.lobby_camera = false;
                    return toast(e);
                }
                Task::none()
            }
            Msg::LobbyDismiss => {
                self.lobby_dismissed = Place::conversation_key(cx.route);
                Task::none()
            }
            Msg::ChooseInput(name) => self.choose_device(true, name, cx),
            Msg::ChooseOutput(name) => self.choose_device(false, name, cx),

            Msg::Done => Task::none(),
            // The app handles these; one that reaches the area is dropped.
            Msg::Search(q) => {
                self.search = q.clone();
                Task::done(Msg::Out(Out::Search(q)))
            }
            Msg::Out(_) => Task::none(),
        }
    }

    /// Saves a microphone or speaker choice; a call in progress moves to it at once.
    fn choose_device(&mut self, input_side: bool, name: String, cx: &Cx) -> Task<Msg> {
        let Some(services) = cx.services.cloned() else { return Task::none() };
        let Some(d) = self.devices.as_deref() else { return Task::none() };
        let pick = (name != view::SYSTEM_DEFAULT).then_some(name);
        let (input, output) = if input_side { (pick, d.output.clone()) } else { (d.input.clone(), pick) };
        let engine = cx.engine.clone();
        {
                Task::perform(
                    async move {
                        services.voice().set_audio_devices(Some(engine), input, output).await.map_err(|e| e.to_string())?;
                        services.voice().audio_devices().await.map(Arc::new).map_err(|e| e.to_string())
                    },
                    Msg::Devices,
                )
        }
    }

    pub fn volume_of(&self, root: &str) -> u32 {
        self.volumes.get(&root.to_owned()).copied().unwrap_or(100)
    }

    fn change_settings(&mut self, next: Settings) -> Task<Msg> {
        self.share_settings = next;
        let Some(d) = &mut self.share else { return Task::none() };
        if !d.live {
            return Task::none();
        }
        d.send_generation += 1;
        let g = d.send_generation;
        Task::perform(tokio::time::sleep(Duration::from_millis(share::SEND_AFTER_MS)), move |_| Msg::ShareSend(g))
    }

    fn send_quality(&self, cx: &Cx) -> Task<Msg> {
        let s = self.share_settings;
        blocking(cx.engine, move |e| {
            e.set_screen_bitrate(s.kbps);
            let (h, f) = s.quality();
            e.set_screen_quality(h, f);
            Ok(())
        }, |_: Result<(), String>| Msg::Done)
    }

    fn ask_thumbs(&mut self, cx: &Cx, count: usize) -> Task<Msg> {
        let Some(d) = &mut self.share else { return Task::none() };
        let Some(Ok(list)) = &d.sources else { return Task::none() };
        let mut tasks = Vec::new();
        while tasks.len() < count && d.thumbs_asked < list.len() {
            let i = d.thumbs_asked;
            let target = list[i].target;
            d.thumbs_asked += 1;
            tasks.push(blocking(cx.engine, move |e| e.share_thumbnail(target).map_err(|e| e.to_string()), move |r| Msg::Thumb(i, r)));
        }
        Task::batch(tasks)
    }

    fn close_popout(&mut self) -> Task<Msg> {
        match self.popout.take().and_then(|p| p.window) {
            Some(id) => window::close(id),
            None => Task::none(),
        }
    }

    /// A new call snapshot landed: note who is in the call for its summary, play the join or leave sound, and when
    /// the call went away, write its summary (and toast it when its place is not on screen).
    fn note_change(&mut self, before: Option<&CallView>, was_leaving: bool, cx: &Cx) -> Task<Msg> {
        let now = now_ms();
        self.now_ms = now;
        let after = self.snapshot.value().and_then(|s| s.call.clone());
        let ids = |c: &CallView| c.participants.iter().map(|p| p.root_id.clone()).collect::<Vec<String>>();
        let (b, a) = (before.map(ids), after.as_ref().map(ids));
        let sound = call_end::roster_sound(b.as_ref().map(|v| v.iter().map(String::as_str).collect::<Vec<_>>()).as_deref(), a.as_ref().map(|v| v.iter().map(String::as_str).collect::<Vec<_>>()).as_deref());
        let mut tasks: Vec<Task<Msg>> = sound.map(|s| out(Out::Sound(s))).into_iter().collect();
        match (&after, before) {
            (Some(c), _) => {
                if before.is_none() {
                    // A new call: it starts with nothing seen, and replaces any summary.
                    self.seen = Seen::default();
                    self.ended = None;
                }
                for p in &c.participants {
                    if !self.seen.people.iter().any(|(r, _)| *r == p.root_id) {
                        self.seen.people.push((p.root_id.clone(), p.display_name.clone()));
                    }
                }
                if c.participants.is_empty() {
                    self.seen.alone_since.get_or_insert(now);
                } else {
                    self.seen.alone_since = None;
                }
                let place = self.connection.clone().or_else(|| c.peer.clone().map(|peer| Place::Dm { peer }));
                if place.is_some() {
                    self.seen.place = place;
                }
                let name = self.call_name();
                if !name.is_empty() {
                    self.seen.name = name;
                }
            }
            // Leave wrote the summary when it was pressed.
            (None, Some(c)) if self.joining.is_none() && !was_leaving => tasks.push(self.summarize(c, false, cx)),
            _ => {}
        }
        Task::batch(tasks)
    }

    /// Writes the summary of call `c`, which just ended (or is being left, `you_left`), from what it saw, and toasts
    /// it when its place is not on screen and the end was not the user's doing.
    fn summarize(&mut self, c: &CallView, you_left: bool, cx: &Cx) -> Task<Msg> {
        let now = now_ms();
        self.now_ms = now;
        let seen = std::mem::take(&mut self.seen);
        let Some(place) = seen.place.clone().or_else(|| self.connection.clone()) else { return Task::none() };
        let kind = kind_of(c.scope);
        let facts = EndFacts { you_left, left_alone: seen.left_alone, declined: seen.declined, had_others: !seen.people.is_empty(), others_at_end: c.participants.len() };
        let reason = call_end::classify(kind, facts);
        let name = match kind {
            CallKind::Direct => seen.people.first().map(|(_, n)| n.clone()).or_else(|| self.live_name()).unwrap_or(seen.name),
            _ => seen.name,
        };
        let on_screen = Place::of_route(cx.route).as_ref() == Some(&place);
        let note = call_end::toast_elsewhere(reason, kind, &name, ALONE_AFTER_MS / 1000).filter(|_| !on_screen);
        self.ended = Some(Ended { place, kind, name, reason, lasted_ms: now.saturating_sub(c.started_ms), people: seen.people, at_ms: now, shown: on_screen });
        note.map_or_else(Task::none, toast)
    }

    /// A new call snapshot landed: settle the optimistic state against it.
    fn landed(&mut self, had: bool, cx: &Cx) -> Task<Msg> {
        let call = self.snapshot.value().and_then(|s| s.call.clone());
        for (t, p) in self.pending.iter_mut() {
            if p.in_flight > 0 {
                continue;
            }
            let actual = match t {
                Toggle::Mute => call.as_ref().map(|c| c.muted),
                Toggle::Deafen => call.as_ref().map(|c| c.deafened),
                Toggle::Camera => call.as_ref().map(|c| c.camera),
                Toggle::Screen => None,
            };
            if actual.is_none() || actual == p.value {
                p.value = None;
            }
        }
        match &call {
            None => {
                self.leaving = false;
                self.connection = None;
                self.group_name = None;
                self.sharing = None;
                self.sharing_sound = false;
                self.self_camera = None;
                self.self_screen = None;
                self.share = None;
                self.picked = None;
                self.mode = Mode::Grid;
                self.stats_open = false;
                self.pending.retain(|_, p| p.in_flight > 0);
                let mut tasks = vec![self.close_popout()];
                if self.fullscreen {
                    self.fullscreen = false;
                    if let Some(id) = self.main_window {
                        tasks.push(window::set_mode(id, window::Mode::Windowed));
                    }
                }
                if self.on_top {
                    self.on_top = false;
                    if let Some(id) = self.main_window {
                        tasks.push(window::set_level(id, window::Level::Normal));
                    }
                }
                Task::batch(tasks)
            }
            Some(c) => {
                if self.connection.is_none() && c.scope == CallScope::Dm {
                    self.connection = c.peer.clone().map(|peer| Place::Dm { peer });
                }
                // A sharer who stopped is no longer picked; a spotlit person who left goes back to the grid.
                let picked_gone = self.picked.as_ref().is_some_and(|p| !c.participants.iter().any(|x| x.root_id == *p && x.screen));
                if picked_gone {
                    self.picked = None;
                }
                let spotlit_gone = match &self.mode {
                    Mode::Spotlight(root) => !self.me().is_some_and(|(m, _)| m == root) && !c.participants.iter().any(|x| x.root_id == *root),
                    Mode::Grid => false,
                };
                if spotlit_gone {
                    self.mode = Mode::Grid;
                }
                if !had {
                    // A new call: settings may have changed since the last one.
                    self.env_asked = false;
                    return self.flush(cx);
                }
                Task::none()
            }
        }
    }

    /// After every message: the streams on screen, the pop-out, the lobby's microphone meter and devices.
    fn after(&mut self, cx: &Cx, video: Option<&mut VideoHub>) -> Task<Msg> {
        let mut tasks = Vec::new();
        // The pop-out goes when its sharer stops or the call ends.
        let popped_sharing = self.popout.as_ref().is_some_and(|p| self.call().is_some_and(|c| c.participants.iter().any(|x| x.root_id == p.root_id && x.screen)));
        if self.popout.is_some() && !popped_sharing && self.snapshot.value().is_some() {
            tasks.push(self.close_popout());
        }
        self.sync_video(cx.route, video);

        // The lobby: its devices, its microphone meter (the mic test, outside a call) and its camera preview.
        let lobby = self.board(cx.route, false) == Some(Board::Lobby);
        if let Some(services) = cx.services {
            if lobby && !self.devices_asked {
                self.devices_asked = true;
                let s = services.clone();
                tasks.push(Task::perform(async move { s.voice().audio_devices().await.map(Arc::new).map_err(|e| e.to_string()) }, Msg::Devices));
            }
            let want_meter = lobby && self.call().is_none();
            if want_meter != self.meter_on {
                self.meter_on = want_meter;
                let s = services.clone();
                tasks.push(if want_meter {
                    Task::perform(async move { dissent_app::mic_test::start(s.voice(), false).await.map_err(|e| e.to_string()) }, |r| {
                        if let Err(e) = r {
                            tracing::info!(error = %e, "no lobby mic meter");
                        }
                        Msg::Done
                    })
                } else {
                    self.level = None;
                    Task::perform(async move { dissent_app::mic_test::stop(s.voice()).await }, |()| Msg::Done)
                });
            }
        }
        if !lobby {
            self.devices_asked = false;
            if self.lobby_camera && self.joining.is_none() {
                self.lobby_camera = false;
                self.self_camera = None;
                tasks.push(blocking(cx.engine, |e| e.set_camera_preview(false).map_err(|e| e.to_string()), |_| Msg::Done));
            }
        }
        Task::batch(tasks)
    }

    /// Hands the hub exactly the streams drawn now, with their physical widths: the stage's tiles and the pop-out.
    /// The hub then runs a decoder for these and no others; with no call on screen it runs none.
    pub fn sync_video(&mut self, route: &Route, video: Option<&mut VideoHub>) {
        let Plan { mut shown, own, .. } = self.plan(route);
        if let Some(p) = self.popout.as_ref().filter(|p| p.window.is_some()) {
            let width = p.size.map_or(1280.0, |s| s.width) * if p.scale > 0.0 { p.scale } else { 1.0 };
            shown.push((StreamKey::screen(&p.root_id), width.round().max(1.0) as u32));
        }
        if let Some(video) = video {
            video.set_shown(shown.iter().cloned());
            video.set_own(own);
            let now = Instant::now();
            self.frames.retain(|k, _| shown.iter().any(|(s, _)| s == k));
            for (key, _) in &shown {
                let decoded = video.stats(key).map_or(0, |s| s.decoded);
                let entry = self.frames.entry(key.clone()).or_insert((decoded, now));
                if entry.0 != decoded {
                    *entry = (decoded, now);
                }
            }
        }
        self.shown = shown;
    }

    /// Timers and listeners, only while they are needed.
    pub fn subscription(&self, services: Option<&Arc<Services>>) -> Subscription<Msg> {
        let in_call = self.call().is_some();
        let mut subs = Vec::new();
        if in_call || self.ringing.is_some() || self.ended_recently().is_some() {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Msg::Tick));
        }
        if in_call {
            subs.push(window::events().filter_map(|(id, e)| match e {
                window::Event::Rescaled(f) => Some(Msg::Rescaled(id, f)),
                _ => None,
            }));
        }
        if self.ringing.is_some() || self.fullscreen || self.popout.as_ref().is_some_and(|p| p.fullscreen) {
            subs.push(keyboard::listen().filter_map(|e| match e {
                keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Enter), .. } => Some(Msg::KeyEnter),
                keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Escape), .. } => Some(Msg::KeyEscape),
                _ => None,
            }));
        }
        if self.meter_on {
            if let Some(s) = services {
                subs.push(Subscription::run_with(LevelKey(Arc::downgrade(s)), levels));
            }
        }
        Subscription::batch(subs)
    }
}

/// Reads the open conversation's live call and what the lobby says about it. Blocking.
fn read_live(engine: &Engine, route: &Route) -> Result<LiveInfo, String> {
    match route {
        Route::Dm { peer } => {
            let live = engine.live_call_of_dm(parse(peer)?);
            let name = engine.conversations().into_iter().find(|c| c.kind == "dm" && c.peer == *peer).map(|c| c.display_name).unwrap_or_default();
            Ok(LiveInfo { live, name, group: false, members: 2 })
        }
        Route::Group { id } => {
            let live = engine.live_call_of_group(parse(id)?);
            let conv = engine.conversations().into_iter().find(|c| c.id == *id);
            let name = conv.as_ref().map(|c| if c.display_name.is_empty() { c.name.clone() } else { c.display_name.clone() }).unwrap_or_default();
            Ok(LiveInfo { live, name, group: true, members: conv.map_or(0, |c| c.members.len()) })
        }
        _ => Err("not a conversation".into()),
    }
}

/// The mic level subscription's key: the services, by address.
struct LevelKey(std::sync::Weak<Services>);

impl std::hash::Hash for LevelKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.0.as_ptr() as usize).hash(state);
    }
}

fn levels(key: &LevelKey) -> impl iced::futures::Stream<Item = Msg> + use<> {
    let rx = key.0.upgrade().map(|s| s.voice().levels());
    iced::futures::stream::unfold(rx, |rx| async move {
        let mut rx = rx?;
        rx.changed().await.ok()?;
        let level = *rx.borrow_and_update();
        Some((Msg::Level(level), Some(rx)))
    })
}
