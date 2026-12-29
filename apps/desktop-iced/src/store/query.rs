//! Keyed query cache entries for engine reads.
//!
//! A `Query` holds the last value read from the engine, a generation counter and the handle of the read in flight.
//! Starting a read bumps the generation and aborts the previous read, so at most one read per key is ever running and
//! a slow, older result can never overwrite a newer one: `finish` drops any result whose generation is not current.
//! Engine events only mark a query stale; the store refetches stale queries once per frame (see `Store::flush`).

use iced::task;

#[derive(Debug)]
pub struct Query<V> {
    value: Option<V>,
    generation: u64,
    stale: bool,
    in_flight: Option<task::Handle>,
}

impl<V> Default for Query<V> {
    fn default() -> Self {
        Self { value: None, generation: 0, stale: true, in_flight: None }
    }
}

impl<V> Query<V> {
    pub fn value(&self) -> Option<&V> {
        self.value.as_ref()
    }

    /// Whether the value is missing or out of date and no read is running for it.
    pub fn needs_fetch(&self) -> bool {
        self.stale && self.in_flight.is_none()
    }

    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    /// Starts a read: aborts the one in flight, if any, and returns the generation the result must carry.
    pub fn begin(&mut self, handle: task::Handle) -> u64 {
        if let Some(old) = self.in_flight.replace(handle) {
            old.abort();
        }
        self.stale = false;
        self.generation += 1;
        self.generation
    }

    /// Stores a result if it belongs to the current read. Returns false for a result that was overtaken.
    pub fn finish(&mut self, generation: u64, value: V) -> bool {
        if generation != self.generation {
            return false;
        }
        self.value = Some(value);
        self.in_flight = None;
        true
    }

    /// A read failed: keep the old value, allow the next flush to try again.
    pub fn fail(&mut self, generation: u64) {
        if generation == self.generation {
            self.in_flight = None;
            self.stale = true;
        }
    }
}

impl<V> Drop for Query<V> {
    fn drop(&mut self) {
        if let Some(h) = self.in_flight.take() {
            h.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle() -> task::Handle {
        let (_task, h) = iced::Task::<()>::none().abortable();
        h
    }

    #[test]
    fn an_overtaken_result_is_dropped() {
        let mut q = Query::<u32>::default();
        let first = q.begin(handle());
        let second = q.begin(handle());
        assert!(!q.finish(first, 1), "the older read must not land");
        assert!(q.finish(second, 2));
        assert_eq!(q.value(), Some(&2));
    }

    #[test]
    fn invalidation_asks_for_one_fetch_until_it_returns() {
        let mut q = Query::<u32>::default();
        assert!(q.needs_fetch());
        let g = q.begin(handle());
        q.invalidate();
        assert!(!q.needs_fetch(), "no second read while one is in flight");
        q.finish(g, 1);
        assert!(q.needs_fetch(), "the invalidation during the read is kept");
    }

    #[test]
    fn a_failed_read_is_retried() {
        let mut q = Query::<u32>::default();
        let g = q.begin(handle());
        q.fail(g);
        assert!(q.needs_fetch());
    }
}
