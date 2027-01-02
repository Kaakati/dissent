//! The engine's lifecycle in the app: a first boot, an engine swapped in after a restart, the event fan-out to every
//! area, and the coalesced flush that reads what the events made stale.

use dissent_core::EngineEvent;
use iced::Task;

use super::{App, Message, Phase, PENDING_LINKS};
use crate::areas::alerts;
use crate::areas::{calls, chat, dialogs, onboarding::first_run, settings};
use crate::boot::Booted;
use crate::store::{limits, Loaded, StoreMsg};
use crate::ui::organisms::toast::ToastKind;
use crate::video::VideoHub;

/// Which areas want a flush at the next coalesced tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dirty {
    pub shell: bool,
    pub chat: bool,
    pub people: bool,
    pub alerts: bool,
    pub server: bool,
    pub settings: bool,
    pub files: bool,
    pub first_run: bool,
    pub calls: bool,
    pub recovery: bool,
}

impl Dirty {
    pub fn any(&self) -> bool {
        *self != Dirty::default()
    }
}

impl App {
    /// The first engine of this process (from `boot::start` or the gate): the OS side starts, then the engine goes in.
    pub(super) fn booted(&mut self, booted: Booted) -> Task<Message> {
        let mut tasks = Vec::new();
        if !self.desktop_ready {
            if let Some(services) = booted.services.clone() {
                self.desktop_ready = true;
                tasks.push(self.desktop.on_booted(&services, &booted.engine).map(Message::Os));
                let background = dissent_app::shell_settings::launched_in_background() && services.shell().get().keep_running;
                if !background {
                    tasks.push(crate::os::show_window(self.main_window));
                }
                tasks.push(self.install(booted));
                // A sign-in launch stays in the tray: no call tile decodes for a window nobody sees.
                tasks.push(self.update(Message::Calls(calls::Msg::MainVisible(!background))));
                return Task::batch(tasks);
            }
        }
        tasks.push(self.install(booted));
        Task::batch(tasks)
    }

    /// Runs the app on `booted`'s engine: after a boot, an identity import, a device link or a network change. The old
    /// video hub goes first (dropping it clears its sink on the old engine); the bridge subscription follows the new
    /// generation by itself. Everything read from the old engine is read again.
    pub(super) fn install(&mut self, booted: Booted) -> Task<Message> {
        self.video = None;
        self.video = Some(VideoHub::new(&booted.engine, booted.generation));
        let services = booted.services.clone();
        self.phase = Phase::Running(booted);
        self.background.started(std::time::Instant::now());
        self.dirty = super::Dirty::default();
        let mut tasks = vec![self.store.invalidate_all().map(Message::Store), self.resync_areas()];
        let emoticons = services.as_ref().is_none_or(|s| !s.shell().get().emoticons_as_text);
        tasks.push(self.update(Message::Chat(chat::Msg::SetConvertEmoticons(emoticons))));
        tasks.push(self.update(Message::Calls(calls::Msg::MainWindow(self.main_window))));
        tasks.push(self.update(Message::Alerts(alerts::Msg::Start)));
        tasks.push(self.update(Message::Settings(settings::Msg::Boot)));
        tasks.push(self.update(Message::FirstRun(first_run::Msg::Check)));
        for link in std::mem::take(&mut self.pending_links) {
            tasks.push(self.update(Message::Dialogs(dialogs::Msg::DeepLink(link))));
        }
        Task::batch(tasks)
    }

    /// The engine was restarted under the same services (Settings: identity import, device link, network save).
    pub(super) fn restarted(&mut self, engine: dissent_core::Engine) -> Task<Message> {
        let Phase::Running(old) = &self.phase else { return Task::none() };
        let services = old.services.clone();
        let generation = services.as_ref().map_or(old.generation + 1, |s| s.generation());
        self.install(Booted { engine, generation, services })
    }

    /// Queues a `dissent://` link until the engine runs (bounded: a flood of launches keeps the newest).
    pub(super) fn queue_link(&mut self, link: String) {
        if self.pending_links.len() >= PENDING_LINKS {
            self.pending_links.remove(0);
        }
        self.pending_links.push(link);
    }

    /// One engine event, to every area. Each marks what it makes stale; the reads happen at the next coalesced tick.
    pub(super) fn on_engine_event(&mut self, event: EngineEvent) -> Task<Message> {
        if let EngineEvent::StatusChanged { status, .. } = &event {
            self.desktop.status_changed(*status);
        }
        self.titlebar.on_event(&event);
        let mut tasks = vec![self.store.on_event(&event).map(Message::Store)];
        if let Some(line) = alerts::State::toast_for(&event) {
            tasks.push(self.toast(ToastKind::Info, line));
        }
        // An incoming call reads its ringing dialog at once, before anything else marks the call stale.
        tasks.push(with_cx!(self, cx => self.calls.on_event_task(&event, &cx).map(Message::Calls)));
        let d = &mut self.dirty;
        d.calls |= self.calls.on_event(&event);
        d.chat |= self.chat.on_event(&event);
        d.people |= self.people.on_event(&event);
        d.alerts |= self.alerts.on_event(&event);
        d.server |= self.server.on_event(&event);
        d.settings |= self.settings.on_event(&event);
        d.files |= self.files.on_event(&event);
        d.first_run |= self.first_run.on_event(&event);
        d.recovery |= self.recovery.on_event(&event);
        d.shell |= self.shell.on_event(&event, &self.store);
        tasks.push(self.schedule_flush());
        Task::batch(tasks)
    }

