//! The global push-to-talk key. `dissent_app::voice_settings` checks and saves the binding and says how it moved
//! ([`PttChange`]); this registers it with the OS, and the key's presses and releases come back through [`events`] for
//! `Voice::on_push_to_talk`.
//!
//! The manager must be made on the main thread once the event loop runs (from `update`): on Windows its messages
//! arrive through the event loop's window, on macOS through the main run loop. Linux (X11) runs its own thread.

use dissent_app::voice_settings::{parse_key, PttChange};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use iced::Subscription;

use super::inbox::forward;

/// A press or release of a registered key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    id: u32,
    pub pressed: bool,
}

/// Every registered key's presses and releases. Keep it subscribed while [`PushToTalk`] exists; pass each item to
/// [`PushToTalk::pressed`].
pub fn events() -> Subscription<KeyEvent> {
    Subscription::run(|| {
        forward("global-hotkey", 64, || {
            GlobalHotKeyEvent::receiver()
                .recv()
                .ok()
                .map(|e| KeyEvent { id: e.id(), pressed: e.state() == HotKeyState::Pressed })
        })
    })
}

/// The push-to-talk key registered with the OS. Main thread only.
pub struct PushToTalk {
    manager: GlobalHotKeyManager,
    current: Option<HotKey>,
}

impl PushToTalk {
    /// Starts the OS side and registers `saved` (`voice_settings::saved_ptt_binding`). A key another app took meanwhile
    /// is logged, and push to talk waits until the user binds a key again, as in the Tauri app.
    pub fn new(saved: Option<&str>) -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let mut ptt = Self { manager, current: None };
        if let Err(e) = ptt.bind(saved) {
            tracing::warn!(error = %e, "push-to-talk key not registered");
        }
        Ok(ptt)
    }

    /// Makes `key` (a `ptt_binding()`, `None` for push-to-talk off) the registered key. The new key is registered
    /// before the old one is released, so a key another app holds fails here and leaves the old binding in place:
    /// call it before `set_voice_settings` saves, and save only when it succeeds.
    pub fn bind(&mut self, key: Option<&str>) -> Result<(), String> {
        let next = key.map(parse_key).transpose().map_err(|e| e.to_string())?;
        let same = |a: Option<HotKey>, b: Option<HotKey>| a.map(|k| k.id()) == b.map(|k| k.id());
        if same(next, self.current) {
            return Ok(());
        }
        if let Some(next) = next {
            self.manager.register(next).map_err(|e| format!("That key is in use by another app ({e})"))?;
        }
        if let Some(previous) = self.current.take() {
            if let Err(e) = self.manager.unregister(previous) {
                tracing::warn!(error = %e, "could not release the old push-to-talk key");
            }
        }
        self.current = next;
        Ok(())
    }

    /// Applies a change `set_voice_settings` reported, for a caller that saved first.
    pub fn apply(&mut self, change: &PttChange) -> Result<(), String> {
        self.bind(change.new.as_deref())
    }

    /// Whether the push-to-talk key is held, for an event of the bound key; `None` for any other key.
    pub fn pressed(&self, event: KeyEvent) -> Option<bool> {
        (self.current.map(|k| k.id()) == Some(event.id)).then_some(event.pressed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_tauri_accelerators_parse_to_stable_ids() {
        let a = parse_key("Control+KeyV").unwrap();
        let b = parse_key("Control+KeyV").unwrap();
        assert_eq!(a.id(), b.id());
        assert_ne!(a.id(), parse_key("F8").unwrap().id());
    }
}
