//! Typing signals (`lib/typing.ts`); the typing row's words are `dissent_ui_model::typing`. The engine throttles and
//! expires the signals too; this throttle only keeps keystrokes cheap. Who is typing comes from the engine
//! (`typing_in`), re-read on its `TypingChanged` event, so nothing here needs a timer.

use std::collections::HashMap;

/// At most one typing signal per conversation this often.
pub const SEND_EVERY_MS: u64 = 3_000;

/// What a keystroke in the composer should tell the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    None,
    Typing,
    Stop,
}

/// When each conversation last got a typing signal. Bounded by the drafts' bound: entries go with `stop`.
#[derive(Debug, Default)]
pub struct Throttle {
    last: HashMap<String, u64>,
}

/// The most conversations the throttle remembers; more is a sign of a bug, so it starts over.
const MAX_KEYS: usize = 256;

impl Throttle {
    /// The signal for a change to the composer's text: typing at most every [`SEND_EVERY_MS`], and a stop when it
    /// was cleared.
    pub fn typed(&mut self, key: &str, text: &str, now_ms: u64) -> Signal {
        if text.trim().is_empty() {
            return self.stop(key);
        }
        if self.last.get(key).is_some_and(|&at| now_ms.saturating_sub(at) < SEND_EVERY_MS) {
            return Signal::None;
        }
        if self.last.len() >= MAX_KEYS {
            self.last.clear();
        }
        self.last.insert(key.to_string(), now_ms);
        Signal::Typing
    }

    /// A send or a cleared composer: the typing stops, and the next keystroke signals at once.
    pub fn stop(&mut self, key: &str) -> Signal {
        match self.last.remove(key) {
            Some(_) => Signal::Stop,
            None => Signal::None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> usize {
        self.last.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_signalled_at_most_every_three_seconds_and_stops_once() {
        let mut t = Throttle::default();
        assert_eq!(t.typed("ch:a:b", "h", 1_000), Signal::Typing);
        assert_eq!(t.typed("ch:a:b", "he", 2_000), Signal::None);
        assert_eq!(t.typed("ch:a:b", "hel", 3_999), Signal::None);
        assert_eq!(t.typed("ch:a:b", "hell", 4_000), Signal::Typing);
        assert_eq!(t.typed("dm:x", "x", 4_001), Signal::Typing, "each conversation has its own throttle");
        assert_eq!(t.typed("ch:a:b", "  ", 4_002), Signal::Stop, "clearing stops the typing");
        assert_eq!(t.typed("ch:a:b", "", 4_003), Signal::None, "a stop goes once");
        assert_eq!(t.typed("ch:a:b", "x", 4_004), Signal::Typing, "after a stop the next key signals at once");
        assert_eq!(t.stop("dm:x"), Signal::Stop);
        assert_eq!(t.len(), 1);
    }

    #[test]
    fn the_throttle_stays_bounded() {
        let mut t = Throttle::default();
        for i in 0..10_000 {
            t.typed(&format!("dm:{i}"), "x", i);
        }
        assert!(t.len() <= MAX_KEYS);
    }
}
