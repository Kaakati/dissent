//! User Settings: the full-window page with its searchable section list (`components/settings/settings-page.tsx` and
//! every page beside it), on the area contract in `areas/mod.rs`. The app opens it with [`Msg::Open`] and wires it as
//! `areas/settings/WIRING.md` says.
//!
//! Settings persist where the Tauri app kept them: the engine's own stores (profile, privacy, devices, guardians,
//! inboxes, size limits, downloads), `dissent-app`'s files (`shell.json`, `audio.json`, `network.json`,
//! `website-handle.json`, `update-check.json`), and, for what the web UI kept in `localStorage`, the sealed
//! `ui-prefs.bin` ([`prefs`]).
//!
//! What the area cannot do itself leaves it as [`Msg::Out`]: closing the page, toasts, theme and zoom changes, the
//! push-to-talk key's OS registration, an engine that was restarted, update checks and links. Start at login is the
//! one OS call made from here, through the [`Hooks`] the app passes in, so tests never touch the real sign-in entry.

pub mod account;
pub mod devices;
pub mod network;
pub mod pages;
pub mod parts;
pub mod prefs;
pub mod privacy;
pub mod voice;
mod view;

#[cfg(test)]
mod tests;

use dissent_app::shell_settings::{ShellSettingsInput, ShellView};
use dissent_app::updates::UpdateInfo;
use dissent_app::voice_settings::VoiceSettings;
use dissent_core::{Engine, EngineEvent};
use dissent_ui_model::ui_prefs::UiPrefs;
use iced::{Subscription, Task};

use super::Cx;
use crate::ui::icons::Icon;
use crate::ui::organisms::menu::{Menu, MenuMsg, Outcome};
use crate::ui::organisms::Confirm;

/// A section of Settings, in the web UI's order. Keybinds is the native app's own: the shortcut list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Account,
    Recovery,
    Devices,
    Privacy,
    Inbox,
    Appearance,
    Notifications,
    Voice,
    Keybinds,
    Downloads,
    Network,
    Updates,
    About,
}

impl Page {
    pub const ALL: [Page; 13] = [
        Page::Account,
        Page::Recovery,
        Page::Devices,
        Page::Privacy,
        Page::Inbox,
        Page::Appearance,
        Page::Notifications,
        Page::Voice,
        Page::Keybinds,
        Page::Downloads,
        Page::Network,
        Page::Updates,
        Page::About,
    ];

    /// The nav row's label and the page's title.
    pub fn label(self) -> &'static str {
        match self {
            Page::Account => "My identity",
            Page::Recovery => "Recovery",
            Page::Devices => "Devices",
            Page::Privacy => "Contacts & privacy",
            Page::Inbox => "Offline delivery",
            Page::Appearance => "Appearance",
            Page::Notifications => "Notifications & sounds",
            Page::Voice => "Voice",
            Page::Keybinds => "Keybinds",
            Page::Downloads => "Downloads",
            Page::Network => "Network",
            Page::Updates => "Updates",
            Page::About => "About",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Page::Account => Icon::User,
            Page::Recovery => Icon::KeyRound,
            Page::Devices => Icon::Server,
            Page::Privacy => Icon::ShieldCheck,
            Page::Inbox => Icon::Inbox,
            Page::Appearance => Icon::Palette,
            Page::Notifications => Icon::Volume2,
            Page::Voice => Icon::Mic,
            Page::Keybinds => Icon::Settings2,
            Page::Downloads => Icon::FolderDown,
            Page::Network => Icon::Wifi,
            Page::Updates => Icon::Download,
            Page::About => Icon::Info,
        }
    }
}

/// The nav rows that match a search: by label, case ignored.
pub fn matching(query: &str) -> Vec<Page> {
    let q = query.trim().to_lowercase();
    Page::ALL.into_iter().filter(|p| p.label().to_lowercase().contains(&q)).collect()
}

/// The OS calls the area may make, given by the app. The defaults touch nothing, for tests.
#[derive(Clone, Copy, Debug)]
pub struct Hooks {
    /// Registers or removes the sign-in entry (`os::autostart::set_start_at_login`).
    pub set_start_at_login: fn(bool) -> dissent_app::Result<()>,
    /// The Voice page opens the real microphone and lists the real devices. Off in tests.
    pub audio: bool,
}

