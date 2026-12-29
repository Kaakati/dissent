//! Every memory budget of the UI, in one place. A test pins them, so a change is a deliberate one.

/// Conversations whose message window stays in memory: the open one and the most recent others.
pub const TIMELINES: usize = 5;
/// Messages read per conversation window. Older ones page in from the engine on scroll.
pub const TIMELINE_PAGE: usize = 100;
/// Servers whose full view (channels, members) stays in memory besides the open one.
pub const COMMUNITY_VIEWS: usize = 3;
/// Debounce for engine events: a burst inside this window costs one read per key.
pub const FLUSH_MS: u64 = 16;

#[cfg(test)]
mod tests {
    #[test]
    fn budgets_are_pinned() {
        assert_eq!((super::TIMELINES, super::TIMELINE_PAGE, super::COMMUNITY_VIEWS, super::FLUSH_MS), (5, 100, 3, 16));
    }
}
