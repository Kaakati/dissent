//! The application: one `App` value owns all state; every change is a `Message` through `update`; `view` is a pure
//! function of state. See docs/design/20-native-ui-iced.md.
//!
//! Each area (`areas/*`) is a slice with its own `Msg`; this module only routes. What an area asks of the app (its
//! `Out`) is handled in `outs.rs`, navigation and the shell's asks in `route.rs`, the engine's lifecycle and event
//! fan-out in `engine.rs`, and the window content in `view.rs`. Every area's `WIRING.md` describes its side.

/// Runs `$body` with `$cx`, an area context, while the engine runs; `Task::none()` otherwise. A macro rather than a
/// method so the body may borrow other fields of the app mutably beside the context's shared borrows.
macro_rules! with_cx {
    ($app:ident, $cx:ident => $body:expr) => {
        match &$app.phase {
            $crate::app::Phase::Running(b) => {
                let $cx = $crate::areas::Cx { engine: &b.engine, services: b.services.as_ref(), route: &$app.store.route };
                $body
            }
            _ => iced::Task::none(),
        }
    };
}

mod background;
mod engine;
mod outs;
mod route;
mod view;

use dissent_app::updates::UpdateInfo;
use dissent_app::voice_settings::{PttChange, VoiceSettings};
use iced::keyboard::{self, Key};
use iced::{window, Subscription, Task, Theme};

use crate::areas::onboarding::{first_run, gate};
use crate::areas::{alerts, calls, chat, dialogs, files, people, recovery, server, settings, titlebar};
use crate::boot::{self, Booted, NotStarted};
use crate::bridge::{self, Bridge};
use crate::desktop::{Desktop, OsMsg};
use crate::os::instance::Primary;
use crate::store::{Route, Store, StoreMsg};
use crate::ui::organisms::toast::{ToastKind, ToastMsg, Toasts};
use crate::video::{FrameReady, VideoHub};
use crate::views::shell;

pub use self::engine::Dirty;

/// `dissent://` links that arrived before the engine ran, kept until it does.
pub const PENDING_LINKS: usize = 16;

pub enum Phase {
    /// Waiting for the disclaimer, then for `boot::start`.
    Booting,
    /// `boot::start` found no profile to open yet: the onboarding gate (unlock, chooser, second copy, failure).
    Gate(Box<gate::Gate>),
    Running(Booted),
}

pub struct App {
    pub phase: Phase,
    pub store: Store,
    /// Theme, palette and the icon handles, made once and passed down to views.
    pub kit: crate::ui::Kit,
    pub shell: shell::State,
    pub chat: chat::State,
    pub people: people::State,
    pub alerts: alerts::State,
    pub server: server::State,
    pub settings: settings::State,
    pub files: files::State,
    pub dialogs: dialogs::State,
    pub first_run: first_run::State,
    pub recovery: recovery::State,
    pub updates: crate::areas::updates::State,
    pub calls: calls::State,
    pub toasts: Toasts<()>,
    pub desktop: Desktop,
    /// Decodes call video for the running engine. Replaced (old one dropped first) when the engine restarts.
    pub video: Option<VideoHub>,
    pub main_window: window::Id,
    /// Whether the app may reach the OS (notifications, the badge). Off in tests.
    pub os: bool,
    /// `boot::start` was asked for (once, after the disclaimer).
    started: bool,
    /// The tray and push-to-talk were installed (once per process, on the first engine).
    desktop_ready: bool,
    /// Areas whose engine data went stale since the last coalesced flush.
    dirty: Dirty,
    flush_pending: bool,
    pending_links: Vec<String>,
    /// The member list beside a server or group is open (the chat header's toggle). Open at first, as in the web UI.
    pub members_open: bool,
    /// The window's title bar: the history Back and Forward walk, whether the window is maximized, the network line.
    pub titlebar: titlebar::State,
    /// Auto-idle input and the background update checks.
    background: background::Background,
}