fn no_login(_: bool) -> dissent_app::Result<()> {
    Ok(())
}

impl Default for Hooks {
    fn default() -> Self {
        Self { set_start_at_login: no_login, audio: false }
    }
}

/// What the area asks the app to do.
#[derive(Clone)]
pub enum Out {
    /// The page closed (Esc or the close button): give the window back.
    Closed,
    /// A short confirmation for the toaster.
    Toast(String),
    /// A failure for the toaster, shown as an error.
    Error(String),
    /// The shell settings changed: sync the tray's mute check and the chat's emoticon conversion.
    ShellChanged(ShellView),
    /// The UI preferences loaded or changed: apply the look (`Kit::set_mode`), the font scale (the window's scale
    /// factor), the density and the sounds.
    PrefsChanged(UiPrefs),
    /// Push to talk's key moves: register `settings.ptt_binding()` with the OS first (`PushToTalk::bind`), then save
    /// with `voice_settings::set_voice_settings`, and answer with [`Msg::VoiceSaved`].
    PushToTalk(VoiceSettings),
    /// The engine was restarted (identity import, device link, network settings): run the app on this one.
    Restarted(Engine),
    /// Our profile changed (name, banner, theme, decoration): the store's `me` needs a read.
    MeChanged,
    /// Check for an update now (the updater, phase 5); answer with [`Msg::UpdateChecked`].
    CheckForUpdates,
    /// Show the update dialog for this release (install is phase 5).
    ViewUpdate(UpdateInfo),
    /// Open an https link through the app's external-link confirm.
    OpenLink(String),
    /// Open the recovery dialog that recovers a lost account (4.17).
    RecoverAccount,
    /// Open a friend's recovery link in the recovery dialogs (4.17).
    OpenRecoveryLink(String),
}

impl std::fmt::Debug for Out {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Out::Closed => f.write_str("Closed"),
            Out::Toast(t) => f.debug_tuple("Toast").field(t).finish(),
            Out::Error(t) => f.debug_tuple("Error").field(t).finish(),
            Out::ShellChanged(v) => f.debug_tuple("ShellChanged").field(v).finish(),
            Out::PrefsChanged(p) => f.debug_tuple("PrefsChanged").field(p).finish(),
            Out::PushToTalk(s) => f.debug_tuple("PushToTalk").field(&s.ptt_key).finish(),
            Out::Restarted(_) => f.write_str("Restarted"),
            Out::MeChanged => f.write_str("MeChanged"),
            Out::CheckForUpdates => f.write_str("CheckForUpdates"),
            Out::ViewUpdate(u) => f.debug_tuple("ViewUpdate").field(&u.version).finish(),
            Out::OpenLink(l) => f.debug_tuple("OpenLink").field(l).finish(),
            Out::RecoverAccount => f.write_str("RecoverAccount"),
            Out::OpenRecoveryLink(l) => f.debug_tuple("OpenRecoveryLink").field(l).finish(),
        }
    }
}

/// An engine started again by a page (identity import, device link, network settings), carried in a message.
#[derive(Clone)]
pub struct Fresh(pub Engine);

impl std::fmt::Debug for Fresh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Engine")
    }
}

/// A change to one of the shell settings (`shell.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellEdit {
    KeepRunning(bool),
    StartAtLogin(bool),
    /// Desktop notifications on (`false` mutes them).
    Notifications(bool),
    ConvertEmoticons(bool),
    /// Remove identifying details from photos by default.
    StripPhotos(bool),
    DnsFallback(bool),
}

/// The input that applies `edit` to `view`.
pub fn shell_input(view: &ShellView, edit: ShellEdit) -> ShellSettingsInput {
    let mut input = ShellSettingsInput {
        keep_running: view.keep_running,
        start_at_login: view.start_at_login,
        notifications_muted: view.notifications_muted,
        ..ShellSettingsInput::default()
    };
    match edit {
        ShellEdit::KeepRunning(on) => input.keep_running = on,
        ShellEdit::StartAtLogin(on) => input.start_at_login = on,
        ShellEdit::Notifications(on) => input.notifications_muted = !on,
        ShellEdit::ConvertEmoticons(on) => input.emoticons_as_text = Some(!on),
        ShellEdit::StripPhotos(on) => input.keep_photo_metadata = Some(!on),
        ShellEdit::DnsFallback(on) => input.dns_public_fallback = Some(on),
    }
    input
}

