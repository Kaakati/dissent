//! Servers: create one, join one by invite link (and the deep-link join confirm), Server Settings (profile, privacy,
//! channels and categories, members and moderation, roles and bots, invites, bans), Channel Settings (overview,
//! permissions, invites) and the dialogs around them (create channel, categories, invite link, confirms). A port of
//! the web UI's `components/server-settings/*`, `channel-settings/*`, `dialogs/server-dialog.tsx`,
//! `create-channel-dialog.tsx`, `category-dialogs.tsx`, `invite-dialogs.tsx` and `deep-link-dialog.tsx`, on the area
//! contract in `areas/mod.rs`. The app wires it in as `areas/server/WIRING.md` says.
//!
//! The area reads the server it is about itself (`community_view`, `roles_view`, `list_invites`, `channel_access`),
//! only while one of its surfaces is open, and drops those reads when everything closes. Every write is a
//! [`writes::Write`] run off the UI thread. Layout moves, role assignments, moderation and revokes show at once and
//! are put back, with a toast, when the engine refuses them. What the area cannot do itself leaves it as
//! [`Msg::Out`].

pub mod forms;
pub mod picture;
pub mod writes;
mod view;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use dissent_core::{ChannelAccessView, CommunityId, CommunityView, EngineEvent, InvitePreviewView, InviteView, MemberInfo, MemberOnlyStatus};
use dissent_core::custom_roles::{RoleView, RolesView};
use dissent_ui_model::channel_layout::{self, Entry, MAX_CATEGORIES, MAX_CATEGORY_NAME};
use dissent_ui_model::moderation::{self, Action};
use dissent_ui_model::roles::{self as role_rules, Editor, GateDevice, RoleDraft, MAX_ROLE_NAME};
use dissent_ui_model::server::{self as rules, take_chars};
use iced::widget::text_editor;
use iced::{Subscription, Task};

use self::forms::{Access, Banner, Follow, NewChannel, Profile};
use self::picture::{Prepared, Shape};
use self::writes::{Done, Write};
use super::Cx;
use crate::store::fetch;
use crate::store::query::Query;
use crate::ui::images::{self, ImageCache, ImageKind};
use crate::ui::{Confirm, Kit, Layer, Qr, ToastKind};

/// Decoded icons and banners the area keeps: a few servers' worth, far under the app-wide budgets.
const PICTURE_BYTES: usize = 8 * 1024 * 1024;
const ICON_BYTES: usize = 2 * 1024 * 1024;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A Server Settings section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Profile,
    Privacy,
    Channels,
    Members,
    Roles,
    Invites,
    Bans,
}

impl Section {
    pub const SERVER: [Section; 3] = [Section::Profile, Section::Privacy, Section::Channels];
    pub const PEOPLE: [Section; 4] = [Section::Members, Section::Roles, Section::Invites, Section::Bans];

    pub fn label(self) -> &'static str {
        match self {
            Section::Profile => "Server Profile",
            Section::Privacy => "Privacy",
            Section::Channels => "Channels",
            Section::Members => "Members",
            Section::Roles => "Roles",
            Section::Invites => "Invites",
            Section::Bans => "Bans",
        }
    }
}

/// A Channel Settings section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelSection {
    Overview,
    Permissions,
    Invites,
}

impl ChannelSection {
    pub const ALL: [ChannelSection; 3] = [ChannelSection::Overview, ChannelSection::Permissions, ChannelSection::Invites];

    pub fn label(self) -> &'static str {
        match self {
            ChannelSection::Overview => "Overview",
            ChannelSection::Permissions => "Permissions",
            ChannelSection::Invites => "Invites",
        }
    }
}

/// The Servers dialog's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Create,
    Join,
}

/// A change to the channel layout, applied to whatever the layout is when it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutOp {
    StepChannel { channel: String, up: bool },
    StepCategory { category: String, up: bool },
    MoveTo { channel: String, category: Option<String> },
    Add { name: String },
    Rename { category: String, name: String },
    Delete { category: String },
}

/// A switch older apps cannot follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    RolesHonored { community: String },
    MemberOnly { community: String },
    History { community: String, all: bool },
}

/// What a confirm dialog goes on to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    DiscardChannel,
    DeleteChannel { community: String, channel: String },
    DeleteCategory { community: String, category: String },
    Leave { community: String },
    Moderate { community: String, user: String, action: Action },
    DeleteRole { community: String, role: String },
    RemoveBot { community: String, user: String, name: String },
    /// Go ahead for these devices.
    Gate(Gate, Vec<String>),
}

/// What the app does for the area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Toast(ToastKind, String),
    /// A server was created or joined, or the user asked to open one: navigate to it.
    OpenServer(String),
    /// A text channel was created: navigate to it.
    OpenChannel { community: String, channel: String },
    /// The user left a server: navigate away if it is open.
    Left(String),
}

/// What a read was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadKey {
    View,
    Roles,
    Invites,
    Access,
}

/// Which picture a pick is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickFor {
    NewServerIcon,
    Icon,
    Banner,
}

#[derive(Clone, Debug)]
pub enum Msg {
    // From the shell (see WIRING.md).
    OpenSettings(String),
    OpenSettingsAt(String, Section),
    CreateServer,
    JoinServer(Option<String>),
    CreateChannel { community: String, voice: bool, category: Option<String> },
    EditChannel { community: String, channel: String },
    Invite(String),
    CreateCategory(String),
    RenameCategory { community: String, category: String, name: String },
    DeleteCategory { community: String, category: String, name: String },
    Layout(String, LayoutOp),
    LeaveServer { community: String, name: String },
    Moderate { community: String, user: String, action: Action },

    // Server Settings.
    Close,
    Section(Section),
    Name(String),
    Preset(u8),
    RemoveBanner,
    Pick(PickFor),
    Picked(PickFor, Result<Option<Prepared>, String>),
    RemoveIcon,
    TraitEmoji(usize, String),
    TraitLabel(usize, String),
    ClearTraitEmoji(usize),
    Description(text_editor::Action),
    History(bool),
    Save,
    Reset,
    MemberOnly(bool),
    CheckMemberOnly,
    MemberOnlyRead(Result<Arc<MemberOnlyStatus>, String>),
    Grant { user: String, granted: bool },

    // Roles.
    /// Opens a role in the editor, or a new one.
    SelectRole(Option<String>),
    CloseRole,
    RoleName(String),
    RoleColor(String),
    RolePosition(String),
    RolePerm(String),
    SaveRole,
    DeleteRole,
    AssignRole { user: String, on: bool },
    BotName(String),
    BotRole(String),
    AddBot,
    RemoveBot { user: String, name: String },
    RolesHonored(bool),
    CheckRolesGate,
    GateRead(Gate, Result<(Vec<GateDevice>, Vec<GateDevice>), String>),

    // Invites.
    InviteExpiry(usize),
    NewInvite { full: bool },
    Revoke(String),
    Copy(String),

    // Channel Settings.
    ChannelSection(ChannelSection),
    ChName(String),
    Slowmode(u32),
    Visibility(&'static str),
    Bitrate(u32),
    UserLimit(u32),
    Relay(String),
    ChSave,
    ChReset,
    AskDeleteChannel,
    AccessPrivate(bool),
    AccessRole(String),
    AccessMember(String),
    AccessSave,
    AccessReset,

    // Dialogs.
    Tab(Tab),
    ServerName(String),
    InviteText(String),
    /// An edit in the Join tab's invite box (a three-row text editor, so a long link wraps).
    InviteEdit(iced::widget::text_editor::Action),
    DoCreateServer,
    DoJoin,
    PreviewRead(String, Result<Arc<InvitePreviewView>, String>),
    OpenJoined(String),
    NewChName(String),
    NewChVoice(bool),
    NewChPrivate(bool),
    NewChRole(String),
    NewChMember(String),
    DoCreateChannel,
    CategoryName(String),
    DoCategory,
    DismissDialog,
    Confirmed(Ask),
    CancelConfirm,

    // Engine.
    /// My root id and display name.
    Me(String, String),
    View(String, u64, Arc<CommunityView>),
    Roles(String, u64, Arc<RolesView>),
    Invites(String, u64, Arc<Vec<InviteView>>),
    Access(String, u64, Arc<ChannelAccessView>),
    ReadFailed(ReadKey, u64, String),
    Image(images::Loaded),
    Wrote(Box<Write>, Result<Done, String>),
    Out(Out),
}

/// The role editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleForm {
    /// `None` for a new role.
    pub id: Option<String>,
    pub draft: RoleDraft,
    pub position: String,
    pub busy: bool,
}

