//! The quick switcher's ranking (Ctrl+K, `components/dialogs/quick-switcher.tsx`): a prefix match first, then a word
//! start, then any substring of the label or its meta line. Items keep their order within a rank: servers, then
//! channels, then conversations.

/// The most results shown.
pub const MAX_RESULTS: usize = 50;

/// Lower ranks sort first: 0 a prefix match, 1 a word start, 2 a substring of the label or the meta. `None` is no
/// match. `q` is trimmed and lowercased by the caller.
pub fn rank(label: &str, meta: &str, q: &str) -> Option<u8> {
    let l = label.to_lowercase();
    if l.starts_with(q) {
        return Some(0);
    }
    if l.split(|c: char| c.is_whitespace() || c == '#' || c == '·').any(|w| !w.is_empty() && w.starts_with(q)) {
        return Some(1);
    }
    if l.contains(q) || meta.to_lowercase().contains(q) {
        return Some(2);
    }
    None
}

/// The indices of `items` (label, meta) to show for `query`, best first, at most [`MAX_RESULTS`]. An empty query
/// shows the first ones in order.
pub fn results<'a>(items: impl IntoIterator<Item = (&'a str, &'a str)>, query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut scored: Vec<(u8, usize)> = items
        .into_iter()
        .enumerate()
        .filter_map(|(i, (label, meta))| if q.is_empty() { Some((0, i)) } else { rank(label, meta, &q).map(|r| (r, i)) })
        .collect();
    // Stable: equal ranks keep their order.
    scored.sort_by_key(|(r, _)| *r);
    scored.into_iter().take(MAX_RESULTS).map(|(_, i)| i).collect()
}

/// The field's placeholder, the empty line and the key hint.
pub const PLACEHOLDER: &str = "Where do you want to go?";
pub const NOTHING: &str = "Nothing matches.";
pub const FOOTER: &str = "↑↓ to move · Enter to open · Esc to close";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_prefix_then_word_then_substring() {
        assert_eq!(rank("General", "Book Club", "gen"), Some(0));
        assert_eq!(rank("off topic", "Server", "top"), Some(1));
        assert_eq!(rank("dev#ops", "Server", "ops"), Some(1));
        assert_eq!(rank("a·b", "", "b"), Some(1));
        assert_eq!(rank("random", "Server", "ndo"), Some(2));
        assert_eq!(rank("random", "Book Club", "club"), Some(2));
        assert_eq!(rank("random", "Server", "xyz"), None);
    }

    #[test]
    fn results_sort_stably_and_cap() {
        let items = [("random", "Server"), ("General", "Server"), ("gaming", "Direct message"), ("big game", "Group")];
        assert_eq!(results(items, " G "), vec![1, 2, 3], "random has no g");
        assert_eq!(results(items, ""), vec![0, 1, 2, 3]);
        let many: Vec<(&str, &str)> = (0..80).map(|_| ("same", "")).collect();
        assert_eq!(results(many, "s").len(), MAX_RESULTS);
    }
}