/// `view` as it reads once `edit` is applied: the optimistic copy the page shows while the change saves.
pub fn shell_after(view: &ShellView, edit: ShellEdit) -> ShellView {
    let mut v = *view;
    match edit {
        ShellEdit::KeepRunning(on) => v.keep_running = on,
        ShellEdit::StartAtLogin(on) => v.start_at_login = on,
        ShellEdit::Notifications(on) => v.notifications_muted = !on,
        ShellEdit::ConvertEmoticons(on) => v.emoticons_as_text = !on,
        ShellEdit::StripPhotos(on) => v.keep_photo_metadata = !on,
        ShellEdit::DnsFallback(on) => v.dns_public_fallback = on,
    }
    v
}

/// A question asked before an action.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    ShowPhrase,
    ImportPhrase(String),
    RemoveHandle,
    HideIp(Box<dissent_app::network::NetworkSettings>),
    ClearAvatar,
    CheckUpdates,
}

/// Which select (dropdown) is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    Input,
    Output,
    Noise,
    Echo,
    UploadUnit,
    DownloadUnit,
    HostServer,
}

/// What a select's row picks.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Input(Option<String>),
    Output(Option<String>),
    Noise(dissent_app::voice_settings::NoiseMode),
    Echo(dissent_app::voice_settings::EchoEngineChoice),
    UploadUnit(dissent_ui_model::format::SizeUnit),
    DownloadUnit(dissent_ui_model::format::SizeUnit),
    HostServer(String),
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Open Settings at a page (the last one, or My identity, for `None`). The app sends it for Ctrl+, and the user
    /// bar's button; see WIRING.md.
    Open(Option<Page>),
    /// Close it, as Esc and the close button do.
    Close,
    Nav(Page),
    Search(String),
    Escape,
    /// The app's boot: load the UI preferences and report them, so the look and the scale apply before Settings is
    /// ever opened.
    Boot,
    PrefsLoaded(UiPrefs),
    SetPrefs(UiPrefs),
    PrefsSaved(Result<(), String>),
    Shell(ShellEdit),
    ShellApplied(ShellView, Result<ShellView, String>),
    ShellLoaded(ShellView),

    OpenSelect(Select),
    Menu(MenuMsg),
    Ask(Ask),
    Confirmed(Ask),
    Dismiss,
    Disclaimer(bool),

    Account(account::Msg),
    Privacy(privacy::Msg),
    Devices(devices::Msg),
    Recovery(pages::RecoveryMsg),
    Inbox(pages::InboxMsg),
    Voice(voice::Msg),
    Downloads(pages::DownloadsMsg),
    Network(network::Msg),
    Updates(pages::UpdatesMsg),

    /// The app saved the push-to-talk change ([`Out::PushToTalk`]): the saved settings, or why not.
    VoiceSaved(Result<VoiceSettings, String>),
    /// The app's update check finished ([`Out::CheckForUpdates`]): a newer release, none, or why it could not.
    UpdateChecked(Result<Option<UpdateInfo>, String>),
    /// A `dissent://link/` code arrived: open Devices with it in the code box (4.22).
    DeviceLink(String),
    Out(Out),
}

pub struct State {
    page: Option<Page>,
    last: Page,
    query: String,
    hooks: Hooks,
    prefs: UiPrefs,
    shell: Option<ShellView>,
    confirm: Option<Confirm<Ask>>,
    select: Option<(Select, Menu<Pick>)>,
    disclaimer: bool,
    pub(crate) account: account::State,
    pub(crate) privacy: privacy::State,
    pub(crate) devices: devices::State,
    pub(crate) recovery: pages::Recovery,
    pub(crate) inbox: pages::Inbox,
    pub(crate) voice: voice::State,
    pub(crate) downloads: pages::Downloads,
    pub(crate) network: network::State,
    pub(crate) updates: pages::Updates,
}

