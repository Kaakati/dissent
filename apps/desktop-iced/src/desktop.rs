//! The app's OS side: single instance and links, tray, notifications, push-to-talk, close-to-tray. Owned by `App`
//! (never global); the pieces are documented in `os/README.md`.

use std::sync::Arc;

use dissent_app::Services;
use iced::{window, Subscription, Task};

use crate::os::hotkey::{self, KeyEvent, PushToTalk};
use crate::os::instance::{Activation, Primary};
use crate::os::notify::{Click, Notifier};
use crate::os::tray::{self, CloseAction, Tray, TrayAction, TrayState};

#[derive(Clone, Debug)]
pub enum OsMsg {
    Activation(Activation),
    Tray(TrayAction),
    Key(KeyEvent),
    Click(Click),
    CloseRequested(window::Id),
    Focused(window::Id),
    SystemTheme(iced::theme::Mode),
    /// Engine shutdown finished: exit.
    ShutDown,
    /// A background OS call finished; failures are logged where they happen.
    Done,
}

/// What an `OsMsg` asks the rest of the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open a notification's conversation (`ch:<community>:<channel>`, `dm:<peer>`, `group:<id>`).
    Open(String),
    /// Offer these `dissent://` links (already filtered by `deep_link::accept`).
    Links(Vec<String>),
    /// The main window was hidden to the tray (`false`) or brought back (`true`).
    Visible(bool),
    /// The push-to-talk key went down (`true`) or up.
    PushToTalk(bool),
}

pub struct Desktop {
    pub primary: Option<Primary>,
    pub notifier: Notifier,
    tray: Option<Tray>,
    ptt: Option<PushToTalk>,
    /// macOS: the Apple Event handler for `dissent://` links, registered by [`Desktop::listen_for_links`].
    #[cfg(target_os = "macos")]
    apple_links: Option<crate::os::apple_links::AppleLinks>,
}

impl Desktop {
    pub fn new(primary: Option<Primary>) -> Self {
        Self {
            primary,
            notifier: Notifier::new(),
            tray: None,
            ptt: None,
            #[cfg(target_os = "macos")]
            apple_links: None,
        }
    }

    /// macOS: listens for the `dissent://` links macOS sends as Apple Events (while running, or the one that launched
    /// the app), into the single-instance queue, so they arrive as [`OsMsg::Activation`]. Only with that queue (the
    /// default profile's first copy). Call it from `App::boot`, before the event loop runs. Elsewhere links come as
    /// arguments and this does nothing.
    pub fn listen_for_links(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(p) = &self.primary {
            self.apple_links = crate::os::apple_links::AppleLinks::install(p.inbox());
        }
    }

