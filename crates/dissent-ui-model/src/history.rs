//! The open conversation's message list (a port of the paging rules in the web UI's `lib/chat.ts` and the row rules in
//! `components/chat/message-list.tsx`): which pages to read, how a reloaded page merges with the scroll-back, and where
//! the day dividers, the "New messages" line and the author headers go.

use chrono::TimeZone;

use crate::time::{day_key, day_label, Locale};

/// The messages one page holds.
pub const MSG_LIMIT: usize = 200;
/// The most messages a conversation keeps loaded while it is paged back to a message (a pin, for one).
pub const HISTORY_CAP: usize = 3200;
/// Consecutive messages by one author within this gap share a header.
pub const GROUP_MS: u64 = 7 * 60 * 1000;
/// A direct conversation with pending messages is read again this often.
pub const PENDING_RETRY_MS: u64 = 5_000;

/// Something with a message id.
pub trait HasId {
    fn id(&self) -> &str;
}

/// The conversation after a reload of its newest page: the older history already shown stays above the page, so a
/// live update never pulls back a page of scroll-back. Returns the items and whether the first message is among them.
pub fn merge_newest<T: HasId + Clone>(shown: &[T], newest: Vec<T>, history_start: bool) -> (Vec<T>, bool) {
    let at = newest.first().and_then(|first| shown.iter().position(|m| m.id() == first.id()));
    let older = at.map_or(&shown[..0], |at| &shown[..at]);
    let reached_start = if older.is_empty() { newest.len() < MSG_LIMIT } else { history_start };
    let mut items = older.to_vec();
    items.extend(newest);
    (items, reached_start)
}

/// The conversation after an older page came in above it. Returns the items and whether the first message is now
/// loaded (the page was short).
pub fn prepend_older<T: Clone>(page: Vec<T>, shown: &[T]) -> (Vec<T>, bool) {
    let reached_start = page.len() < MSG_LIMIT;
    let mut items = page;
    items.extend_from_slice(shown);
    (items, reached_start)
}

/// A conversation's first page: the items, and whether the first message is among them.
pub fn first_page<T>(items: Vec<T>) -> (Vec<T>, bool) {
    let start = items.len() < MSG_LIMIT;
    (items, start)
}

/// The next step of paging back to a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Widen {
    /// It is loaded.
    Found,
    /// Not found: at the first message of the conversation, or at [`HISTORY_CAP`] loaded.
    NotFound,
    /// Read the next older page, then ask again.
    LoadOlder,
}

/// Whether paging back to `message_id` is done. A page that is already coming in should be waited for first.
pub fn widen_step<T: HasId>(shown: &[T], message_id: &str, history_start: bool, cap: usize) -> Widen {
    if shown.iter().any(|m| m.id() == message_id) {
        Widen::Found
    } else if history_start || shown.len() >= cap {
        Widen::NotFound
    } else {
        Widen::LoadOlder
    }
}

/// A message as the list lays it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem<'a> {
    pub id: &'a str,
    pub author: &'a str,
    pub author_name: &'a str,
    pub text: &'a str,
    pub ms: u64,
    /// A membership line.
    pub system: bool,
    /// An inline notice row.
    pub notice: bool,
    /// The message replies to another: it always gets a header.
    pub reply: bool,
}

/// The items that match the search text in their body or their author's name (all of them for an empty search).
pub fn filtered<'a, 'b>(items: &'b [ListItem<'a>], filter: &str) -> Vec<&'b ListItem<'a>> {
    let q = crate::text::js_trim(filter).to_lowercase();
    items.iter().filter(|i| q.is_empty() || i.text.to_lowercase().contains(&q) || i.author_name.to_lowercase().contains(&q)).collect()
}

/// A row of the message list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A date divider before the day's first item.
    Day { label: String, before: usize },
    /// The "New messages" line, before the first message after the last-seen point.
    NewMessages { before: usize },
    Notice { index: usize },
    System { index: usize },
    /// A message; `start` when it shows its author's header.
    Message { index: usize, start: bool },
}