    /// One timer per burst: a storm of events costs one read per stale query, as in the store.
    fn schedule_flush(&mut self) -> Task<Message> {
        if self.flush_pending || !self.dirty.any() {
            return Task::none();
        }
        self.flush_pending = true;
        Task::perform(tokio::time::sleep(std::time::Duration::from_millis(limits::FLUSH_MS)), |_| Message::FlushAreas)
    }

    pub(super) fn flush_areas(&mut self) -> Task<Message> {
        self.flush_pending = false;
        let d = std::mem::take(&mut self.dirty);
        let (extra, banners) = if d.shell { (self.wanted_avatars(), self.wanted_banners()) } else { Default::default() };
        with_cx!(self, cx => {
            let mut tasks = Vec::new();
            if d.chat {
                tasks.push(self.chat.flush(&cx).map(Message::Chat));
            }
            if d.people {
                tasks.push(self.people.flush(&cx).map(Message::People));
            }
            if d.alerts {
                tasks.push(self.alerts.flush(&cx).map(Message::Alerts));
            }
            if d.server {
                tasks.push(self.server.flush(&cx).map(Message::Server));
            }
            if d.settings {
                tasks.push(self.settings.flush(&cx).map(Message::Settings));
            }
            if d.files {
                tasks.push(self.files.flush(&cx).map(Message::Files));
            }
            if d.first_run {
                tasks.push(self.first_run.flush(&cx).map(Message::FirstRun));
            }
            if d.calls {
                tasks.push(self.calls.flush(&cx).map(Message::Calls));
            }
            if d.recovery {
                tasks.push(self.recovery.flush(&cx).map(Message::Recovery));
            }
            if d.shell {
                tasks.push(self.shell.flush(&cx, &self.store, &extra, &banners).map(Message::Shell));
                tasks.push(self.shell.decorations(&cx, &self.store, &self.people.wanted_decorations()).map(Message::Shell));
            }
            Task::batch(tasks)
        })
    }

    /// The avatars the areas show beyond the shell's own: the people area's, the Saved page's and the chat's invite
    /// cards' server icons.
    fn wanted_avatars(&self) -> Vec<String> {
        let mut out = self.people.wanted_avatars();
        out.extend(self.files.wanted_avatars());
        out.extend(self.chat.wanted_pictures().0);
        out
    }

    /// The banner pictures on screen: the people area's profile banners and the chat's invite cards' server banners.
    fn wanted_banners(&self) -> Vec<String> {
        let mut out = self.people.wanted_banners();
        out.extend(self.chat.wanted_pictures().1);
        out
    }

    /// The shell loads the pictures on screen that are not cached: its own, and the areas' avatars and banners.
    pub(super) fn flush_shell(&mut self) -> Task<Message> {
        let (extra, banners) = (self.wanted_avatars(), self.wanted_banners());
        let worn = self.people.wanted_decorations();
        with_cx!(self, cx => Task::batch([
            self.shell.flush(&cx, &self.store, &extra, &banners).map(Message::Shell),
            self.shell.decorations(&cx, &self.store, &worn).map(Message::Shell),
        ]))
    }

    /// Nothing read before can be trusted (a lagged stream, a new engine): every area reads what it shows again.
    pub(super) fn resync_areas(&mut self) -> Task<Message> {
        let (extra, banners) = (self.wanted_avatars(), self.wanted_banners());
        with_cx!(self, cx => {
            self.people.contacts.invalidate();
            Task::batch([
                self.chat.resync(&cx).map(Message::Chat),
                self.server.resync(&cx).map(Message::Server),
                self.files.resync(&cx).map(Message::Files),
                self.calls.resync(&cx).map(Message::Calls),
                self.people.flush(&cx).map(Message::People),
                self.alerts.flush(&cx).map(Message::Alerts),
                self.settings.flush(&cx).map(Message::Settings),
                self.shell.resync(&cx, &self.store, &extra, &banners).map(Message::Shell),
                // The title bar's network line reads now, not only at its first 15 s tick.
                Task::done(Message::Titlebar(crate::areas::titlebar::Msg::Refresh)),
            ])
        })
    }

    /// A store message. When a read lands, the shell loads the pictures it names, the badge is worked out again, and
    /// (for a server's view) the calls area sees the voice channels.
    pub(super) fn store_msg(&mut self, msg: StoreMsg) -> Task<Message> {
        let landed = match &msg {
            StoreMsg::Loaded(Loaded::Community(..)) => Some(true),
            StoreMsg::Loaded(Loaded::Failed(..)) | StoreMsg::Flush => None,
            StoreMsg::Loaded(_) => Some(false),
        };
        let engine = self.engine().cloned();
        let task = self.store.update(msg, engine.as_ref()).map(Message::Store);
        let Some(community) = landed else { return task };
        let mut tasks = vec![task, self.flush_shell(), self.badge()];
        if community {
            tasks.push(self.update(Message::Calls(calls::Msg::Navigated)));
        }
        Task::batch(tasks)
    }

    /// The taskbar badge from the lists the store holds (the area sends `Badge` only when the number moves).
    pub(super) fn badge(&mut self) -> Task<Message> {
        let convs = self.store.conversations.value().map_or(&[][..], |l| &l[..]);
        let communities = self.store.communities.value().map_or(&[][..], |l| &l[..]);
        self.alerts.badge(convs, communities, &self.store.route).map(Message::Alerts)
    }
}
