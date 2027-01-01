//! Alerts: the new-message sound and desktop notification, the taskbar or dock badge, and the sidebar's own sealed
//! preferences (conversation and channel mutes, collapsed categories). The rules are `dissent_ui_model::alerts`'s
//! (the web UI's `lib/alerts.ts`, `lib/osnotify.ts`, `lib/sounds.ts`, `lib/badge.ts`); this area feeds them what the
//! engine says and hands the results to the app as [`Out`]s, since the notifier and the window belong to the app.
//!
//! - An engine `Message`, `Dm` or `Group` event queues a check. A flush reads the newest message of each queued
//!   conversation off the UI thread ([`check`]) and [`State::decide`] runs the rules: muted, own, ignored, closed and
//!   Do Not Disturb never alert, a mention alerts through a mute, one message alerts once ([`AlertDedupe`]).
//! - The sound plays unless the message is in the conversation on screen, at most one every two seconds
//!   ([`SoundGate`]), at the settings' volume ([`sound`]).
//! - The desktop notification shows only while the window is in the background, when the tray's "Mute
//!   notifications" is off, one per conversation every five seconds ([`NotifyGate`]), saying what the settings allow.
//! - A due reminder always notifies, unless its conversation is muted.
//! - The badge counts unread messages and mentions everywhere but the conversation on screen
//!   (`dissent_app::badge::badge_count`); [`State::badge`] emits it when it changes.
//!
//! Read markers are the engine's (`Engine::mark_read`, `read_marker`), so the web UI's `dissent.seen.v1` has no
//! counterpart here. See WIRING.md for what the app connects.

pub mod check;
pub mod sound;
pub mod prefs_file;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::Arc;

use dissent_core::{CommunitySummary, ConversationSummary, EngineEvent};
use dissent_ui_model::alerts::{message_notice, notice_sender, reminder_notice, should_alert, AlertContext, AlertDedupe, NoticeContent, NotifyGate, SoundGate};
use dissent_ui_model::people::inbox_notice;
use dissent_ui_model::ui_prefs::{NotifyContent, Sounds};
use dissent_ui_model::view_prefs::ViewPrefs;
use iced::{window, Subscription, Task};

use crate::areas::Cx;
use crate::os::notify::Toast;
use crate::store::query::Query;
use crate::store::{self, Route};

pub use check::{Batch, Candidate, Check};
pub use sound::Sound;

/// Queued checks past this are dropped, oldest first: a flood names the same conversations again anyway.
pub const MAX_PENDING: usize = 64;

/// What the area asks the app to do.
#[derive(Clone, Debug)]
pub enum Out {
    /// Show a desktop notification (`Desktop::notifier.show`).
    Notify(Toast),
    /// Set the badge (`os::badge::set(main, count)`).
    Badge(Option<i64>),
    /// An in-app info toast.
    Toast(String),
    /// The window came forward: clear delivered notifications (`Desktop::notifier.clear_delivered`).
    ClearNotifications,
    /// Mutes or collapsed categories changed: views that show them redraw (no work needed beyond a redraw).
    PrefsChanged,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Sent by the app once the engine runs: loads the sealed prefs and the ignored list.
    Start,
    PrefsLoaded(Result<Option<ViewPrefs>, String>),
    Saved(Result<(), String>),
    Focus(bool),
    Checked(u64, Arc<Batch>),
    CheckFailed(u64, String),
    Ignored(u64, Arc<Vec<String>>),
    IgnoredFailed(u64, String),
    /// The settings area changed the sound settings.
    SetSounds(Sounds),
    /// Mute a conversation or channel key until a time, or until turned back on (`None`).
    Mute { key: String, until_ms: Option<u64> },
    Unmute(String),
    SetCollapsed { community: String, category: String, collapsed: bool },
    /// The user left a server: forget its mutes and collapsed categories.
    ForgetCommunity(String),
    /// Play a sound now (for other areas: the calls area's voice join and leave).
    Play(Sound),
    Played,
    Out(Out),
}

/// What [`State::decide`] made of one message.
#[derive(Clone, Debug, Default)]
pub struct Decision {
    pub sound: bool,
    pub notify: Option<Toast>,
}