#[derive(Clone, Debug)]
pub enum Message {
    Booted(Result<Booted, NotStarted>),
    Gate(gate::Msg),
    Bridge(Bridge),
    Store(StoreMsg),
    /// The coalescing timer fired: every area that marked something stale reads it now.
    FlushAreas,
    Navigate(Route),
    Shell(shell::Msg),
    Chat(chat::Msg),
    People(people::Msg),
    Alerts(alerts::Msg),
    Server(server::Msg),
    Settings(settings::Msg),
    Files(files::Msg),
    Dialogs(dialogs::Msg),
    FirstRun(first_run::Msg),
    Recovery(recovery::Msg),
    Updates(crate::areas::updates::Msg),
    Calls(calls::Msg),
    Toast(ToastMsg<()>),
    Os(OsMsg),
    /// Ctrl+, (Cmd+, on macOS).
    OpenSettings,
    /// The voice settings with a new push-to-talk key were saved, or why not.
    PushToTalkSaved(VoiceSettings, Result<PttChange, String>),
    UpdateChecked(Result<Option<UpdateInfo>, String>),
    /// A key press, click or scroll: ends auto-idle (throttled).
    Activity,
    /// Asks whether a background update check is due.
    UpdateTick,
    /// A background task finished with nothing to show.
    Idle,
    /// A decoded video frame is waiting: the message alone redraws.
    VideoFrame(FrameReady),
    WindowClosed(window::Id),
    Titlebar(titlebar::Msg),
}

impl App {
    pub fn boot(primary: Option<Primary>) -> (Self, Task<Message>) {
        let (main_window, open) = window::open(window::Settings {
            size: iced::Size::new(1280.0, 800.0),
            min_size: Some(iced::Size::new(940.0, 500.0)),
            // Opens in the middle of the screen, never where the OS happens to place a new window.
            position: window::Position::Centered,
            // Closing goes through `close_requests`, so the window can hide to the tray.
            exit_on_close_request: false,
            // A sign-in launch starts in the tray; `Booted` decides whether to show it.
            visible: !dissent_app::shell_settings::launched_in_background(),
            icon: iced::window::icon::from_file_data(include_bytes!("../../assets/window-icon.png"), None).ok(),
            // The title bar is the app's own (`areas::titlebar`), as the Tauri app's was. macOS keeps its traffic
            // lights over a transparent title bar; Windows and Linux lose the system frame.
            decorations: titlebar::SYSTEM_CONTROLS,
            #[cfg(target_os = "macos")]
            platform_specific: iced::window::settings::PlatformSpecific { title_hidden: true, titlebar_transparent: true, fullsize_content_view: true },
            #[cfg(windows)]
            platform_specific: iced::window::settings::PlatformSpecific { undecorated_shadow: true, ..Default::default() },
            // Matches the installed `Dissent.desktop`, so the desktop shows the right name and icon.
            #[cfg(all(unix, not(target_os = "macos")))]
            platform_specific: iced::window::settings::PlatformSpecific { application_id: "dissent-desktop".into(), ..Default::default() },
            ..Default::default()
        });
        let mut app = Self::new(main_window);
        app.desktop.primary = primary;
        // winit made NSApplication but has not run it yet: a link that launched the app is still to come.
        app.desktop.listen_for_links();
        app.os = true;
        app.settings = settings::State::new(settings::Hooks { set_start_at_login: crate::os::autostart::set_start_at_login, audio: true });
        app.shell.audio = true;
        // The disclaimer comes first: the engine starts once it was accepted (now or before).
        let first = match dissent_app::profile::data_dir(dissent_app::profile::mode()) {
            Ok(data_dir) => Task::done(Message::Dialogs(dialogs::Msg::RequireDisclaimer { data_dir })),
            Err(e) => {
                tracing::warn!(error = %e, "no data folder for the disclaimer");
                app.start()
            }
        };
        (app, Task::batch([open.discard(), first]))
    }