/// Server Settings, open on one section.
pub struct ServerPage {
    pub section: Section,
    /// The profile form, once the server's view is read.
    pub profile: Option<Follow<Profile>>,
    pub description: text_editor::Content,
    /// Leaving with unsaved changes shakes the bar: how many times it was tried.
    pub shake: u32,
    pub saving: bool,
    pub icon_busy: bool,
    pub role: Option<RoleForm>,
    pub bot_name: String,
    pub bot_roles: Vec<String>,
    pub roles_gate: Option<(Vec<GateDevice>, Vec<GateDevice>)>,
    pub member_only: Option<Result<Arc<MemberOnlyStatus>, String>>,
    pub gate_busy: bool,
    pub invite_expiry: usize,
}

impl ServerPage {
    fn new(section: Section) -> Self {
        Self {
            section,
            profile: None,
            description: text_editor::Content::new(),
            shake: 0,
            saving: false,
            icon_busy: false,
            role: None,
            bot_name: String::new(),
            bot_roles: Vec::new(),
            roles_gate: None,
            member_only: None,
            gate_busy: false,
            invite_expiry: 0,
        }
    }

    pub fn dirty(&self) -> bool {
        self.profile.as_ref().is_some_and(|f| !forms::profile_changes(&f.saved, &f.draft).is_empty())
    }
}

/// Channel Settings for one channel.
pub struct ChannelPage {
    pub channel: String,
    pub section: ChannelSection,
    pub form: Option<Follow<forms::Channel>>,
    pub access: Option<Follow<Access>>,
    pub access_error: Option<String>,
    pub invite_expiry: usize,
}

pub enum Page {
    Server(Box<ServerPage>),
    Channel(Box<ChannelPage>),
}

/// The Servers dialog.
#[derive(Debug, Default)]
pub struct Servers {
    pub tab: Option<Tab>,
    pub name: String,
    pub name_touched: bool,
    pub icon: Option<Prepared>,
    pub invite: String,
    /// The invite box's text, kept equal to `invite`.
    pub invite_box: iced::widget::text_editor::Content,
    pub busy: bool,
}

pub enum Dialog {
    Servers(Servers),
    /// The deep-link join confirm.
    Join { link: String, preview: Option<Result<Arc<InvitePreviewView>, String>>, busy: bool },
    CreateChannel { community: String, category: Option<String>, place: String, form: NewChannel, busy: bool },
    /// Create (no `category`) or rename a category.
    Category { community: String, category: Option<String>, name: String },
    /// `qr` is the link's QR code, encoded when the link arrives.
    Invite { community: String, link: Option<Result<String, String>>, qr: Qr },
    /// A bot's token, shown once.
    Token(String),
}

/// Optimistic changes: each shows at once, is put back on failure, and goes once a read after its success lands.
#[derive(Debug)]
pub struct Optimistic<T> {
    items: Vec<(T, bool)>,
}

impl<T> Default for Optimistic<T> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<T: PartialEq> Optimistic<T> {
    pub fn push(&mut self, item: T) {
        self.items.retain(|(i, _)| *i != item);
        self.items.push((item, false));
    }

    /// The write succeeded: the change goes once the next read shows it.
    pub fn settle(&mut self, item: &T) {
        for (i, settled) in &mut self.items {
            if i == item {
                *settled = true;
            }
        }
    }

    /// The write failed: the change is taken back.
    pub fn drop_item(&mut self, item: &T) {
        self.items.retain(|(i, _)| i != item);
    }

    /// A fresh read landed.
    pub fn landed(&mut self) {
        self.items.retain(|(_, settled)| !settled);
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter().map(|(i, _)| i)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

pub struct State {
    /// The server the open surfaces are about.
    community: Option<String>,
    view: Query<Arc<CommunityView>>,
    roles: Query<Arc<RolesView>>,
    invites: Query<Arc<Vec<InviteView>>>,
    access: Query<Arc<ChannelAccessView>>,
    page: Option<Page>,
    dialogs: Vec<Dialog>,
    confirm: Option<Confirm<Ask>>,
    /// A layout change waiting for the server's view to be read (sent before any surface was open).
    queued: Vec<LayoutOp>,
    layout: Option<(Vec<Entry>, bool)>,
    assigns: Optimistic<(String, String, bool)>,
    deleted_roles: Optimistic<String>,
    moderated: Optimistic<(String, Action)>,
    revoked: Optimistic<String>,
    images: ImageCache,
    next_category: u64,
    /// My root id, read when a surface opens.
    me: Option<String>,
    #[cfg(test)]
    pub outs: Vec<Out>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            community: None,
            view: Query::default(),
            roles: Query::default(),
            invites: Query::default(),
            access: Query::default(),
            page: None,
            dialogs: Vec::new(),
            confirm: None,
            queued: Vec::new(),
            layout: None,
            assigns: Optimistic::default(),
            deleted_roles: Optimistic::default(),
            moderated: Optimistic::default(),
            revoked: Optimistic::default(),
            images: ImageCache::with_budgets(PICTURE_BYTES, ICON_BYTES),
            next_category: 0,
            me: None,
            #[cfg(test)]
            outs: Vec::new(),
        }
    }
}

fn toast(kind: ToastKind, text: impl Into<String>) -> Task<Msg> {
    Task::done(Msg::Out(Out::Toast(kind, text.into())))
}

fn devices_of(list: &[dissent_core::custom_roles::GateDevice]) -> Vec<GateDevice> {
    list.iter().map(|d| GateDevice { device: d.device.clone(), name: d.name.clone() }).collect()
}

impl State {
    // ---- reading ----

    /// Whether Server Settings or Channel Settings fills the window.
    pub fn page_open(&self) -> bool {
        self.page.is_some()
    }

    /// Whether anything of the area shows.
    pub fn is_open(&self) -> bool {
        self.page.is_some() || !self.dialogs.is_empty() || self.confirm.is_some() || !self.queued.is_empty()
    }

    pub fn community(&self) -> Option<&str> {
        self.community.as_deref()
    }

    pub fn page(&self) -> Option<&Page> {
        self.page.as_ref()
    }

    pub fn server_page(&self) -> Option<&ServerPage> {
        match &self.page {
            Some(Page::Server(p)) => Some(p),
            _ => None,
        }
    }

    pub fn channel_page(&self) -> Option<&ChannelPage> {
        match &self.page {
            Some(Page::Channel(p)) => Some(p),
            _ => None,
        }
    }

    fn server_page_mut(&mut self) -> Option<&mut ServerPage> {
        match &mut self.page {
            Some(Page::Server(p)) => Some(p),
            _ => None,
        }
    }

    fn channel_page_mut(&mut self) -> Option<&mut ChannelPage> {
        match &mut self.page {
            Some(Page::Channel(p)) => Some(p),
            _ => None,
        }
    }

    pub fn dialogs(&self) -> &[Dialog] {
        &self.dialogs
    }

    pub fn confirm(&self) -> Option<&Confirm<Ask>> {
        self.confirm.as_ref()
    }

    /// The open server's view, when read.
    pub fn view_data(&self) -> Option<&CommunityView> {
        self.view.value().map(|v| &**v)
    }

    pub fn roles_data(&self) -> Option<&RolesView> {
        self.roles.value().map(|v| &**v)
    }

    pub fn invites_data(&self) -> Option<&[InviteView]> {
        self.invites.value().map(|v| v.as_slice())
    }

    pub fn images(&self) -> &ImageCache {
        &self.images
    }

    /// The layout as it shows now, with a move in flight applied.
    pub fn layout(&self) -> Vec<Entry> {
        match (&self.layout, self.view_data()) {
            (Some((entries, _)), _) => entries.clone(),
            (None, Some(v)) => writes::layout_of(v),
            (None, None) => Vec::new(),
        }
    }

    /// A member's role and ban as they show now, with moderation in flight applied.
    pub fn member_state(&self, m: &MemberInfo) -> (String, bool) {
        let mut role = m.role.clone();
        let mut banned = m.banned;
        for (user, action) in self.moderated.iter() {
            if *user == m.root_id {
                match action {
                    Action::Ban => banned = true,
                    Action::Unban => banned = false,
                    a => role = a.role_after(&role),
                }
            }
        }
        (role, banned)
    }

    /// Whether `user` holds `role` as it shows now.
    pub fn holds(&self, role: &RoleView, user: &str) -> bool {
        let mut on = role.members.iter().any(|m| m == user);
        for (r, u, set) in self.assigns.iter() {
            if *r == role.id && u == user {
                on = *set;
            }
        }
        on
    }