pub struct State {
    pub prefs: ViewPrefs,
    pub sounds: Sounds,
    /// The sealed file, once the engine runs with a profile (none in engine-only tests).
    file: Option<prefs_file::PrefsPath>,
    loaded: bool,
    saving: bool,
    dirty: bool,
    pub focused: bool,
    /// Whether sounds may play: only in the real app, never in tests.
    pub play_sounds: bool,
    dedupe: AlertDedupe,
    notify_gate: NotifyGate,
    sound_gate: SoundGate,
    pending: VecDeque<Check>,
    checks: Query<Arc<Batch>>,
    ignored: Query<Arc<Vec<String>>>,
    badge: Option<Option<i64>>,
    /// The ringtone while a call rings this device; dropping it stops the sound.
    ring: Option<sound::Ring>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            prefs: ViewPrefs::default(),
            sounds: Sounds::default(),
            file: None,
            loaded: false,
            saving: false,
            dirty: false,
            focused: true,
            play_sounds: false,
            dedupe: AlertDedupe::default(),
            notify_gate: NotifyGate::default(),
            sound_gate: SoundGate::default(),
            pending: VecDeque::new(),
            checks: Query::default(),
            ignored: Query::default(),
            badge: None,
            ring: None,
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The conversation key of a route: `ch:<community>:<channel>`, `dm:<peer>`, `group:<id>`.
pub fn route_key(route: &Route) -> Option<String> {
    match route {
        Route::Server { community, channel: Some(channel) } => Some(dissent_ui_model::unread::channel_key(community, channel)),
        Route::Dm { peer } => Some(format!("dm:{peer}")),
        Route::Group { id } => Some(format!("group:{id}")),
        _ => None,
    }
}

fn content_of(c: NotifyContent) -> NoticeContent {
    match c {
        NotifyContent::Both => NoticeContent::Both,
        NotifyContent::Sender => NoticeContent::Sender,
        NotifyContent::Nothing => NoticeContent::None,
    }
}

fn out(o: Out) -> Task<Msg> {
    Task::done(Msg::Out(o))
}

impl State {
    /// Whether `key` is muted now.
    pub fn is_muted(&self, key: &str) -> bool {
        self.prefs.mutes.muted(key, now_ms())
    }

    pub fn is_collapsed(&self, community: &str, category: &str) -> bool {
        self.prefs.is_collapsed(community, category)
    }

    /// Marks what an event makes stale. Returns true when the area wants a flush.
    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        let check = match event {
            EngineEvent::Message { community_id, channel_id } => Check::Channel { community: community_id.clone(), channel: channel_id.clone() },
            EngineEvent::Dm { peer } => Check::Dm { peer: peer.clone() },
            EngineEvent::Group { group_id } => Check::Group { id: group_id.clone() },
            EngineEvent::ReminderDue { reminder } => Check::Reminder(Box::new(reminder.clone())),
            EngineEvent::ContactsChanged => {
                self.ignored.invalidate();
                return true;
            }
            _ => return false,
        };
        if !self.pending.contains(&check) {
            if self.pending.len() == MAX_PENDING {
                self.pending.pop_front();
            }
            self.pending.push_back(check);
        }
        self.checks.invalidate();
        true
    }