impl Default for State {
    fn default() -> Self {
        Self::new(Hooks::default())
    }
}

/// Runs `f` on the blocking pool and maps its result to a message.
pub(crate) fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
    done: impl FnOnce(Result<T, String>) -> Msg + Send + 'static,
) -> Task<Msg> {
    Task::perform(async move { tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string()).and_then(|r| r) }, done)
}

pub(crate) fn out(o: Out) -> Task<Msg> {
    Task::done(Msg::Out(o))
}

pub(crate) fn toast(text: impl Into<String>) -> Task<Msg> {
    out(Out::Toast(text.into()))
}

pub(crate) fn fail(text: impl Into<String>) -> Task<Msg> {
    out(Out::Error(text.into()))
}

/// The error text of any displayable error.
pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl State {
    pub fn new(hooks: Hooks) -> Self {
        Self {
            page: None,
            last: Page::Account,
            query: String::new(),
            hooks,
            prefs: UiPrefs::default(),
            shell: None,
            confirm: None,
            select: None,
            disclaimer: false,
            account: account::State::default(),
            privacy: privacy::State::default(),
            devices: devices::State::default(),
            recovery: pages::Recovery::default(),
            inbox: pages::Inbox::default(),
            voice: voice::State::default(),
            downloads: pages::Downloads::default(),
            network: network::State::default(),
            updates: pages::Updates::default(),
        }
    }

    /// The open page, or `None` while Settings is closed.
    pub fn page(&self) -> Option<Page> {
        self.page
    }

    pub fn is_open(&self) -> bool {
        self.page.is_some()
    }

    pub fn prefs(&self) -> &UiPrefs {
        &self.prefs
    }

    pub fn shell(&self) -> Option<&ShellView> {
        self.shell.as_ref()
    }

    pub fn confirm(&self) -> Option<&Confirm<Ask>> {
        self.confirm.as_ref()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn hooks(&self) -> Hooks {
        self.hooks
    }

    /// Marks what an engine event makes stale on the open page. Returns true when the area wants a flush.
    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        let Some(page) = self.page else { return false };
        match (page, event) {
            (Page::Account, EngineEvent::AvatarChanged { .. }) => {
                self.account.me.invalidate();
                true
            }
            (Page::Recovery | Page::Inbox, EngineEvent::ContactsChanged) => {
                self.recovery.stale = true;
                self.inbox.stale = true;
                true
            }
            (Page::Inbox, EngineEvent::InboxHostChanged { .. }) => {
                self.inbox.stale = true;
                true
            }
            (Page::Recovery, EngineEvent::RecoveryChanged) => {
                self.recovery.stale = true;
                true
            }
            (Page::Downloads, EngineEvent::TransfersChanged) => {
                self.downloads.stale = true;
                true
            }
            _ => false,
        }
    }

    /// Reads what is stale on the open page.
    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        match self.page {
            Some(Page::Account) => self.account.flush(cx),
            Some(Page::Recovery) if self.recovery.stale => self.recovery.load(cx),
            Some(Page::Inbox) if self.inbox.stale => self.inbox.load(cx),
            Some(Page::Downloads) if self.downloads.stale => self.downloads.load(cx),
            _ => Task::none(),
        }
    }

    /// Opens `page`: reads what it shows. Leaving the Voice page stops its microphone.
    fn show(&mut self, page: Page, cx: &Cx) -> Task<Msg> {
        let mut tasks = Vec::new();
        if self.page == Some(Page::Voice) && page != Page::Voice {
            tasks.push(self.voice.leave(cx));
        }
        self.page = Some(page);
        self.last = page;
        self.select = None;
        if self.shell.is_none() {
            if let Some(s) = cx.services {
                self.shell = Some(s.shell().view());
            }
        }
        tasks.push(match page {
            Page::Account => self.account.open(cx),
            Page::Privacy => self.privacy.open(cx),
            Page::Devices => self.devices.open(cx),
            Page::Recovery => self.recovery.load(cx),
            Page::Inbox => self.inbox.load(cx),
            Page::Voice => self.voice.open(cx, self.hooks.audio),
            Page::Downloads => self.downloads.load(cx),
            Page::Network => self.network.open(cx),
            Page::Updates | Page::About => self.updates.open(cx),
            Page::Appearance | Page::Notifications | Page::Keybinds => Task::none(),
        });
        Task::batch(tasks)
    }

    /// Closes Settings and drops what its pages read, so a closed Settings holds no engine data.
    fn close(&mut self, cx: &Cx) -> Task<Msg> {
        let voice = if self.page == Some(Page::Voice) { self.voice.leave(cx) } else { Task::none() };
        self.page = None;
        self.query.clear();
        self.confirm = None;
        self.select = None;
        self.disclaimer = false;
        self.account = account::State::default();
        self.privacy = privacy::State::default();
        self.devices = devices::State::default();
        self.recovery = pages::Recovery::default();
        self.inbox = pages::Inbox::default();
        self.voice = voice::State::default();
        self.downloads = pages::Downloads::default();
        self.network = network::State::default();
        self.updates = pages::Updates::default();
        Task::batch([voice, out(Out::Closed)])
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        match msg {
            Msg::Open(page) => {
                let page = page.unwrap_or(self.last);
                // The shell settings are read again on every open: the tray may have changed muting.
                self.shell = cx.services.map(|s| s.shell().view());
                self.show(page, cx)
            }
            Msg::Close => self.close(cx),
            Msg::Nav(page) => self.show(page, cx),
            Msg::Search(q) => {
                self.query = q;
                Task::none()
            }
            Msg::Escape => {
                if self.select.take().is_some() || self.confirm.take().is_some() {
                    Task::none()
                } else if self.disclaimer {
                    self.disclaimer = false;
                    Task::none()
                } else if self.voice.binding {
                    self.voice.binding = false;
                    Task::none()
                } else if self.page.is_some() {
                    self.close(cx)
                } else {
                    Task::none()
                }
            }
            Msg::Boot => match cx.services.cloned() {
                Some(s) => blocking(move || Ok(prefs::load(&s)), |r: Result<UiPrefs, String>| Msg::PrefsLoaded(r.unwrap_or_default())),
                None => Task::none(),
            },
            Msg::PrefsLoaded(p) => {
                self.prefs = p;
                out(Out::PrefsChanged(p))
            }
            Msg::SetPrefs(p) => {
                let p = p.normalized();
                if p == self.prefs {
                    return Task::none();
                }
                self.prefs = p;
                let save = match cx.services.cloned() {
                    Some(s) => blocking(move || prefs::save(&s, &p), Msg::PrefsSaved),
                    None => Task::none(),
                };
                Task::batch([save, out(Out::PrefsChanged(p))])
            }
            Msg::PrefsSaved(r) => r.map_or_else(fail, |()| Task::none()),
            Msg::Shell(edit) => self.apply_shell(edit, cx),
            Msg::ShellApplied(before, r) => match r {
                Ok(view) => {
                    self.shell = Some(view);
                    out(Out::ShellChanged(view))
                }
                Err(e) => {
                    self.shell = Some(before);
                    fail(e)
                }
            },
            Msg::ShellLoaded(v) => {
                self.shell = Some(v);
                Task::none()
            }
            Msg::OpenSelect(which) => {
                if self.select.as_ref().is_some_and(|(w, _)| *w == which) {
                    self.select = None;
                } else {
                    self.select = self.options(which).map(|m| (which, m));
                }
                Task::none()
            }
            Msg::Menu(m) => {
                let Some((_, menu)) = self.select.as_mut() else { return Task::none() };
                match menu.update(m) {
                    Outcome::Stay => Task::none(),
                    Outcome::Close => {
                        self.select = None;
                        Task::none()
                    }
                    Outcome::Pick(p) => {
                        self.select = None;
                        self.picked(p, cx)
                    }
                }
            }
            Msg::Ask(ask) => {
                self.confirm = Some(confirm_for(ask, &self.network));
                Task::none()
            }
            Msg::Dismiss => {
                self.confirm = None;
                Task::none()
            }
            Msg::Confirmed(ask) => {
                self.confirm = None;
                match ask {
                    Ask::ShowPhrase => self.account.update(account::Msg::RevealPhrase, cx),
                    Ask::ImportPhrase(words) => self.account.update(account::Msg::DoImport(words), cx),
                    Ask::RemoveHandle => self.account.update(account::Msg::DoRemoveHandle, cx),
                    Ask::ClearAvatar => self.account.update(account::Msg::DoClearAvatar, cx),
                    Ask::CheckUpdates => self.updates.update(pages::UpdatesMsg::DoCheck, cx),
                    Ask::HideIp(next) => self.network.update(network::Msg::Save(*next), cx),
                }
            }
            Msg::Disclaimer(open) => {
                self.disclaimer = open;
                Task::none()
            }
            Msg::Account(m) => self.account.update(m, cx),
            Msg::Privacy(m) => self.privacy.update(m, cx),
            Msg::Devices(m) => self.devices.update(m, cx),
            Msg::Recovery(m) => self.recovery.update(m, cx),
            Msg::Inbox(m) => self.inbox.update(m, cx),
            Msg::Voice(m) => self.voice.update(m, cx),
            Msg::Downloads(m) => self.downloads.update(m, cx),
            Msg::Network(m) => self.network.update(m, cx),
            Msg::Updates(m) => self.updates.update(m, cx),
            Msg::VoiceSaved(r) => self.voice.update(voice::Msg::Saved(r), cx),
            Msg::UpdateChecked(r) => self.updates.update(pages::UpdatesMsg::Checked(r), cx),
            Msg::DeviceLink(code) => {
                self.devices.code_in = code;
                self.show(Page::Devices, cx)
            }
            // The app handles these; the area never does.
            Msg::Out(_) => Task::none(),
        }
    }

    /// Applies a shell settings change: shown at once, saved off the UI thread (the sign-in entry first, through the
    /// hook), rolled back with the error if it fails.
    fn apply_shell(&mut self, edit: ShellEdit, cx: &Cx) -> Task<Msg> {
        let (Some(before), Some(services)) = (self.shell, cx.services.cloned()) else { return Task::none() };
        let input = shell_input(&before, edit);
        self.shell = Some(shell_after(&before, edit));
        let hook = self.hooks.set_start_at_login;
        blocking(move || services.apply_shell(input, hook).map_err(err), move |r| Msg::ShellApplied(before, r))
    }

    /// The rows of a select, from what the page has loaded.
    fn options(&self, which: Select) -> Option<Menu<Pick>> {
        use dissent_app::voice_settings::{EchoEngineChoice, NoiseMode};
        use dissent_ui_model::format::SizeUnit;
        let units = |chosen: SizeUnit, f: fn(SizeUnit) -> Pick| {
            parts::options([SizeUnit::Mb, SizeUnit::Gb, SizeUnit::Tb].map(|u| (u.label().to_string(), f(u), u == chosen)))
        };
        Some(match which {
            Select::Input | Select::Output => {
                let devices = self.voice.devices.as_ref()?;
                let input = which == Select::Input;
                let (list, chosen) = if input { (&devices.inputs, &devices.input) } else { (&devices.outputs, &devices.output) };
                let fallback = if input { &devices.default_input } else { &devices.default_output };
                let wrap = |name: Option<String>| if input { Pick::Input(name) } else { Pick::Output(name) };
                let mut rows = vec![(voice::system_label(fallback.as_deref()), wrap(None), chosen.is_none())];
                rows.extend(list.iter().map(|d| (d.name.clone(), wrap(Some(d.name.clone())), chosen.as_deref() == Some(d.name.as_str()))));
                parts::options(rows)
            }
            Select::Noise => {
                let now = self.voice.settings.as_ref()?.noise_suppression;
                parts::options([("Standard", NoiseMode::Standard), ("None", NoiseMode::Off)].map(|(l, v)| (l.to_string(), Pick::Noise(v), v == now)))
            }
            Select::Echo => {
                let now = self.voice.settings.as_ref()?.echo_engine;
                parts::options(
                    [("Standard (current)", EchoEngineChoice::Standard), ("WebRTC AEC3 (experimental)", EchoEngineChoice::WebRtc)]
                        .map(|(l, v)| (l.to_string(), Pick::Echo(v), v == now)),
                )
            }
            Select::UploadUnit => units(self.downloads.upload.unit, Pick::UploadUnit),
            Select::DownloadUnit => units(self.downloads.download.unit, Pick::DownloadUnit),
            Select::HostServer => {
                let chosen = self.network.host_server();
                parts::options(self.network.servers.iter().map(|(id, name)| (name.clone(), Pick::HostServer(id.clone()), Some(id.as_str()) == chosen)))
            }
        })
    }

    fn picked(&mut self, pick: Pick, cx: &Cx) -> Task<Msg> {
        match pick {
            Pick::Input(name) => self.voice.update(voice::Msg::Device { input: true, name }, cx),
            Pick::Output(name) => self.voice.update(voice::Msg::Device { input: false, name }, cx),
            Pick::Noise(n) => self.voice.update(voice::Msg::Noise(n), cx),
            Pick::Echo(e) => self.voice.update(voice::Msg::Echo(e), cx),
            Pick::UploadUnit(u) => self.downloads.update(pages::DownloadsMsg::Unit(true, u), cx),
            Pick::DownloadUnit(u) => self.downloads.update(pages::DownloadsMsg::Unit(false, u), cx),
            Pick::HostServer(id) => self.network.update(network::Msg::HostServer(id), cx),
        }
    }

    /// Only while needed: Escape while open, the key binder while it waits, the mic meter on the Voice page, and the
    /// network page's refresh.
    pub fn subscription(&self) -> Subscription<Msg> {
        let Some(page) = self.page else { return Subscription::none() };
        let keys = if self.voice.binding {
            iced::event::listen_with(voice::bind_key)
        } else {
            iced::event::listen_with(escape)
        };
        let page = match page {
            Page::Voice => self.voice.subscription(),
            Page::Network => self.network.subscription(),
            _ => Subscription::none(),
        };
        Subscription::batch([keys, page])
    }

    pub fn view<'a>(&'a self, cx: &Cx<'a>, kit: &'a crate::ui::Kit) -> iced::Element<'a, Msg> {
        view::view(self, cx, kit)
    }

    pub(crate) fn open_select(&self, which: Select) -> Option<&Menu<Pick>> {
        self.select.as_ref().filter(|(w, _)| *w == which).map(|(_, m)| m)
    }

    pub(crate) fn disclaimer_open(&self) -> bool {
        self.disclaimer
    }
}

