//! Work the app does on its own while it runs: input ends auto-idle, and updates are checked in the background
//! (the Tauri app's `events.ts` `watchActivity` and `updates.rs` `start_background`).

use std::time::{Duration, Instant};

use dissent_app::updates;
use iced::{event, keyboard, mouse, Event, Subscription, Task};

use super::{App, Message, Phase};
use crate::areas::settings;

/// The engine ignores repeats, so input is reported at most this often.
const ACTIVITY_EVERY: Duration = Duration::from_secs(30);
/// How often the background check asks whether a check is due.
const UPDATE_TICK: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
pub struct Background {
    last_activity: Option<Instant>,
    /// When the next background update check is due. Set when an engine starts.
    next_update_check: Option<Instant>,
}

impl Background {
    /// The first background check waits [`updates::FIRST_CHECK`] after the engine starts.
    pub fn started(&mut self, now: Instant) {
        self.next_update_check.get_or_insert(now + updates::FIRST_CHECK);
    }

    /// Whether input now should be reported: the first, then at most once every [`ACTIVITY_EVERY`].
    fn activity_due(&mut self, now: Instant) -> bool {
        let due = self.last_activity.is_none_or(|last| now.duration_since(last) >= ACTIVITY_EVERY);
        if due {
            self.last_activity = Some(now);
        }
        due
    }

    /// Whether a background update check is due now; if so, the next is [`updates::EVERY`] later.
    fn update_check_due(&mut self, now: Instant) -> bool {
        let due = self.next_update_check.is_some_and(|next| now >= next);
        if due {
            self.next_update_check = Some(now + updates::EVERY);
        }
        due
    }
}

/// Key presses, clicks and scrolling count as input; pointer movement alone does not.
fn is_input(event: Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed { .. })
            | Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. })
    )
}

pub fn subscription() -> Subscription<Message> {
    let mut subs = vec![event::listen_with(|e, _, _| is_input(e).then_some(Message::Activity))];
    if updates::automatic_checks(dissent_app::network::loopback_from_env()) {
        subs.push(iced::time::every(UPDATE_TICK).map(|_| Message::UpdateTick));
    }
    Subscription::batch(subs)
}

impl App {
    pub(super) fn activity(&mut self) -> Task<Message> {
        if self.background.activity_due(Instant::now()) {
            if let Some(s) = self.services() {
                s.record_activity();
            }
        }
        Task::none()
    }

    /// A background check: skipped while it would show a hidden IP, and quiet unless it finds an update.
    pub(super) fn update_tick(&mut self) -> Task<Message> {
        if !matches!(self.phase, Phase::Running(_)) || !self.background.update_check_due(Instant::now()) {
            return Task::none();
        }
        let Some(s) = self.services().filter(|s| !updates::check_shows_hidden_ip(s)) else { return Task::none() };
        Task::perform(async move { updates::background_outcome(updates::check(&s).await) }, |found| match found {
            Some(info) => Message::Settings(settings::Msg::UpdateChecked(Ok(Some(info)))),
            None => Message::Idle,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_reported_once_then_at_most_every_thirty_seconds() {
        let mut b = Background::default();
        let t = Instant::now();
        assert!(b.activity_due(t));
        assert!(!b.activity_due(t + Duration::from_secs(29)));
        assert!(b.activity_due(t + ACTIVITY_EVERY));
    }

    #[test]
    fn the_first_update_check_waits_after_start_then_repeats_every_six_hours() {
        let mut b = Background::default();
        let t = Instant::now();
        assert!(!b.update_check_due(t), "nothing is due before an engine starts");
        b.started(t);
        b.started(t + Duration::from_secs(5)); // an engine restart keeps the schedule
        assert!(!b.update_check_due(t + Duration::from_secs(9)));
        assert!(b.update_check_due(t + updates::FIRST_CHECK));
        assert!(!b.update_check_due(t + updates::FIRST_CHECK + Duration::from_secs(60)));
        assert!(b.update_check_due(t + updates::FIRST_CHECK + updates::EVERY));
    }

    #[test]
    fn only_keys_clicks_and_scrolling_count_as_input() {
        assert!(is_input(Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))));
        assert!(!is_input(Event::Mouse(mouse::Event::CursorMoved { position: iced::Point::ORIGIN })));
    }
}