    /// Engine events that carry text for a toast, not a read (`InboxHostChanged`). The app routes every event here
    /// as well as to `on_event`.
    pub fn toast_for(event: &EngineEvent) -> Option<String> {
        match event {
            EngineEvent::InboxHostChanged { display_name, on, .. } => Some(inbox_notice(display_name, *on)),
            _ => None,
        }
    }

    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        let mut tasks = Vec::new();
        if self.ignored.needs_fetch() {
            tasks.push(store::fetch(
                &mut self.ignored,
                cx.engine,
                |e| Ok(Arc::new(e.ignored_users().iter().map(ToString::to_string).collect())),
                Msg::Ignored,
                Msg::IgnoredFailed,
            ));
        }
        if !self.pending.is_empty() && self.checks.needs_fetch() {
            let batch: Vec<Check> = self.pending.drain(..).collect();
            tasks.push(store::fetch(&mut self.checks, cx.engine, move |e| Ok(Arc::new(check::run(&e, &batch))), Msg::Checked, Msg::CheckFailed));
        }
        Task::batch(tasks)
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        match msg {
            Msg::Start => {
                self.play_sounds = cx.services.is_some();
                self.ignored.invalidate();
                let Some(services) = cx.services else {
                    self.loaded = true;
                    return self.flush(cx);
                };
                let path = prefs_file::PrefsPath::of(services);
                self.file = Some(path.clone());
                let services = services.clone();
                Task::batch([
                    Task::perform(async move { tokio::task::spawn_blocking(move || path.load(&services)).await.map_err(|e| e.to_string()).and_then(|r| r) }, Msg::PrefsLoaded),
                    self.flush(cx),
                ])
            }
            Msg::PrefsLoaded(r) => {
                match r {
                    Ok(Some(prefs)) if !self.dirty => self.prefs = prefs,
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "the sidebar preferences did not load"),
                }
                self.loaded = true;
                let pruned = self.prefs.prune(now_ms());
                let save = if self.dirty || pruned { self.save(cx) } else { Task::none() };
                Task::batch([save, out(Out::PrefsChanged)])
            }
            Msg::Saved(r) => {
                self.saving = false;
                if let Err(e) = r {
                    tracing::warn!(error = %e, "the sidebar preferences were not saved");
                }
                if self.dirty {
                    self.save(cx)
                } else {
                    Task::none()
                }
            }
            Msg::Focus(focused) => {
                let was = self.focused;
                self.focused = focused;
                if focused && !was {
                    out(Out::ClearNotifications)
                } else {
                    Task::none()
                }
            }
            Msg::Checked(g, found) => {
                if !self.checks.finish(g, found.clone()) {
                    return Task::none();
                }
                let now = now_ms();
                let muted_all = cx.services.is_some_and(|s| s.shell().get().notifications_muted);
                let viewing = route_key(cx.route).filter(|_| self.focused);
                let mut tasks = Vec::new();
                let mut sound = false;
                for c in found.candidates.iter() {
                    let d = self.decide(c, &found.me, found.dnd, muted_all, viewing.as_deref(), now);
                    sound |= d.sound;
                    if let Some(t) = d.notify {
                        tasks.push(out(Out::Notify(t)));
                    }
                }
                if sound {
                    tasks.push(self.play(Sound::Message));
                }
                if !self.pending.is_empty() {
                    self.checks.invalidate();
                    tasks.push(self.flush(cx));
                }
                Task::batch(tasks)
            }
            Msg::CheckFailed(g, e) => {
                tracing::debug!(error = %e, "an alert check failed");
                self.checks.fail(g);
                Task::none()
            }
            Msg::Ignored(g, list) => {
                self.ignored.finish(g, list);
                Task::none()
            }
            Msg::IgnoredFailed(g, _) => {
                self.ignored.fail(g);
                Task::none()
            }
            Msg::SetSounds(s) => {
                self.sounds = s;
                if !s.enabled || !s.ringtone {
                    self.ring = None;
                }
                Task::none()
            }
            Msg::Mute { key, until_ms } => {
                self.prefs.mutes.mute(&key, until_ms);
                self.changed(cx)
            }
            Msg::Unmute(key) => {
                self.prefs.mutes.unmute(&key);
                self.changed(cx)
            }
            Msg::SetCollapsed { community, category, collapsed } => {
                if self.prefs.set_collapsed(&community, &category, collapsed) {
                    self.changed(cx)
                } else {
                    Task::none()
                }
            }
            Msg::ForgetCommunity(c) => {
                self.prefs.forget_community(&c);
                self.changed(cx)
            }
            Msg::Play(s) => self.play(s),
            Msg::Played | Msg::Out(_) => Task::none(),
        }
    }

    /// Focus changes of the app's windows; keep it subscribed while the engine runs.
    pub fn subscription(&self) -> Subscription<Msg> {
        window::events().filter_map(|(_, e)| match e {
            window::Event::Focused => Some(Msg::Focus(true)),
            window::Event::Unfocused => Some(Msg::Focus(false)),
            _ => None,
        })
    }

    /// One message's sound and notification, by the web UI's rules. Records the alert, so a second call for the same
    /// message decides nothing.
    pub fn decide(&mut self, c: &Candidate, me: &str, dnd: bool, notifications_muted: bool, viewing: Option<&str>, now: u64) -> Decision {
        let muted = self.prefs.mutes.muted(&c.message.key, now);
        let content = content_of(self.sounds.content);
        if let Some(reminder) = &c.reminder {
            if muted || !self.dedupe.first("reminder", &reminder.id) {
                return Decision::default();
            }
            let n = reminder_notice(content, &reminder.author, &reminder.text);
            return Decision { sound: false, notify: Some(Toast { title: n.title, body: n.body, conv: Some(c.message.key.clone()) }) };
        }
        let ignored: &[String] = self.ignored.value().map_or(&[], |v| v.as_slice());
        let ctx = AlertContext { me: (!me.is_empty()).then_some(me), ignored, do_not_disturb: dnd, muted, listed: c.listed };
        if !should_alert(&c.message, &ctx) || !self.dedupe.first(&c.message.key, &c.message.id) {
            return Decision::default();
        }
        let on_screen = viewing == Some(c.message.key.as_str());
        let sound = !on_screen && self.sound_gate.allow(self.sounds.enabled, self.sounds.messages, dnd, now);
        let background = !self.focused;
        let notify = (!notifications_muted && background && self.notify_gate.allow(&c.message.key, now)).then(|| {
            let n = message_notice(content, &notice_sender(&c.message.sender, &c.message.place), &c.message.text);
            Toast { title: n.title, body: n.body, conv: Some(c.message.key.clone()) }
        });
        Decision { sound, notify }
    }

    /// The badge for the conversation list and the servers' mentions, emitted when it changed. Call after the store's
    /// conversations or communities land, on a route change and on focus changes.
    pub fn badge(&mut self, conversations: &[ConversationSummary], communities: &[CommunitySummary], route: &Route) -> Task<Msg> {
        let count = self.badge_count(conversations, communities, route);
        if self.badge == Some(count) {
            return Task::none();
        }
        self.badge = Some(count);
        out(Out::Badge(count))
    }

    pub fn badge_count(&self, conversations: &[ConversationSummary], communities: &[CommunitySummary], route: &Route) -> Option<i64> {
        use dissent_app::badge::{badge_count, BadgeSource};
        let now = now_ms();
        let mut sources: Vec<BadgeSource> = conversations
            .iter()
            .map(|c| {
                let key = if c.kind == "group" { format!("group:{}", c.id) } else { format!("dm:{}", if c.peer.is_empty() { &c.id } else { &c.peer }) };
                let muted = self.prefs.mutes.muted(&key, now);
                BadgeSource { key, unread: c.unread, mentions: c.mentions, muted }
            })
            .collect();
        sources.extend(communities.iter().filter(|c| c.mentions > 0).map(|c| BadgeSource { key: format!("server:{}", c.id), unread: 0, mentions: c.mentions, muted: false }));
        let viewing = route_key(route).filter(|_| self.focused);
        badge_count(&sources, viewing.as_deref())
    }

    /// Starts the ringtone when a call starts ringing this device (if sounds and the ringtone are on) and stops it when
    /// the ringing ends. The app calls it after every message, so it must stay cheap when nothing changes.
    pub fn set_ringing(&mut self, ringing: bool) -> Task<Msg> {
        if !ringing {
            self.ring = None;
            return Task::none();
        }
        if self.ring.is_some() || !self.play_sounds || !self.sounds.enabled || !self.sounds.ringtone {
            return Task::none();
        }
        let (task, ring) = sound::ring(self.sounds.volume);
        self.ring = Some(ring);
        task.map(|_| Msg::Played)
    }

    /// Whether the ringtone is playing.
    pub fn ringing(&self) -> bool {
        self.ring.is_some()
    }

    fn play(&self, sound: Sound) -> Task<Msg> {
        if !self.play_sounds || !self.sounds.enabled {
            return Task::none();
        }
        sound::play(sound, self.sounds.volume).map(|_| Msg::Played)
    }

    fn changed(&mut self, cx: &Cx) -> Task<Msg> {
        self.dirty = true;
        Task::batch([self.save(cx), out(Out::PrefsChanged)])
    }

    fn save(&mut self, cx: &Cx) -> Task<Msg> {
        let (Some(path), Some(services)) = (self.file.clone(), cx.services) else {
            self.dirty = false;
            return Task::none();
        };
        if !self.loaded || self.saving {
            return Task::none();
        }
        self.saving = true;
        self.dirty = false;
        let bytes = self.prefs.encode();
        let services = services.clone();
        Task::perform(
            async move { tokio::task::spawn_blocking(move || path.save(&services, &bytes)).await.map_err(|e| e.to_string()).and_then(|r| r) },
            Msg::Saved,
        )
    }
}