    /// An app with no engine yet, for a window that is already open (or, in tests, for none). It reaches no OS
    /// service until `os` is set.
    pub fn new(main_window: window::Id) -> Self {
        Self {
            phase: Phase::Booting,
            store: Store::default(),
            kit: crate::ui::Kit::new(crate::ui::Mode::Dark),
            shell: shell::State::default(),
            chat: chat::State::default(),
            people: people::State::default(),
            alerts: alerts::State::default(),
            server: server::State::default(),
            settings: settings::State::default(),
            files: files::State::default(),
            dialogs: dialogs::State::default(),
            first_run: first_run::State::default(),
            recovery: recovery::State::default(),
            updates: crate::areas::updates::State::default(),
            calls: calls::State::default(),
            toasts: Toasts::default(),
            desktop: Desktop::new(None),
            video: None,
            main_window,
            os: false,
            started: false,
            desktop_ready: false,
            dirty: Dirty::default(),
            flush_pending: false,
            pending_links: Vec::new(),
            members_open: true,
            titlebar: titlebar::State::default(),
            background: background::Background::default(),
        }
    }

    /// Starts the profile and its engine, once.
    fn start(&mut self) -> Task<Message> {
        if std::mem::replace(&mut self.started, true) {
            return Task::none();
        }
        Task::perform(boot::start(), Message::Booted)
    }

    pub fn engine(&self) -> Option<&dissent_core::Engine> {
        match &self.phase {
            Phase::Running(b) => Some(&b.engine),
            _ => None,
        }
    }

    fn services(&self) -> Option<std::sync::Arc<dissent_app::Services>> {
        match &self.phase {
            Phase::Running(b) => b.services.clone(),
            _ => None,
        }
    }

    fn toast(&mut self, kind: ToastKind, text: impl Into<String>) -> Task<Message> {
        self.toasts.push(kind, text, Vec::new()).map(Message::Toast)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.route(message);
        // The ringtone follows the ringing dialog, whichever message opened or closed it.
        let ring = self.alerts.set_ringing(self.calls.ringing().is_some()).map(Message::Alerts);
        Task::batch([task, ring])
    }