/// Escape that no widget took closes the top thing: a select, a dialog, the binder, then the page.
fn escape(event: iced::Event, status: iced::event::Status, _: iced::window::Id) -> Option<Msg> {
    use iced::keyboard::{key::Named, Event, Key};
    match (event, status) {
        (iced::Event::Keyboard(Event::KeyPressed { key: Key::Named(Named::Escape), .. }), iced::event::Status::Ignored) => Some(Msg::Escape),
        _ => None,
    }
}

/// The dialog for a question.
fn confirm_for(ask: Ask, network: &network::State) -> Confirm<Ask> {
    match &ask {
        Ask::ShowPhrase => Confirm::new(
            "Show your recovery phrase?",
            "Anyone who sees these 24 words controls your identity. Make sure nobody is watching your screen.",
            "Show phrase",
            ask,
        ),
        Ask::ImportPhrase(_) => {
            Confirm::new("Import recovery phrase", "Replace the identity on this device with the one from this phrase?", "Import", ask).danger()
        }
        Ask::RemoveHandle => Confirm::new(
            "Remove website handle",
            "Stop using this website handle on this device? Servers keep it as your handle until you claim another one, and nobody sees the mark once the TXT record is gone.",
            "Remove",
            ask,
        )
        .danger(),
        Ask::ClearAvatar => Confirm::new("Remove avatar", "Remove your profile picture everywhere it was published?", "Remove", ask).danger(),
        Ask::CheckUpdates => Confirm::new("Check for updates", pages::CHECK_SHOWS_IP_QUESTION, "Check for updates", ask),
        Ask::HideIp(next) => {
            let choice = dissent_ui_model::settings::IpChoice::of(next.hide_ip, next.tor);
            let body = choice.confirm(&network.socks, next.tor_builtin());
            Confirm::new("Hide my IP address", body, choice.confirm_label(), ask)
        }
    }
}