/// Lays out the items: date dividers, the "New messages" line, and consecutive messages from one author grouped under
/// one header. A message starts a group after a day change, a membership line or notice, a different author, a gap over
/// [`GROUP_MS`], when it is a reply, and at the "New messages" line. `index` is the item's position in `items`.
pub fn rows_for<Tz: TimeZone>(items: &[&ListItem<'_>], new_from_id: Option<&str>, now_ms: i64, tz: &Tz, locale: Locale) -> Vec<Row> {
    let mut out = Vec::new();
    let mut prev: Option<&ListItem<'_>> = None;
    let mut after_system = false;
    for (index, item) in items.iter().enumerate() {
        let new_day = prev.is_none_or(|p| day_key(p.ms as i64, tz) != day_key(item.ms as i64, tz));
        if new_day {
            out.push(Row::Day { label: day_label(item.ms as i64, now_ms, tz, locale), before: index });
        }
        if item.notice || item.system {
            out.push(if item.notice { Row::Notice { index } } else { Row::System { index } });
            after_system = true;
            prev = Some(item);
            continue;
        }
        let start = match prev {
            None => true,
            Some(p) => {
                new_day || after_system || p.author != item.author || item.ms.saturating_sub(p.ms) > GROUP_MS || item.reply
            }
        };
        let is_new = new_from_id == Some(item.id);
        if is_new {
            out.push(Row::NewMessages { before: index });
        }
        out.push(Row::Message { index, start: start || is_new });
        after_system = false;
        prev = Some(item);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[derive(Debug, Clone, PartialEq)]
    struct M(&'static str);
    impl HasId for M {
        fn id(&self) -> &str {
            self.0
        }
    }

    #[test]
    fn a_reload_keeps_the_scroll_back_above_the_newest_page() {
        let shown = vec![M("a"), M("b"), M("c"), M("d")];
        let (items, start) = merge_newest(&shown, vec![M("c"), M("d"), M("e")], true);
        assert_eq!(items, vec![M("a"), M("b"), M("c"), M("d"), M("e")]);
        assert!(start, "the older part keeps what was known");
        // A page that does not overlap replaces the list; a short one reaches the start.
        let (items, start) = merge_newest(&shown, vec![M("x")], false);
        assert_eq!(items, vec![M("x")]);
        assert!(start);
        let (items, start) = merge_newest(&shown, vec![], false);
        assert!(items.is_empty() && start);
    }

    #[test]
    fn older_pages_go_above_and_a_short_one_reaches_the_start() {
        let (items, start) = prepend_older(vec![M("a")], &[M("b")]);
        assert_eq!(items, vec![M("a"), M("b")]);
        assert!(start);
        let full: Vec<M> = (0..MSG_LIMIT).map(|_| M("x")).collect();
        assert!(!prepend_older(full.clone(), &[]).1);
        assert!(!first_page(full).1);
    }

    #[test]
    fn paging_back_stops_when_found_at_the_start_or_at_the_cap() {
        let shown = [M("a"), M("b")];
        assert_eq!(widen_step(&shown, "b", false, HISTORY_CAP), Widen::Found);
        assert_eq!(widen_step(&shown, "z", false, HISTORY_CAP), Widen::LoadOlder);
        assert_eq!(widen_step(&shown, "z", true, HISTORY_CAP), Widen::NotFound);
        assert_eq!(widen_step(&shown, "z", false, 2), Widen::NotFound);
    }

    fn item(id: &'static str, author: &'static str, ms: u64) -> ListItem<'static> {
        ListItem { id, author, author_name: author, text: "", ms, system: false, notice: false, reply: false }
    }

    #[test]
    fn rows_have_day_dividers_groups_and_the_new_line() {
        const NOW: i64 = 1_792_688_520_000; // Thursday 22 October 2026, 17:02 UTC
        let t = NOW as u64 - 3_600_000;
        let yesterday = item("y", "ada", t - 86_400_000);
        let a = item("a", "ada", t);
        let b = item("b", "ada", t + 60_000);
        let c = item("c", "bo", t + 120_000);
        let late = item("d", "bo", t + 120_000 + GROUP_MS + 1);
        let sys = ListItem { system: true, ..item("s", "bo", t + 120_000 + GROUP_MS + 2) };
        let e = item("e", "bo", t + 120_000 + GROUP_MS + 3);
        let reply = ListItem { reply: true, ..item("f", "bo", t + 120_000 + GROUP_MS + 4) };
        let g = item("g", "bo", t + 120_000 + GROUP_MS + 5);
        let items = [&yesterday, &a, &b, &c, &late, &sys, &e, &reply, &g];
        let rows = rows_for(&items, Some("g"), NOW, &Utc, Locale::EnUs);
        assert_eq!(
            rows,
            vec![
                Row::Day { label: "Yesterday".into(), before: 0 },
                Row::Message { index: 0, start: true },
                Row::Day { label: "Today".into(), before: 1 },
                Row::Message { index: 1, start: true },
                Row::Message { index: 2, start: false },
                Row::Message { index: 3, start: true },
                Row::Message { index: 4, start: true },
                Row::System { index: 5 },
                Row::Message { index: 6, start: true },
                Row::Message { index: 7, start: true },
                Row::NewMessages { before: 8 },
                Row::Message { index: 8, start: true },
            ]
        );
    }

    #[test]
    fn search_matches_body_or_author() {
        let items = [
            ListItem { text: "Hello there", ..item("a", "ada", 0) },
            ListItem { author_name: "Bo", ..item("b", "bo", 0) },
        ];
        assert_eq!(filtered(&items, " HELLO ").len(), 1);
        assert_eq!(filtered(&items, "bo")[0].id, "b");
        assert_eq!(filtered(&items, "").len(), 2);
    }
}