    fn route(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Booted(Ok(booted)) => self.booted(booted),
            Message::Booted(Err(e)) => {
                tracing::warn!(error = ?e, "no profile open yet");
                let focus = matches!(e, NotStarted::NeedsPassphrase | NotStarted::CopyPending);
                self.phase = Phase::Gate(Box::new(gate::Gate::from_not_started(&e)));
                if focus {
                    iced::widget::operation::focus("gate-passphrase")
                } else {
                    Task::none()
                }
            }
            Message::Gate(gate::Msg::Out(out)) => self.gate_out(out),
            Message::Gate(msg) => match &mut self.phase {
                Phase::Gate(g) => g.update(msg).map(Message::Gate),
                _ => Task::none(),
            },
            Message::Bridge(Bridge::Event(event)) => self.on_engine_event(*event),
            Message::Bridge(Bridge::Lagged) => {
                let store = self.store.invalidate_all().map(Message::Store);
                Task::batch([store, self.resync_areas()])
            }
            Message::Store(msg) => self.store_msg(msg),
            Message::FlushAreas => self.flush_areas(),
            Message::Navigate(route) => self.navigate(route),
            Message::Shell(shell::Msg::Out(out)) => self.shell_out(out),
            Message::Shell(msg) => with_cx!(self, cx => {
                let around = shell::Around { store: &self.store, alerts: &self.alerts, people: &self.people, transfers: self.files.active_count(), update: None };
                self.shell.update(msg, &cx, around).map(Message::Shell)
            }),
            Message::Chat(chat::Msg::Out(out)) => self.chat_out(out),
            Message::Chat(msg) => {
                // An invite preview that lands may show a server icon and banner the shell loads.
                let landed = matches!(msg, chat::Msg::InviteLoaded(_, Ok(_)));
                let task = with_cx!(self, cx => self.chat.update(msg, &cx).map(Message::Chat));
                if landed {
                    Task::batch([task, self.flush_shell()])
                } else {
                    task
                }
            }
            Message::People(people::Msg::Out(out)) => self.people_out(out),
            Message::People(msg) => {
                // A profile that lands may show pictures (its avatar, its banner) the shell loads.
                let landed = matches!(msg, people::Msg::Profile(..));
                let task = with_cx!(self, cx => self.people.update(msg, &cx).map(Message::People));
                if landed {
                    Task::batch([task, self.flush_shell()])
                } else {
                    task
                }
            }
            Message::Alerts(alerts::Msg::Out(out)) => self.alerts_out(out),
            Message::Alerts(msg) => {
                let focus = matches!(msg, alerts::Msg::Focus(_));
                let task = with_cx!(self, cx => self.alerts.update(msg, &cx).map(Message::Alerts));
                if focus {
                    Task::batch([task, self.badge()])
                } else {
                    task
                }
            }
            Message::Server(server::Msg::Out(out)) => self.server_out(out),
            Message::Server(msg) => with_cx!(self, cx => self.server.update(msg, &cx).map(Message::Server)),
            Message::Settings(settings::Msg::Out(out)) => self.settings_out(out),
            Message::Settings(msg) => with_cx!(self, cx => self.settings.update(msg, &cx).map(Message::Settings)),
            Message::Files(files::Msg::Out(out)) => self.files_out(out),
            Message::Files(msg) => {
                // Saved messages that land may show authors' pictures the shell loads.
                let landed = matches!(msg, files::Msg::Loaded(files::Loaded::Saved(..)));
                let task = with_cx!(self, cx => self.files.update(msg, &cx).map(Message::Files));
                if landed {
                    Task::batch([task, self.flush_shell()])
                } else {
                    task
                }
            }
            Message::Dialogs(dialogs::Msg::Out(out)) => self.dialogs_out(out),
            Message::Dialogs(msg) => match &self.phase {
                Phase::Running(b) => {
                    let cx = crate::areas::Cx { engine: &b.engine, services: b.services.as_ref(), route: &self.store.route };
                    self.dialogs.update(msg, &cx).map(Message::Dialogs)
                }
                // Before the engine (the disclaimer, the gate screens): the engine-free dialogs still work.
                _ => self.dialogs.update_free(msg, false).unwrap_or_else(Task::none).map(Message::Dialogs),
            },
            Message::FirstRun(first_run::Msg::Out(out)) => self.first_run_out(out),
            Message::FirstRun(msg) => with_cx!(self, cx => self.first_run.update(msg, &cx).map(Message::FirstRun)),
            Message::Recovery(recovery::Msg::Out(out)) => self.recovery_out(out),
            Message::Recovery(msg) => with_cx!(self, cx => self.recovery.update(msg, &cx).map(Message::Recovery)),
            // The update dialog's portable button: the release page, through the external-link confirm.
            Message::Updates(crate::areas::updates::Msg::ReleasePage) => {
                self.updates.dialog = None;
                let href = dissent_app::updates::RELEASES_PAGE.to_string();
                self.update(Message::Dialogs(dialogs::Msg::OpenLink { label: href.clone(), href }))
            }
            Message::Updates(msg) => {
                let was_failed = matches!(self.updates.phase, crate::areas::updates::Phase::Failed(_));
                let task = with_cx!(self, cx => self.updates.update(msg, &cx).map(Message::Updates));
                match &self.updates.phase {
                    crate::areas::updates::Phase::Failed(e) if !was_failed => {
                        let text = format!("The update didn't install: {e}");
                        Task::batch([task, self.toast(ToastKind::Error, text)])
                    }
                    _ => task,
                }
            }
            Message::Calls(calls::Msg::Out(out)) => self.calls_out(out),
            Message::Calls(msg) => {
                let task = with_cx!(self, cx => self.calls.update(msg, &cx, self.video.as_mut()).map(Message::Calls));
                // The network mode the calls area read: with the IP hidden through Tor every transfer is relayed too.
                self.files.set_relayed(self.calls.tor());
                task
            }
            Message::Toast(msg) => {
                self.toasts.update(msg);
                Task::none()
            }
            Message::Os(msg) => self.os_msg(msg),
            Message::OpenSettings => {
                if self.dialogs.gating() || self.first_run.is_open() || self.settings.is_open() {
                    return Task::none();
                }
                self.update(Message::Settings(settings::Msg::Open(None)))
            }
            Message::PushToTalkSaved(saved, result) => self.push_to_talk_saved(saved, result),
            Message::UpdateChecked(r) => self.update(Message::Settings(settings::Msg::UpdateChecked(r))),
            Message::Activity => self.activity(),
            Message::UpdateTick => self.update_tick(),
            Message::VideoFrame(_) | Message::Idle => Task::none(),
            Message::WindowClosed(id) => self.update(Message::Calls(calls::Msg::WindowClosed(id))),
            Message::Titlebar(titlebar::Msg::Out(out)) => self.titlebar_out(out),
            Message::Titlebar(msg) => {
                let (main, here) = (self.main_window, self.store.route.clone());
                let cx = match &self.phase {
                    Phase::Running(b) => Some(crate::areas::Cx { engine: &b.engine, services: b.services.as_ref(), route: &self.store.route }),
                    _ => None,
                };
                self.titlebar.update(msg, cx.as_ref(), main, &here).map(Message::Titlebar)
            }
        }
    }

    pub fn title(&self, window: window::Id) -> String {
        if self.calls.owns_window(window) {
            return self.calls.stream_window_title();
        }
        "Dissent".into()
    }

    pub fn theme(&self, _window: window::Id) -> Theme {
        self.kit.theme.clone()
    }

    /// The font scale from Appearance, for every window.
    pub fn scale_factor(&self, _window: window::Id) -> f32 {
        self.settings.prefs().scale_factor()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            self.desktop.subscription().map(Message::Os),
            window::close_events().map(Message::WindowClosed),
            self.titlebar.subscription(matches!(self.phase, Phase::Running(_)), self.main_window).map(Message::Titlebar),
            // Esc closes the top dialog through its layer, so the area's own Escape would close a second one.
            self.dialogs.subscription().filter_map(|m| match m {
                dialogs::Msg::Close => None,
                m => Some(Message::Dialogs(m)),
            }),
        ];
        if let Phase::Running(b) = &self.phase {
            subs.push(bridge::events(&b.engine, b.generation).map(Message::Bridge));
            subs.push(background::subscription());
            if let Some(h) = &self.video {
                subs.push(h.subscription().map(Message::VideoFrame));
            }
            subs.push(self.chat.subscription().map(Message::Chat));
            subs.push(self.alerts.subscription().map(Message::Alerts));
            subs.push(self.server.subscription().map(Message::Server));
            subs.push(self.settings.subscription().map(Message::Settings));
            subs.push(self.files.subscription().map(Message::Files));
            subs.push(self.calls.subscription(b.services.as_ref()).map(Message::Calls));
            // Global shortcuts rest while a full-window page or the first-run screen covers the shell.
            let covered = self.settings.is_open() || self.server.page_open() || self.first_run.is_open() || self.dialogs.gating();
            if !covered || self.people.switcher.is_some() {
                subs.push(self.people.subscription().map(Message::People));
            }
            if !covered {
                subs.push(self.shell.subscription().map(Message::Shell));
                subs.push(keyboard::listen().filter_map(|e| match e {
                    keyboard::Event::KeyPressed { key: Key::Character(c), modifiers, .. } if modifiers.command() && c.as_str() == "," => Some(Message::OpenSettings),
                    _ => None,
                }));
            }
        }
        Subscription::batch(subs)
    }
}