    /// The engine is running: install the tray and push-to-talk, and (default profile only) re-register the link
    /// handler and the sign-in entry off the UI thread.
    pub fn on_booted(&mut self, services: &Arc<Services>, engine: &dissent_core::Engine) -> Task<OsMsg> {
        let shell = services.shell().get();
        match Tray::install(TrayState { status: engine.status().0, muted: shell.notifications_muted, theme: iced::theme::Mode::Dark }) {
            Ok(t) => self.tray = Some(t),
            Err(e) => tracing::warn!(error = %e, "no tray icon; closing the window quits"),
        }
        match PushToTalk::new(dissent_app::voice_settings::saved_ptt_binding(services.voice()).as_deref()) {
            Ok(p) => self.ptt = Some(p),
            Err(e) => tracing::warn!(error = %e, "push-to-talk key not registered"),
        }
        let theme = iced::system::theme().map(OsMsg::SystemTheme);
        if self.primary.is_none() {
            return theme;
        }
        let start_at_login = shell.start_at_login;
        let register = Task::perform(
            async move {
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(e) = crate::os::scheme::register() {
                        tracing::warn!(error = %e, "could not register dissent:// links");
                    }
                    crate::os::autostart::repoint(start_at_login);
                })
                .await;
            },
            |_| OsMsg::Done,
        );
        Task::batch([theme, register])
    }

    pub fn subscription(&self) -> Subscription<OsMsg> {
        let focus = window::events().filter_map(|(id, e)| matches!(e, window::Event::Focused).then_some(OsMsg::Focused(id)));
        Subscription::batch([
            self.primary.as_ref().map_or_else(Subscription::none, |p| p.activations().map(OsMsg::Activation)),
            if self.tray.is_some() { tray::events().map(OsMsg::Tray) } else { Subscription::none() },
            if self.ptt.is_some() { hotkey::events().map(OsMsg::Key) } else { Subscription::none() },
            self.notifier.clicks().map(OsMsg::Click),
            window::close_requests().map(OsMsg::CloseRequested),
            iced::system::theme_changes().map(OsMsg::SystemTheme),
            focus,
        ])
    }

    /// The "Mute notifications" setting changed elsewhere (Settings): the tray's check follows.
    pub fn sync_mute(&self, muted: bool) {
        if let Some(t) = &self.tray {
            t.sync_mute(muted);
        }
    }

    /// Registers `key` (a `ptt_binding()`, `None` for off) as the push-to-talk key, before the voice settings save it.
    /// Without a hotkey manager (it failed to start) there is nothing to register.
    pub fn bind_push_to_talk(&mut self, key: Option<&str>) -> Result<(), String> {
        match &mut self.ptt {
            Some(p) => p.bind(key),
            None => Ok(()),
        }
    }

    /// Engine status moved: the tray's check mark follows.
    pub fn status_changed(&self, status: dissent_core::Status) {
        if let Some(t) = &self.tray {
            t.sync_status(status);
        }
    }

    pub fn update(&mut self, msg: OsMsg, main: window::Id, services: Option<&Arc<Services>>) -> (Task<OsMsg>, Vec<Ask>) {
        match msg {
            OsMsg::Activation(a) => {
                let mut asks = vec![Ask::Visible(true)];
                if !a.links.is_empty() {
                    asks.push(Ask::Links(a.links));
                }
                (crate::os::show_window(main), asks)
            }
            OsMsg::Click(c) => (crate::os::show_window(main), vec![Ask::Visible(true), Ask::Open(c.conv)]),
            OsMsg::Tray(TrayAction::Open) => (crate::os::show_window(main), vec![Ask::Visible(true)]),
            OsMsg::Tray(TrayAction::Quit) => (quit(services), Vec::new()),
            OsMsg::Tray(TrayAction::ToggleMute) => {
                let Some(s) = services else { return (Task::none(), Vec::new()) };
                let input = s.shell().muted_input(!s.shell().get().notifications_muted);
                match s.apply_shell(input, crate::os::autostart::set_start_at_login) {
                    Ok(view) => {
                        if let Some(t) = &self.tray {
                            t.sync_mute(view.notifications_muted);
                        }
                    }
                    Err(e) => tracing::warn!(error = %e, "could not change notification muting"),
                }
                (Task::none(), Vec::new())
            }
            OsMsg::Tray(TrayAction::SetStatus(status)) => {
                if let Some(s) = services {
                    if let Err(e) = s.set_status(status, None) {
                        tracing::warn!(error = %e, "could not set status");
                    }
                }
                (Task::none(), Vec::new())
            }
            OsMsg::Key(ev) => match self.ptt.as_ref().and_then(|p| p.pressed(ev)) {
                Some(held) => {
                    if let Some(s) = services {
                        s.voice().on_push_to_talk(held);
                    }
                    (Task::none(), vec![Ask::PushToTalk(held)])
                }
                None => (Task::none(), Vec::new()),
            },
            OsMsg::CloseRequested(id) if id == main => {
                let action = match (services, &self.tray) {
                    (Some(s), Some(_)) => tray::close_action(&s.shell().get()),
                    _ => CloseAction::Quit,
                };
                match action {
                    CloseAction::Hide { notice } => {
                        if notice {
                            if let Some(s) = services {
                                let _ = s.shell().mark_tray_notice_shown();
                            }
                            self.notifier.tray_notice();
                        }
                        (crate::os::hide_window(main), vec![Ask::Visible(false)])
                    }
                    CloseAction::Quit => (quit(services), Vec::new()),
                }
            }
            OsMsg::CloseRequested(id) => (window::close(id), Vec::new()),
            OsMsg::Focused(id) if id == main => {
                self.notifier.clear_delivered();
                (crate::os::stop_attention(main), Vec::new())
            }
            OsMsg::SystemTheme(mode) => {
                if let Some(t) = &self.tray {
                    t.set_theme(mode);
                }
                (Task::none(), Vec::new())
            }
            OsMsg::ShutDown => (iced::exit(), Vec::new()),
            OsMsg::Focused(_) | OsMsg::Done => (Task::none(), Vec::new()),
        }
    }
}

/// Shuts the engine down (flushing its stores), then exits.
pub fn quit(services: Option<&Arc<Services>>) -> Task<OsMsg> {
    match services.cloned() {
        Some(s) => Task::perform(async move { s.shutdown().await }, |_| OsMsg::ShutDown),
        None => iced::exit(),
    }
}