    /// The custom roles as they show now (a delete in flight hides its role).
    pub fn roles_shown(&self) -> Vec<&RoleView> {
        self.roles_data().map_or_else(Vec::new, |r| r.roles.iter().filter(|r| !self.deleted_roles.iter().any(|d| *d == r.id)).collect())
    }

    pub fn is_revoked(&self, invite: &InviteView) -> bool {
        invite.revoked || self.revoked.iter().any(|r| *r == invite.id)
    }

    pub fn editor(&self) -> Editor {
        self.roles_data().map_or_else(Editor::default, |r| Editor { my_perms: r.my_perms.clone(), my_ceiling: r.my_ceiling })
    }

    /// How many optimistic changes wait, for tests.
    pub fn pending_len(&self) -> usize {
        self.assigns.len() + self.deleted_roles.len() + self.moderated.len() + self.revoked.len() + usize::from(self.layout.is_some())
    }

    // ---- the contract ----

    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        let Some(open) = self.community.as_deref() else { return false };
        match event {
            EngineEvent::CommunityUpdated { community_id } if community_id == open => {}
            EngineEvent::StorageGrantAsked { .. } => {}
            EngineEvent::CommunitiesChanged | EngineEvent::AvatarChanged { .. } => {}
            _ => return false,
        }
        self.invalidate();
        true
    }

    fn invalidate(&mut self) {
        self.view.invalidate();
        self.roles.invalidate();
        self.invites.invalidate();
        self.access.invalidate();
    }

    fn wants_roles(&self) -> bool {
        self.server_page().is_some_and(|p| matches!(p.section, Section::Roles | Section::Members))
    }

    fn wants_invites(&self) -> bool {
        self.server_page().is_some_and(|p| p.section == Section::Invites)
            || self.channel_page().is_some_and(|p| p.section == ChannelSection::Invites)
    }

    fn access_channel(&self) -> Option<String> {
        self.channel_page().filter(|p| p.section == ChannelSection::Permissions).map(|p| p.channel.clone())
    }

    /// Reads what the open surfaces show and is stale.
    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(c) = self.community.clone() else { return Task::none() };
        let Ok(cid) = c.parse::<CommunityId>() else { return Task::none() };
        let mut tasks = Vec::new();
        if self.view.needs_fetch() {
            let key = c.clone();
            tasks.push(fetch(
                &mut self.view,
                cx.engine,
                move |e| e.community_view(cid).map(Arc::new).map_err(|e| e.to_string()),
                move |g, v| Msg::View(key, g, v),
                |g, e| Msg::ReadFailed(ReadKey::View, g, e),
            ));
        }
        if self.wants_roles() && self.roles.needs_fetch() {
            let key = c.clone();
            tasks.push(fetch(
                &mut self.roles,
                cx.engine,
                move |e| e.roles_view(cid).map(Arc::new).map_err(|e| e.to_string()),
                move |g, v| Msg::Roles(key, g, v),
                |g, e| Msg::ReadFailed(ReadKey::Roles, g, e),
            ));
        }
        if self.wants_invites() && self.invites.needs_fetch() {
            let key = c.clone();
            tasks.push(fetch(
                &mut self.invites,
                cx.engine,
                move |e| e.list_invites(cid).map(Arc::new).map_err(|e| e.to_string()),
                move |g, v| Msg::Invites(key, g, v),
                |g, e| Msg::ReadFailed(ReadKey::Invites, g, e),
            ));
        }
        if let Some(ch) = self.access_channel() {
            if self.access.needs_fetch() {
                if let Ok(chid) = ch.parse() {
                    tasks.push(fetch(
                        &mut self.access,
                        cx.engine,
                        move |e| e.channel_access(cid, chid).map(Arc::new).map_err(|e| e.to_string()),
                        move |g, v| Msg::Access(ch, g, v),
                        |g, e| Msg::ReadFailed(ReadKey::Access, g, e),
                    ));
                }
            }
        }
        Task::batch(tasks)
    }

    /// After a lagged event stream: everything is read again.
    pub fn resync(&mut self, cx: &Cx) -> Task<Msg> {
        self.invalidate();
        self.flush(cx)
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        // Escape is the dialog layers' (`ui::layer::trap`); nothing here ticks.
        Subscription::none()
    }

    pub fn view<'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit) -> iced::Element<'a, Msg> {
        view::page(self, cx, kit)
    }

    /// The area's dialogs, bottom first, for `ui::templates::host`.
    pub fn layers<'a>(&'a self, cx: &Cx<'a>, kit: &'a Kit) -> Vec<Layer<'a, Msg>> {
        view::layers(self, cx, kit)
    }

    // ---- focus ----

    /// Makes `community` the one the area is about; a different one drops what was read for the last.
    fn focus(&mut self, community: &str) {
        if self.community.as_deref() == Some(community) {
            return;
        }
        self.community = Some(community.to_string());
        self.view = Query::default();
        self.roles = Query::default();
        self.invites = Query::default();
        self.access = Query::default();
        self.layout = None;
        self.assigns.clear();
        self.deleted_roles.clear();
        self.moderated.clear();
        self.revoked.clear();
    }

    /// When nothing shows any more, what was read goes, so a closed area holds nothing.
    fn tidy(&mut self) {
        if !self.is_open() && self.layout.is_none() && self.pending_len() == 0 {
            self.community = None;
            self.view = Query::default();
            self.roles = Query::default();
            self.invites = Query::default();
            self.access = Query::default();
        }
    }

    fn close_dialog(&mut self, pred: impl Fn(&Dialog) -> bool) {
        self.dialogs.retain(|d| !pred(d));
    }

    fn write(&mut self, cx: &Cx, w: Write) -> Task<Msg> {
        let engine = cx.engine.clone();
        let back = w.clone();
        Task::perform(writes::run(engine, w), move |r| Msg::Wrote(Box::new(back.clone()), r))
    }

    fn ask(&mut self, title: &str, body: String, confirm: &str, danger: bool, ask: Ask) {
        let c = Confirm::new(title, body, confirm, ask);
        self.confirm = Some(if danger { c.danger() } else { c });
    }

    fn server_name(&self) -> String {
        self.view_data().map_or_else(|| "this server".into(), |v| v.name.clone())
    }

    // ---- update ----

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        let task = self.step(msg, cx);
        self.tidy();
        task
    }

    fn step(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        match msg {
            Msg::OpenSettings(c) => self.open_settings(cx, &c, Section::Profile),
            Msg::OpenSettingsAt(c, s) => self.open_settings(cx, &c, s),
            Msg::CreateServer | Msg::JoinServer(None) => {
                let join = matches!(msg, Msg::JoinServer(None));
                self.close_dialog(|d| matches!(d, Dialog::Servers(_)));
                self.dialogs.push(Dialog::Servers(Servers { tab: Some(if join { Tab::Join } else { Tab::Create }), ..Default::default() }));
                self.read_me(cx)
            }
            Msg::JoinServer(Some(link)) => {
                self.close_dialog(|d| matches!(d, Dialog::Join { .. }));
                self.dialogs.push(Dialog::Join { link: link.clone(), preview: None, busy: false });
                let engine = cx.engine.clone();
                let l = link.clone();
                Task::perform(async move { engine.invite_preview(&l).await.map(Arc::new).map_err(|e| e.to_string()) }, move |r| {
                    Msg::PreviewRead(link.clone(), r)
                })
            }
            Msg::CreateChannel { community, voice, category } => {
                self.focus(&community);
                let place = self.place_name(category.as_deref());
                let mut form = NewChannel::default();
                form.set_voice(voice);
                self.dialogs.push(Dialog::CreateChannel { community, category, place, form, busy: false });
                self.flush(cx)
            }
            Msg::EditChannel { community, channel } => {
                self.focus(&community);
                self.page = Some(Page::Channel(Box::new(ChannelPage {
                    channel,
                    section: ChannelSection::Overview,
                    form: None,
                    access: None,
                    access_error: None,
                    invite_expiry: 0,
                })));
                self.access = Query::default();
                let sync = self.sync_forms();
                Task::batch([sync, self.flush(cx)])
            }
            Msg::Invite(community) => {
                self.focus(&community);
                self.dialogs.push(Dialog::Invite { community: community.clone(), link: None, qr: Qr::default() });
                self.write(cx, Write::CreateInvite { community, expires_ms: None, full: false })
            }
            Msg::CreateCategory(community) => {
                self.focus(&community);
                if self.view_data().is_some() && channel_layout::categories_of(&self.layout()).len() >= MAX_CATEGORIES {
                    return toast(ToastKind::Error, format!("A server has at most {MAX_CATEGORIES} categories"));
                }
                self.dialogs.push(Dialog::Category { community, category: None, name: String::new() });
                self.flush(cx)
            }
            Msg::RenameCategory { community, category, name } => {
                self.focus(&community);
                self.dialogs.push(Dialog::Category { community, category: Some(category), name });
                self.flush(cx)
            }
            Msg::DeleteCategory { community, category, name } => {
                self.focus(&community);
                self.ask(
                    "Delete Category",
                    format!("Delete the category “{name}”? Its channels stay, outside any category."),
                    "Delete Category",
                    true,
                    Ask::DeleteCategory { community, category },
                );
                self.flush(cx)
            }
            Msg::Layout(community, op) => {
                self.focus(&community);
                if self.view_data().is_none() {
                    self.queued.push(op);
                    return self.flush(cx);
                }
                self.apply_layout(cx, op)
            }
            Msg::LeaveServer { community, name } => {
                self.focus(&community);
                self.ask(
                    &format!("Leave '{name}'"),
                    format!("Are you sure you want to leave {name}? You won't be able to rejoin unless you are re-invited."),
                    "Leave Server",
                    true,
                    Ask::Leave { community },
                );
                Task::none()
            }
            Msg::Moderate { community, user, action } => {
                self.focus(&community);
                let name = self
                    .view_data()
                    .and_then(|v| v.members.iter().find(|m| m.root_id == user))
                    .map_or_else(|| "this member".into(), |m| m.display_name.clone());
                match moderation::confirm_text(action, &name, &self.server_name()) {
                    Some(body) => {
                        self.ask("Please confirm", body, action.label(), action.danger(), Ask::Moderate { community, user, action });
                        self.flush(cx)
                    }
                    None => self.moderate(cx, community, user, action),
                }
            }

            Msg::Close => self.close_page(),
            Msg::Section(s) => {
                let mut read = Task::none();
                if let Some(p) = self.server_page_mut() {
                    p.section = s;
                    if s == Section::Privacy && p.member_only.is_none() {
                        read = self.read_member_only(cx);
                    }
                }
                Task::batch([read, self.flush(cx)])
            }
            Msg::Name(n) => self.edit_profile(|d| d.name = take_chars(&n, rules::MAX_SERVER_NAME)),
            Msg::Preset(p) => self.edit_profile(|d| d.banner = Banner::Preset(p)),
            Msg::RemoveBanner => self.edit_profile(|d| d.banner = Banner::None),
            Msg::TraitEmoji(i, e) => self.edit_profile(|d| {
                if let Some(s) = d.slots.get_mut(i) {
                    // One emoji: the last one typed.
                    s.emoji = e.chars().rev().find(|c| !c.is_whitespace()).map(String::from).unwrap_or_default();
                }
            }),
            Msg::ClearTraitEmoji(i) => self.edit_profile(|d| {
                if let Some(s) = d.slots.get_mut(i) {
                    s.emoji.clear();
                }
            }),
            Msg::TraitLabel(i, l) => self.edit_profile(|d| {
                if let Some(s) = d.slots.get_mut(i) {
                    s.label = take_chars(&l, rules::MAX_TRAIT_LABEL);
                }
            }),
            Msg::Description(action) => {
                if let Some(p) = self.server_page_mut() {
                    p.description.perform(action);
                    let text = p.description.text();
                    let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
                    let kept = take_chars(&text, rules::MAX_DESCRIPTION);
                    if kept != text {
                        p.description = text_editor::Content::with_text(&kept);
                    }
                    if let Some(f) = p.profile.as_mut() {
                        f.draft.description = kept;
                    }
                }
                Task::none()
            }
            Msg::Reset => {
                if let Some(p) = self.server_page_mut() {
                    if let Some(f) = p.profile.as_mut() {
                        f.reset();
                        p.description = text_editor::Content::with_text(&f.draft.description);
                    }
                    p.shake = 0;
                }
                Task::none()
            }
            Msg::Save => self.save_profile(cx),
            Msg::Pick(what) => {
                let shape = if what == PickFor::Banner { Shape::Banner } else { Shape::Icon };
                Task::perform(picture::pick(shape), move |r| Msg::Picked(what, r))
            }
            Msg::Picked(_, Ok(None)) => Task::none(),
            Msg::Picked(_, Err(e)) => toast(ToastKind::Error, e),
            Msg::Picked(what, Ok(Some(p))) => match what {
                PickFor::NewServerIcon => {
                    if let Some(Dialog::Servers(s)) = self.dialogs.iter_mut().find(|d| matches!(d, Dialog::Servers(_))) {
                        s.icon = Some(p);
                    }
                    Task::none()
                }
                PickFor::Banner => self.edit_profile(|d| d.banner = Banner::Upload(p.bytes.clone())),
                PickFor::Icon => {
                    let Some(c) = self.community.clone() else { return Task::none() };
                    if let Some(page) = self.server_page_mut() {
                        page.icon_busy = true;
                    }
                    self.write(cx, Write::SetIcon { community: c, bytes: Some(p.bytes) })
                }
            },
            Msg::RemoveIcon => {
                let Some(c) = self.community.clone() else { return Task::none() };
                if let Some(page) = self.server_page_mut() {
                    page.icon_busy = true;
                }
                self.write(cx, Write::SetIcon { community: c, bytes: None })
            }
            Msg::History(all) => {
                let Some(community) = self.community.clone() else { return Task::none() };
                if self.view_data().is_some_and(|v| (v.history == "all") == all) {
                    return Task::none();
                }
                self.read_gate(cx, Gate::History { community, all })
            }
            Msg::MemberOnly(on) => {
                let Some(community) = self.community.clone() else { return Task::none() };
                if let Some(p) = self.server_page_mut() {
                    p.gate_busy = true;
                }
                if on {
                    self.read_gate(cx, Gate::MemberOnly { community })
                } else {
                    self.write(cx, Write::SetMemberOnly { community, on: false, confirmed: Vec::new() })
                }
            }
            Msg::CheckMemberOnly => self.read_member_only(cx),
            Msg::MemberOnlyRead(r) => {
                if let Some(p) = self.server_page_mut() {
                    p.member_only = Some(r);
                }
                Task::none()
            }
            Msg::Grant { user, granted } => {
                let Some(community) = self.community.clone() else { return Task::none() };
                self.write(cx, Write::GrantStorage { community, user, granted })
            }

            Msg::SelectRole(id) => {
                let editor = self.editor();
                let form = match &id {
                    Some(id) => self.roles_shown().into_iter().find(|r| r.id == *id).map(|r| RoleForm {
                        id: Some(r.id.clone()),
                        draft: RoleDraft { name: r.name.clone(), color: r.color.clone(), perms: r.perms.clone(), position: r.position },
                        position: r.position.to_string(),
                        busy: false,
                    }),
                    None => {
                        let position = editor.next_position(self.roles_shown().iter().map(|r| r.position));
                        Some(RoleForm { id: None, draft: RoleDraft { position, ..Default::default() }, position: position.to_string(), busy: false })
                    }
                };
                if let Some(p) = self.server_page_mut() {
                    p.role = form;
                }
                Task::none()
            }
            Msg::CloseRole => {
                if let Some(p) = self.server_page_mut() {
                    p.role = None;
                }
                Task::none()
            }
            Msg::RoleName(n) => self.edit_role(|f, _| f.draft.name = take_chars(&n, MAX_ROLE_NAME)),
            Msg::RoleColor(c) => self.edit_role(|f, _| f.draft.color = take_chars(c.trim(), 7)),
            Msg::RolePosition(t) => self.edit_role(|f, ed| {
                f.position = t.chars().filter(char::is_ascii_digit).take(5).collect();
                f.draft.position = ed.clamp_position(&f.position);
            }),
            Msg::RolePerm(p) => self.edit_role(|f, ed| {
                f.draft.toggle(ed, &p);
            }),
            Msg::SaveRole => self.save_role(cx),
            Msg::DeleteRole => {
                let Some(community) = self.community.clone() else { return Task::none() };
                let Some(role) = self.server_page().and_then(|p| p.role.as_ref()).and_then(|f| f.id.clone()) else { return Task::none() };
                let name = self.server_page().and_then(|p| p.role.as_ref()).map_or_else(String::new, |f| f.draft.name.clone());
                self.ask("Delete Role", format!("Delete the role {name}? Its holders lose what it gives them."), "Delete role", true, Ask::DeleteRole { community, role });
                Task::none()
            }
            Msg::AssignRole { user, on } => {
                let Some(community) = self.community.clone() else { return Task::none() };
                let Some(role) = self.server_page().and_then(|p| p.role.as_ref()).and_then(|f| f.id.clone()) else { return Task::none() };
                self.assigns.push((role.clone(), user.clone(), on));
                self.write(cx, Write::AssignRole { community, user, role, on })
            }
            Msg::BotName(n) => {
                if let Some(p) = self.server_page_mut() {
                    p.bot_name = take_chars(&n, MAX_ROLE_NAME);
                }
                Task::none()
            }
            Msg::BotRole(r) => {
                if let Some(p) = self.server_page_mut() {
                    match p.bot_roles.iter().position(|x| *x == r) {
                        Some(i) => {
                            p.bot_roles.remove(i);
                        }
                        None => p.bot_roles.push(r),
                    }
                }
                Task::none()
            }
            Msg::AddBot => {
                let Some(community) = self.community.clone() else { return Task::none() };
                let Some(p) = self.server_page() else { return Task::none() };
                let name = p.bot_name.trim().to_string();
                if name.is_empty() {
                    return toast(ToastKind::Error, "Give the bot a name");
                }
                let roles = p.bot_roles.clone();
                self.write(cx, Write::CreateBot { community, name, roles })
            }
            Msg::RemoveBot { user, name } => {
                let Some(community) = self.community.clone() else { return Task::none() };
                self.ask("Remove Bot", format!("Remove {name}? It can no longer act in this server."), "Remove", true, Ask::RemoveBot { community, user, name });
                Task::none()
            }
            Msg::RolesHonored(on) => {
                let Some(community) = self.community.clone() else { return Task::none() };
                if let Some(p) = self.server_page_mut() {
                    p.gate_busy = true;
                }
                if on {
                    self.read_gate(cx, Gate::RolesHonored { community })
                } else {
                    self.write(cx, Write::SetRolesHonored { community, on: false, confirmed: Vec::new() })
                }
            }
            Msg::CheckRolesGate => {
                let Some(community) = self.community.clone() else { return Task::none() };
                self.read_gate_status(cx, Gate::RolesHonored { community })
            }
            Msg::GateRead(gate, r) => self.gate_read(cx, gate, r),

            Msg::InviteExpiry(i) => {
                match &mut self.page {
                    Some(Page::Server(p)) => p.invite_expiry = i,
                    Some(Page::Channel(p)) => p.invite_expiry = i,
                    None => {}
                }
                Task::none()
            }
            Msg::NewInvite { full } => {
                let Some(community) = self.community.clone() else { return Task::none() };
                let i = match &self.page {
                    Some(Page::Server(p)) => p.invite_expiry,
                    Some(Page::Channel(p)) => p.invite_expiry,
                    None => 0,
                };
                let expires_ms = rules::INVITE_EXPIRY.get(i).and_then(|(_, ms)| *ms).map(|ms| now_ms() + ms);
                self.write(cx, Write::CreateInvite { community, expires_ms, full })
            }
            Msg::Revoke(id) => {
                let Some(community) = self.community.clone() else { return Task::none() };
                self.revoked.push(id.clone());
                self.write(cx, Write::RevokeInvite { community, id })
            }
            Msg::Copy(text) => Task::batch([iced::clipboard::write(text), toast(ToastKind::Info, "Copied")]),

            Msg::ChannelSection(s) => {
                if let Some(p) = self.channel_page_mut() {
                    p.section = s;
                }
                self.flush(cx)
            }
            Msg::ChName(n) => self.edit_channel(|f| f.set_name(&n)),
            Msg::Slowmode(s) => self.edit_channel(|f| f.slowmode_s = s),
            Msg::Visibility(v) => self.edit_channel(|f| f.visibility = v.to_string()),
            Msg::Bitrate(b) => self.edit_channel(|f| f.bitrate_kbps = b),
            Msg::UserLimit(u) => self.edit_channel(|f| f.user_limit = u.min(rules::MAX_USER_LIMIT)),
            Msg::Relay(r) => self.edit_channel(|f| f.relay = r),
            Msg::ChReset => {
                if let Some(f) = self.channel_page_mut().and_then(|p| p.form.as_mut()) {
                    f.reset();
                }
                Task::none()
            }
            Msg::ChSave => {
                let Some(community) = self.community.clone() else { return Task::none() };
                let Some(p) = self.channel_page() else { return Task::none() };
                let Some(f) = &p.form else { return Task::none() };
                if f.draft.name.trim().is_empty() {
                    return toast(ToastKind::Error, "A channel needs a name");
                }
                let patch = forms::channel_patch(&f.saved, &f.draft);
                let channel = p.channel.clone();
                self.write(cx, Write::UpdateChannel { community, channel, patch })
            }
            Msg::AskDeleteChannel => {
                let Some(community) = self.community.clone() else { return Task::none() };
                let Some(p) = self.channel_page() else { return Task::none() };
                let channel = p.channel.clone();
                let (name, voice) = p.form.as_ref().map_or((String::new(), false), |f| (f.saved.name.clone(), f.saved.voice));
                self.ask(
                    "Delete Channel",
                    format!("Are you sure you want to delete {}{name}? Its messages will be lost for everyone.", if voice { "" } else { "#" }),
                    "Delete Channel",
                    true,
                    Ask::DeleteChannel { community, channel },
                );
                Task::none()
            }
            Msg::AccessPrivate(on) => self.edit_access(|a| a.private = on),
            Msg::AccessRole(r) => self.edit_access(|a| a.toggle_role(&r)),
            Msg::AccessMember(m) => self.edit_access(|a| a.toggle_member(&m)),
            Msg::AccessReset => {
                if let Some(a) = self.channel_page_mut().and_then(|p| p.access.as_mut()) {
                    a.reset();
                }
                Task::none()
            }
            Msg::AccessSave => {
                let Some(community) = self.community.clone() else { return Task::none() };
                let Some(p) = self.channel_page() else { return Task::none() };
                let Some(a) = &p.access else { return Task::none() };
                let w = Write::SetAccess {
                    community,
                    channel: p.channel.clone(),
                    private: a.draft.private,
                    roles: a.draft.engine_roles(),
                    members: a.draft.members.clone(),
                };
                self.write(cx, w)
            }

            Msg::Tab(t) => {
                if let Some(Dialog::Servers(s)) = self.dialogs.last_mut() {
                    s.tab = Some(t);
                }
                Task::none()
            }
            Msg::Me(root, name) => {
                self.me = Some(root);
                if let Some(Dialog::Servers(s)) = self.dialogs.iter_mut().find(|d| matches!(d, Dialog::Servers(_))) {
                    if !s.name_touched {
                        s.name = rules::default_server_name(&name);
                    }
                }
                Task::none()
            }
            Msg::ServerName(n) => {
                if let Some(Dialog::Servers(s)) = self.dialogs.last_mut() {
                    s.name = take_chars(&n, rules::MAX_SERVER_NAME);
                    s.name_touched = true;
                }
                Task::none()
            }
            Msg::InviteText(t) => {
                if let Some(Dialog::Servers(s)) = self.dialogs.last_mut() {
                    s.invite_box = iced::widget::text_editor::Content::with_text(&t);
                    s.invite = t;
                }
                Task::none()
            }
            Msg::InviteEdit(action) => {
                if let Some(Dialog::Servers(s)) = self.dialogs.last_mut() {
                    s.invite_box.perform(action);
                    s.invite = s.invite_box.text();
                }
                Task::none()
            }
            Msg::DoCreateServer => {
                let Some(Dialog::Servers(s)) = self.dialogs.last_mut() else { return Task::none() };
                let name = s.name.trim().to_string();
                if name.is_empty() || s.busy {
                    return Task::none();
                }
                s.busy = true;
                let icon = s.icon.as_ref().map(|p| p.bytes.clone());
                self.write(cx, Write::CreateServer { name, icon })
            }
            Msg::DoJoin => {
                let link = match self.dialogs.last_mut() {
                    Some(Dialog::Servers(s)) if !s.busy && !s.invite.trim().is_empty() => {
                        s.busy = true;
                        s.invite.trim().to_string()
                    }
                    Some(Dialog::Join { link, preview: Some(Ok(_)), busy }) if !*busy => {
                        *busy = true;
                        link.clone()
                    }
                    _ => return Task::none(),
                };
                self.write(cx, Write::Join { link })
            }
            Msg::PreviewRead(link, r) => {
                for d in &mut self.dialogs {
                    if let Dialog::Join { link: l, preview, .. } = d {
                        if *l == link {
                            *preview = Some(r.clone());
                        }
                    }
                }
                match r.ok().and_then(|p| p.icon.clone()) {
                    Some(icon) => self.images.load(cx.engine, ImageKind::Avatar, icon).map(Msg::Image),
                    None => Task::none(),
                }
            }
            Msg::OpenJoined(community) => {
                self.close_dialog(|d| matches!(d, Dialog::Join { .. }));
                Task::done(Msg::Out(Out::OpenServer(community)))
            }
            Msg::NewChName(n) => self.edit_new_channel(|f| f.set_name(&n)),
            Msg::NewChVoice(v) => self.edit_new_channel(|f| f.set_voice(v)),
            Msg::NewChPrivate(p) => self.edit_new_channel(|f| f.private = p && !f.voice),
            Msg::NewChRole(r) => self.edit_new_channel(|f| f.access.toggle_role(&r)),
            Msg::NewChMember(m) => self.edit_new_channel(|f| f.access.toggle_member(&m)),
            Msg::DoCreateChannel => {
                let Some(Dialog::CreateChannel { community, category, form, busy, .. }) = self.dialogs.last_mut() else { return Task::none() };
                let Some(name) = form.ready() else { return Task::none() };
                if *busy {
                    return Task::none();
                }
                *busy = true;
                let private = form.private_text().then(|| (form.access.engine_roles(), form.access.members.clone()));
                let w = Write::CreateChannel { community: community.clone(), name, voice: form.voice, private, category: category.clone() };
                self.write(cx, w)
            }
            Msg::CategoryName(n) => {
                if let Some(Dialog::Category { name, .. }) = self.dialogs.last_mut() {
                    *name = take_chars(&n, MAX_CATEGORY_NAME);
                }
                Task::none()
            }
            Msg::DoCategory => {
                let Some(Dialog::Category { community, category, name }) = self.dialogs.last() else { return Task::none() };
                let name = name.trim().to_string();
                if name.is_empty() {
                    return Task::none();
                }
                let op = match category {
                    Some(c) => LayoutOp::Rename { category: c.clone(), name },
                    None => LayoutOp::Add { name },
                };
                let community = community.clone();
                self.dialogs.pop();
                self.step(Msg::Layout(community, op), cx)
            }
            Msg::DismissDialog => {
                self.dialogs.pop();
                Task::none()
            }
            Msg::CancelConfirm => {
                self.confirm = None;
                if let Some(p) = self.server_page_mut() {
                    p.gate_busy = false;
                }
                Task::none()
            }
            Msg::Confirmed(ask) => {
                self.confirm = None;
                self.confirmed(cx, ask)
            }

            Msg::View(c, g, v) => {
                if self.community.as_deref() != Some(c.as_str()) || !self.view.finish(g, v) {
                    return Task::none();
                }
                if !self.view.needs_fetch() {
                    if self.layout.as_ref().is_some_and(|(_, settled)| *settled) {
                        self.layout = None;
                    }
                    self.moderated.landed();
                }
                let sync = self.sync_forms();
                let images = self.load_images(cx);
                let queued: Vec<LayoutOp> = std::mem::take(&mut self.queued);
                let mut tasks = vec![sync, images];
                for op in queued {
                    tasks.push(self.apply_layout(cx, op));
                }
                Task::batch(tasks)
            }
            Msg::Roles(c, g, v) => {
                if self.community.as_deref() == Some(c.as_str()) && self.roles.finish(g, v) && !self.roles.needs_fetch() {
                    self.assigns.landed();
                    self.deleted_roles.landed();
                }
                Task::none()
            }
            Msg::Invites(c, g, v) => {
                if self.community.as_deref() == Some(c.as_str()) && self.invites.finish(g, v) && !self.invites.needs_fetch() {
                    self.revoked.landed();
                }
                Task::none()
            }
            Msg::Access(ch, g, v) => {
                if self.access_channel().as_deref() == Some(ch.as_str()) && self.access.finish(g, v.clone()) {
                    if let Some(p) = self.channel_page_mut() {
                        let saved = Access::of(&v);
                        match p.access.as_mut() {
                            Some(f) => {
                                f.follow(saved);
                            }
                            None => p.access = Some(Follow::new(saved)),
                        }
                        p.access_error = None;
                    }
                }
                Task::none()
            }
            Msg::ReadFailed(key, g, e) => {
                tracing::debug!(?key, error = %e, "server area read failed");
                match key {
                    ReadKey::View => self.view.fail(g),
                    ReadKey::Roles => self.roles.fail(g),
                    ReadKey::Invites => self.invites.fail(g),
                    ReadKey::Access => {
                        self.access.fail(g);
                        if let Some(p) = self.channel_page_mut() {
                            p.access_error = Some(e);
                        }
                    }
                }
                Task::none()
            }
            Msg::Image(loaded) => {
                self.images.on_loaded(loaded);
                Task::none()
            }
            Msg::Wrote(w, r) => self.wrote(cx, *w, r),
            Msg::Out(_out) => {
                // The app handles these before they reach the area; tests keep them to look at.
                #[cfg(test)]
                self.outs.push(_out);
                Task::none()
            }
        }
    }

    fn open_settings(&mut self, cx: &Cx, community: &str, section: Section) -> Task<Msg> {
        self.focus(community);
        self.page = Some(Page::Server(Box::new(ServerPage::new(section))));
        let sync = self.sync_forms();
        let read = if section == Section::Privacy { self.read_member_only(cx) } else { Task::none() };
        Task::batch([sync, read, self.read_me(cx), self.flush(cx)])
    }

    /// Escape or the close button: unsaved profile changes shake the bar; unsaved channel changes ask first.
    fn close_page(&mut self) -> Task<Msg> {
        match &mut self.page {
            Some(Page::Server(p)) if p.dirty() => {
                p.shake += 1;
            }
            Some(Page::Channel(p)) if p.form.as_ref().is_some_and(Follow::dirty) => {
                self.ask("Please confirm", "Discard your unsaved channel changes?".into(), "Discard", false, Ask::DiscardChannel);
            }
            _ => self.page = None,
        }
        Task::none()
    }

    fn read_me(&self, cx: &Cx) -> Task<Msg> {
        let engine = cx.engine.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let me = engine.me();
                    (me.root_id, me.display_name)
                })
                .await
                .unwrap_or_default()
            },
            |(root, name)| Msg::Me(root, name),
        )
    }

    /// My root id, once read.
    pub fn me(&self) -> Option<&str> {
        self.me.as_deref()
    }

    /// "in <category>" or "in <server>" under Create Channel's title.
    fn place_name(&self, category: Option<&str>) -> String {
        let cat = category.and_then(|c| {
            channel_layout::categories_of(&self.layout()).into_iter().find(|k| k.id == c).map(|k| k.name.clone())
        });
        cat.or_else(|| self.view_data().map(|v| v.name.clone())).map_or_else(String::new, |w| format!("in {w}"))
    }

    /// Brings the forms in line with the view that just landed: a form follows its saved values; a page the person
    /// may no longer open closes.
    fn sync_forms(&mut self) -> Task<Msg> {
        let Some(view) = self.view.value().cloned() else { return Task::none() };
        let manage = moderation::may_manage(&view.my_role);
        let mut out = Task::none();
        let mut close = false;
        match &mut self.page {
            Some(Page::Server(p)) => {
                if !manage {
                    close = true;
                    out = toast(ToastKind::Error, "Only the owner and admins can open Server Settings");
                } else {
                    let saved = Profile::of(&view);
                    let reset = match p.profile.as_mut() {
                        Some(f) => f.follow(saved),
                        None => {
                            p.profile = Some(Follow::new(saved));
                            true
                        }
                    };
                    if reset {
                        let text = p.profile.as_ref().map_or_else(String::new, |f| f.draft.description.clone());
                        p.description = text_editor::Content::with_text(&text);
                    }
                }
            }
            Some(Page::Channel(p)) => match view.channels.iter().find(|c| c.id == p.channel) {
                Some(ch) if manage => {
                    let saved = forms::Channel::of(ch);
                    match p.form.as_mut() {
                        Some(f) => {
                            f.follow(saved);
                        }
                        None => p.form = Some(Follow::new(saved)),
                    }
                }
                // The channel was deleted, or the role lost.
                _ => close = true,
            },
            None => {}
        }
        if close {
            self.page = None;
        }
        // Create Channel names its place once the view is known.
        let places: Vec<(usize, Option<String>)> = self
            .dialogs
            .iter()
            .enumerate()
            .filter_map(|(i, d)| match d {
                Dialog::CreateChannel { category, place, .. } if place.is_empty() => Some((i, category.clone())),
                _ => None,
            })
            .collect();
        for (i, category) in places {
            let name = self.place_name(category.as_deref());
            if let Some(Dialog::CreateChannel { place, .. }) = self.dialogs.get_mut(i) {
                *place = name;
            }
        }
        out
    }

    fn load_images(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(v) = self.view.value().cloned() else { return Task::none() };
        let mut tasks = Vec::new();
        if let Some(icon) = &v.icon {
            tasks.push(self.images.load(cx.engine, ImageKind::Avatar, icon).map(Msg::Image));
        }
        if let Some(banner) = &v.banner {
            tasks.push(self.images.load(cx.engine, ImageKind::Picture, banner).map(Msg::Image));
        }
        Task::batch(tasks)
    }

    fn edit_profile(&mut self, f: impl FnOnce(&mut Profile)) -> Task<Msg> {
        if let Some(form) = self.server_page_mut().and_then(|p| p.profile.as_mut()) {
            f(&mut form.draft);
        }
        Task::none()
    }

    fn edit_role(&mut self, f: impl FnOnce(&mut RoleForm, &Editor)) -> Task<Msg> {
        let editor = self.editor();
        if let Some(form) = self.server_page_mut().and_then(|p| p.role.as_mut()) {
            f(form, &editor);
        }
        Task::none()
    }

    fn edit_channel(&mut self, f: impl FnOnce(&mut forms::Channel)) -> Task<Msg> {
        if let Some(form) = self.channel_page_mut().and_then(|p| p.form.as_mut()) {
            f(&mut form.draft);
        }
        Task::none()
    }

    fn edit_access(&mut self, f: impl FnOnce(&mut Access)) -> Task<Msg> {
        if let Some(form) = self.channel_page_mut().and_then(|p| p.access.as_mut()) {
            f(&mut form.draft);
        }
        Task::none()
    }

    fn edit_new_channel(&mut self, f: impl FnOnce(&mut NewChannel)) -> Task<Msg> {
        if let Some(Dialog::CreateChannel { form, .. }) = self.dialogs.last_mut() {
            f(form);
        }
        Task::none()
    }

    fn save_profile(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(community) = self.community.clone() else { return Task::none() };
        let Some(p) = self.server_page_mut() else { return Task::none() };
        let Some(f) = &p.profile else { return Task::none() };
        if p.saving {
            return Task::none();
        }
        let changes = forms::profile_changes(&f.saved, &f.draft);
        if let Some(problem) = forms::profile_problem(&changes, &f.draft) {
            return toast(ToastKind::Error, problem);
        }
        if changes.is_empty() {
            return Task::none();
        }
        p.saving = true;
        self.write(cx, Write::SaveProfile { community, changes })
    }

    fn save_role(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(community) = self.community.clone() else { return Task::none() };
        let Some(form) = self.server_page_mut().and_then(|p| p.role.as_mut()) else { return Task::none() };
        if let Some(problem) = form.draft.problem() {
            return toast(ToastKind::Error, problem);
        }
        if form.busy {
            return Task::none();
        }
        form.busy = true;
        let draft = RoleDraft { name: form.draft.name.trim().to_string(), ..form.draft.clone() };
        let w = match &form.id {
            Some(role) => Write::UpdateRole { community, role: role.clone(), draft },
            None => Write::CreateRole { community, draft },
        };
        self.write(cx, w)
    }

    fn moderate(&mut self, cx: &Cx, community: String, user: String, action: Action) -> Task<Msg> {
        self.moderated.push((user.clone(), action));
        self.write(cx, Write::Moderate { community, user, action })
    }

    /// Applies a layout change at once, then publishes it.
    fn apply_layout(&mut self, cx: &Cx, op: LayoutOp) -> Task<Msg> {
        let Some(community) = self.community.clone() else { return Task::none() };
        let can = self.view_data().is_some_and(|v| v.can_manage_channels);
        if !can {
            return toast(ToastKind::Error, "Only the owner and admins can arrange channels");
        }
        let now = self.layout();
        let next = match op {
            LayoutOp::StepChannel { channel, up } => channel_layout::step_channel(&now, &channel, up),
            LayoutOp::StepCategory { category, up } => channel_layout::step_category(&now, &category, up),
            LayoutOp::MoveTo { channel, category } => {
                let end = match &category {
                    Some(c) => channel_layout::categories_of(&now).into_iter().find(|k| k.id == *c).map_or(0, |k| k.channels.len()),
                    None => now.len(),
                };
                Some(channel_layout::move_channel(&now, &channel, category.as_deref(), end))
            }
            LayoutOp::Add { name } => {
                if channel_layout::categories_of(&now).len() >= MAX_CATEGORIES {
                    return toast(ToastKind::Error, format!("A server has at most {MAX_CATEGORIES} categories"));
                }
                self.next_category += 1;
                Some(channel_layout::add_category(&now, &name, self.next_category))
            }
            LayoutOp::Rename { category, name } => Some(channel_layout::rename_category(&now, &category, &name)),
            LayoutOp::Delete { category } => Some(channel_layout::delete_category(&now, &category)),
        };
        let Some(entries) = next.filter(|n| *n != now) else { return Task::none() };
        self.layout = Some((entries.clone(), false));
        self.write(cx, Write::SetLayout { community, entries })
    }

    fn read_member_only(&mut self, cx: &Cx) -> Task<Msg> {
        let Some(c) = self.community.as_deref().and_then(|c| c.parse::<CommunityId>().ok()) else { return Task::none() };
        let engine = cx.engine.clone();
        Task::perform(async move { engine.member_only_status(c).await.map(Arc::new).map_err(|e| e.to_string()) }, Msg::MemberOnlyRead)
    }

    /// Asks the member devices whether they can follow `gate`, then confirms or goes ahead.
    fn read_gate(&mut self, cx: &Cx, gate: Gate) -> Task<Msg> {
        self.read_gate_status(cx, gate)
    }

    fn read_gate_status(&mut self, cx: &Cx, gate: Gate) -> Task<Msg> {
        let community = match &gate {
            Gate::RolesHonored { community } | Gate::MemberOnly { community } | Gate::History { community, .. } => community.clone(),
        };
        let Ok(c) = community.parse::<CommunityId>() else { return Task::none() };
        let engine = cx.engine.clone();
        let roles = matches!(gate, Gate::RolesHonored { .. });
        Task::perform(
            async move {
                if roles {
                    let s = engine.custom_role_perms_status(c).await;
                    Ok((devices_of(&s.offline), devices_of(&s.outdated)))
                } else {
                    engine.member_only_status(c).await.map(|s| (devices_of(&s.offline), devices_of(&s.outdated))).map_err(|e| e.to_string())
                }
            },
            move |r| Msg::GateRead(gate.clone(), r),
        )
    }

    fn gate_read(&mut self, cx: &Cx, gate: Gate, r: Result<(Vec<GateDevice>, Vec<GateDevice>), String>) -> Task<Msg> {
        let (offline, outdated) = match r {
            Ok(lists) => lists,
            Err(e) => {
                if let Some(p) = self.server_page_mut() {
                    p.gate_busy = false;
                }
                return toast(ToastKind::Error, e);
            }
        };
        let honored = self.roles_data().is_some_and(|r| r.honored);
        if let (Gate::RolesHonored { .. }, Some(p)) = (&gate, self.server_page_mut()) {
            p.roles_gate = Some((offline.clone(), outdated.clone()));
        }
        // A "Check again" with the switch off and nothing to turn on only refreshes the list.
        let checking = matches!(gate, Gate::RolesHonored { .. }) && self.server_page().is_some_and(|p| !p.gate_busy);
        if checking || (honored && matches!(gate, Gate::RolesHonored { .. })) {
            return Task::none();
        }
        let (title, ok, seen) = match &gate {
            Gate::RolesHonored { .. } => ("Let custom roles grant these permissions?", "Turn on", role_rules::ROLES_SEEN),
            Gate::MemberOnly { .. } => ("Hide server details from non-members?", "Turn on", role_rules::MEMBER_ONLY_SEEN),
            Gate::History { .. } => ("Change who can read past messages?", "Change it", role_rules::HISTORY_SEEN),
        };
        match role_rules::gate_confirm(&offline, &outdated, seen) {
            None => self.gate_go(cx, gate, Vec::new()),
            Some((body, danger)) => {
                let devices = offline.iter().chain(&outdated).map(|d| d.device.clone()).collect();
                self.ask(title, body, ok, danger, Ask::Gate(gate, devices));
                Task::none()
            }
        }
    }

    fn gate_go(&mut self, cx: &Cx, gate: Gate, confirmed: Vec<String>) -> Task<Msg> {
        let w = match gate {
            Gate::RolesHonored { community } => Write::SetRolesHonored { community, on: true, confirmed },
            Gate::MemberOnly { community } => Write::SetMemberOnly { community, on: true, confirmed },
            Gate::History { community, all } => Write::SetHistory { community, all, confirmed },
        };
        self.write(cx, w)
    }

    fn confirmed(&mut self, cx: &Cx, ask: Ask) -> Task<Msg> {
        match ask {
            Ask::DiscardChannel => {
                self.page = None;
                Task::none()
            }
            Ask::DeleteChannel { community, channel } => self.write(cx, Write::DeleteChannel { community, channel }),
            Ask::DeleteCategory { community, category } => self.step(Msg::Layout(community, LayoutOp::Delete { category }), cx),
            Ask::Leave { community } => self.write(cx, Write::Leave { community }),
            Ask::Moderate { community, user, action } => self.moderate(cx, community, user, action),
            Ask::DeleteRole { community, role } => {
                self.deleted_roles.push(role.clone());
                if let Some(p) = self.server_page_mut() {
                    p.role = None;
                }
                self.write(cx, Write::DeleteRole { community, role })
            }
            Ask::RemoveBot { community, user, name } => self.write(cx, Write::RemoveBot { community, user, name }),
            Ask::Gate(gate, devices) => self.gate_go(cx, gate, devices),
        }
    }

    /// A write finished: settle or roll back what showed early, and do what follows.
    fn wrote(&mut self, cx: &Cx, w: Write, r: Result<Done, String>) -> Task<Msg> {
        let about_open = w.community().is_some_and(|c| self.community.as_deref() == Some(c));
        let done = match r {
            Ok(done) => done,
            Err(e) => {
                self.roll_back(&w, &e);
                return toast(ToastKind::Error, format!("{}: {e}", w.failure()));
            }
        };
        let mut tasks = Vec::new();
        match (&w, done) {
            (Write::CreateServer { .. } | Write::Join { .. }, Done::Server(summary)) => {
                self.close_dialog(|d| matches!(d, Dialog::Servers(_) | Dialog::Join { .. }));
                tasks.push(Task::done(Msg::Out(Out::OpenServer(summary.id))));
            }
            (Write::Leave { community }, _) => {
                if about_open {
                    self.page = None;
                    self.dialogs.clear();
                }
                tasks.push(Task::done(Msg::Out(Out::Left(community.clone()))));
            }
            (Write::SaveProfile { .. }, _) => {
                if let Some(p) = self.server_page_mut() {
                    p.saving = false;
                    p.shake = 0;
                }
                tasks.push(toast(ToastKind::Info, "Server profile saved"));
            }
            (Write::SetIcon { .. }, _) => {
                if let Some(p) = self.server_page_mut() {
                    p.icon_busy = false;
                }
            }
            (Write::CreateChannel { community, voice, .. }, Done::Channel(info)) => {
                self.close_dialog(|d| matches!(d, Dialog::CreateChannel { .. }));
                if !voice {
                    tasks.push(Task::done(Msg::Out(Out::OpenChannel { community: community.clone(), channel: info.id })));
                }
            }
            (Write::UpdateChannel { .. }, _) => tasks.push(toast(ToastKind::Info, "Channel saved")),
            (Write::DeleteChannel { channel, .. }, _) => {
                if self.channel_page().is_some_and(|p| p.channel == *channel) {
                    self.page = None;
                }
            }
            (Write::SetAccess { .. }, _) => {
                if let Some(a) = self.channel_page_mut().and_then(|p| p.access.as_mut()) {
                    a.saved = a.draft.clone();
                }
                tasks.push(toast(ToastKind::Info, "Channel access saved"));
            }
            (Write::SetLayout { .. }, _) => {
                if let Some((_, settled)) = self.layout.as_mut() {
                    *settled = true;
                }
            }
            (Write::CreateRole { .. } | Write::UpdateRole { .. }, done) => {
                if let Some(f) = self.server_page_mut().and_then(|p| p.role.as_mut()) {
                    f.busy = false;
                    if let Done::Role(id) = done {
                        f.id = Some(id);
                    }
                }
                tasks.push(toast(ToastKind::Info, "Role saved"));
            }
            (Write::DeleteRole { role, .. }, _) => self.deleted_roles.settle(role),
            (Write::AssignRole { user, role, on, .. }, _) => self.assigns.settle(&(role.clone(), user.clone(), *on)),
            (Write::CreateBot { .. }, Done::Bot(token)) => {
                if let Some(p) = self.server_page_mut() {
                    p.bot_name.clear();
                    p.bot_roles.clear();
                }
                self.dialogs.push(Dialog::Token(token.token));
            }
            (Write::SetRolesHonored { .. }, _) => {
                if let Some(p) = self.server_page_mut() {
                    p.gate_busy = false;
                    p.roles_gate = None;
                }
            }
            (Write::SetMemberOnly { .. } | Write::SetHistory { .. }, _) => {
                if let Some(p) = self.server_page_mut() {
                    p.gate_busy = false;
                }
                tasks.push(self.read_member_only(cx));
            }
            (Write::Moderate { user, action, .. }, _) => self.moderated.settle(&(user.clone(), *action)),
            (Write::CreateInvite { community, full, .. }, Done::Link(link)) => {
                let mut shown = false;
                for d in &mut self.dialogs {
                    if let Dialog::Invite { community: c, link: l @ None, qr } = d {
                        if c == community && !*full {
                            qr.set(&link);
                            *l = Some(Ok(link.clone()));
                            shown = true;
                        }
                    }
                }
                if !shown {
                    tasks.push(iced::clipboard::write(link));
                    tasks.push(toast(ToastKind::Info, if *full { "Full invite link copied" } else { "Invite link copied" }));
                }
            }
            (Write::RevokeInvite { id, .. }, _) => self.revoked.settle(id),
            _ => {}
        }
        if about_open {
            self.invalidate();
            tasks.push(self.flush(cx));
        }
        Task::batch(tasks)
    }

    fn roll_back(&mut self, w: &Write, error: &str) {
        match w {
            Write::CreateServer { .. } | Write::Join { .. } => {
                for d in &mut self.dialogs {
                    match d {
                        Dialog::Servers(s) => s.busy = false,
                        Dialog::Join { busy, .. } => *busy = false,
                        _ => {}
                    }
                }
            }
            Write::SaveProfile { .. } => {
                if let Some(p) = self.server_page_mut() {
                    p.saving = false;
                }
            }
            Write::SetIcon { .. } => {
                if let Some(p) = self.server_page_mut() {
                    p.icon_busy = false;
                }
            }
            Write::CreateChannel { .. } => {
                for d in &mut self.dialogs {
                    if let Dialog::CreateChannel { busy, .. } = d {
                        *busy = false;
                    }
                }
            }
            Write::SetLayout { .. } => self.layout = None,
            Write::CreateRole { .. } | Write::UpdateRole { .. } => {
                if let Some(f) = self.server_page_mut().and_then(|p| p.role.as_mut()) {
                    f.busy = false;
                }
            }
            Write::DeleteRole { role, .. } => self.deleted_roles.drop_item(role),
            Write::AssignRole { user, role, on, .. } => self.assigns.drop_item(&(role.clone(), user.clone(), *on)),
            Write::SetRolesHonored { .. } | Write::SetMemberOnly { .. } | Write::SetHistory { .. } => {
                if let Some(p) = self.server_page_mut() {
                    p.gate_busy = false;
                }
            }
            Write::Moderate { user, action, .. } => self.moderated.drop_item(&(user.clone(), *action)),
            Write::RevokeInvite { id, .. } => self.revoked.drop_item(id),
            Write::CreateInvite { community, .. } => {
                for d in &mut self.dialogs {
                    if let Dialog::Invite { community: c, link: l @ None, .. } = d {
                        if c == community {
                            *l = Some(Err(error.to_string()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
