//! The drop-until-keyframe policy of one stream.
//!
//! A stream's decoder can only start, or start again, at a keyframe. Whenever a frame is lost on the way to it (the
//! queue to its decoder is full, the decoder failed, the stream was just shown) every later delta frame is useless
//! until the next keyframe, so the gate drops them and asks the peers for a keyframe, at most once per
//! [`ASK_EVERY`] per stream. H.264 senders send one only when asked, so the ask is what ends the wait.

use std::time::{Duration, Instant};

/// The shortest gap between two keyframe requests for one stream, as the WebCodecs path had it.
pub const ASK_EVERY: Duration = Duration::from_secs(1);

/// What to do with one received frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Send it on to the decoder.
    Pass,
    /// Drop it. `ask` is true when a keyframe request is due now.
    Drop { ask: bool },
}

#[derive(Debug)]
pub struct Gate {
    waiting: bool,
    last_ask: Option<Instant>,
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

impl Gate {
    /// A gate for a stream that was just shown: it waits for a keyframe.
    pub fn new() -> Self {
        Self { waiting: true, last_ask: None }
    }

    /// Whether the gate drops delta frames until the next keyframe.
    #[cfg(test)]
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// Decides about one received frame.
    pub fn admit(&mut self, keyframe: bool, now: Instant) -> Verdict {
        if keyframe {
            self.waiting = false;
            return Verdict::Pass;
        }
        if self.waiting {
            return Verdict::Drop { ask: self.ask(now) };
        }
        Verdict::Pass
    }

    /// A frame was lost after the gate passed it (queue full, decode error): drop deltas until the next keyframe.
    /// Returns whether a keyframe request is due now.
    pub fn lost(&mut self, now: Instant) -> bool {
        self.waiting = true;
        self.ask(now)
    }

    fn ask(&mut self, now: Instant) -> bool {
        let due = self.last_ask.is_none_or(|at| now.saturating_duration_since(at) >= ASK_EVERY);
        if due {
            self.last_ask = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_stream_drops_deltas_until_its_first_keyframe_and_asks_once() {
        let t0 = Instant::now();
        let mut gate = Gate::new();
        assert_eq!(gate.admit(false, t0), Verdict::Drop { ask: true });
        assert_eq!(gate.admit(false, t0 + Duration::from_millis(30)), Verdict::Drop { ask: false }, "rate-limited");
        assert_eq!(gate.admit(true, t0 + Duration::from_millis(60)), Verdict::Pass);
        assert_eq!(gate.admit(false, t0 + Duration::from_millis(90)), Verdict::Pass, "deltas after a keyframe pass");
    }

    #[test]
    fn a_loss_drops_deltas_until_the_next_keyframe() {
        let t0 = Instant::now();
        let mut gate = Gate::new();
        assert_eq!(gate.admit(true, t0), Verdict::Pass);
        assert!(gate.lost(t0), "the first loss asks");
        assert!(gate.waiting());
        for i in 1..10 {
            assert!(matches!(gate.admit(false, t0 + Duration::from_millis(i * 33)), Verdict::Drop { .. }));
        }
        assert_eq!(gate.admit(true, t0 + Duration::from_millis(400)), Verdict::Pass);
        assert!(!gate.waiting());
        assert_eq!(gate.admit(false, t0 + Duration::from_millis(433)), Verdict::Pass);
    }

    #[test]
    fn keyframe_requests_are_at_most_one_per_second() {
        let t0 = Instant::now();
        let mut gate = Gate::new();
        let mut asks = 0;
        // Three seconds of deltas at 30 fps with the gate waiting the whole time, plus a loss every frame.
        for i in 0..90u64 {
            let now = t0 + Duration::from_millis(i * 33);
            if let Verdict::Drop { ask: true } = gate.admit(false, now) {
                asks += 1;
            }
            if gate.lost(now) {
                asks += 1;
            }
        }
        assert_eq!(asks, 3, "one ask per second over 2.97 s");
    }

    #[test]
    fn a_keyframe_that_arrives_while_waiting_ends_the_wait_even_right_after_a_loss() {
        let t0 = Instant::now();
        let mut gate = Gate::new();
        gate.admit(true, t0);
        gate.lost(t0);
        assert_eq!(gate.admit(true, t0), Verdict::Pass);
        assert_eq!(gate.admit(false, t0), Verdict::Pass);
    }
}
