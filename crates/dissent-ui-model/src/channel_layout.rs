//! The server's channel layout as the settings and the sidebar edit it (`lib/channel-layout.ts`): channels outside any
//! category, and categories holding channels of either kind, top first. The engine keeps one layout per server
//! (`Engine::set_channel_layout`); a server with none shows two built-in groups, Text channels and Voice channels,
//! which become real categories the first time someone arranges the channels. Every function is pure: it takes
//! entries and returns new ones.

/// The key of the built-in Text channels group, before the server has a layout.
pub const VIRTUAL_TEXT: &str = "virtual:text";
/// The key of the built-in Voice channels group.
pub const VIRTUAL_VOICE: &str = "virtual:voice";
/// The prefix of a category made here that the engine has not named yet.
pub const LOCAL: &str = "new:";
/// The longest category name, in characters.
pub const MAX_CATEGORY_NAME: usize = 64;
/// The most categories a server has.
pub const MAX_CATEGORIES: usize = 50;

/// One top-level entry of a layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Channel(String),
    Category(Category),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    /// The engine's id (32 hex digits), or a local key ([`VIRTUAL_TEXT`], [`VIRTUAL_VOICE`], `new:<n>`).
    pub id: String,
    pub name: String,
    pub collapsed: bool,
    pub channels: Vec<String>,
}

/// A channel as [`layout_of`] needs it.
pub struct ChannelRef<'a> {
    pub id: &'a str,
    pub voice: bool,
}

/// Whether a category key never reached the engine (a built-in group or one made here).
pub fn is_local(id: &str) -> bool {
    id.is_empty() || id.starts_with(LOCAL) || id.starts_with("virtual:")
}

/// The entries to show: the server's layout, or the two built-in groups when it has none.
pub fn layout_of<'a>(layout: Option<Vec<Entry>>, channels: impl IntoIterator<Item = ChannelRef<'a>>) -> Vec<Entry> {
    if let Some(layout) = layout {
        return layout;
    }
    let (mut text, mut voice) = (Vec::new(), Vec::new());
    for c in channels {
        if c.voice { voice.push(c.id.to_string()) } else { text.push(c.id.to_string()) }
    }
    vec![
        Entry::Category(Category { id: VIRTUAL_TEXT.into(), name: "Text channels".into(), collapsed: false, channels: text }),
        Entry::Category(Category { id: VIRTUAL_VOICE.into(), name: "Voice channels".into(), collapsed: false, channels: voice }),
    ]
}

/// Every channel top to bottom, categories opened in place.
pub fn flatten(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|e| match e {
            Entry::Channel(id) => vec![id.clone()],
            Entry::Category(c) => c.channels.clone(),
        })
        .collect()
}

/// Where a channel is: its category's key (`None` outside any) and its place there.
pub fn place_of(entries: &[Entry], channel: &str) -> Option<(Option<String>, usize)> {
    for (i, e) in entries.iter().enumerate() {
        match e {
            Entry::Channel(id) if id == channel => return Some((None, i)),
            Entry::Category(c) => {
                if let Some(at) = c.channels.iter().position(|x| x == channel) {
                    return Some((Some(c.id.clone()), at));
                }
            }
            Entry::Channel(_) => {}
        }
    }
    None
}

/// The layout without `channel`, wherever it was.
pub fn without_channel(entries: &[Entry], channel: &str) -> Vec<Entry> {
    entries
        .iter()
        .filter(|e| !matches!(e, Entry::Channel(id) if id == channel))
        .map(|e| match e {
            Entry::Category(c) => {
                Entry::Category(Category { channels: c.channels.iter().filter(|x| *x != channel).cloned().collect(), ..c.clone() })
            }
            other => other.clone(),
        })
        .collect()
}

/// `channel` moved into `category` (`None` for outside any) at `index` of that list. At the top level the index counts
/// the top-level entries, categories included, after the channel is taken out.
pub fn move_channel(entries: &[Entry], channel: &str, category: Option<&str>, index: usize) -> Vec<Entry> {
    let mut rest = without_channel(entries, channel);
    match category {
        None => {
            let at = index.min(rest.len());
            rest.insert(at, Entry::Channel(channel.to_string()));
        }
        Some(key) => {
            for e in &mut rest {
                if let Entry::Category(c) = e {
                    if c.id == key {
                        let at = index.min(c.channels.len());
                        c.channels.insert(at, channel.to_string());
                    }
                }
            }
        }
    }
    rest
}

/// A category moved to `index` of the top level, counted after it is taken out.
pub fn move_category(entries: &[Entry], category: &str, index: usize) -> Vec<Entry> {
    let Some(at) = entries.iter().position(|e| matches!(e, Entry::Category(c) if c.id == category)) else {
        return entries.to_vec();
    };
    let mut out = entries.to_vec();
    let moved = out.remove(at);
    let to = index.min(out.len());
    out.insert(to, moved);
    out
}

/// One step up (`up`) or down for a channel, through every place it can be: within its category, out of it at either
/// end, and into the category next to it. `None` at the very top or bottom.
pub fn step_channel(entries: &[Entry], channel: &str, up: bool) -> Option<Vec<Entry>> {
    let (category, index) = place_of(entries, channel)?;
    if let Some(key) = category {
        let top = entries.iter().position(|e| matches!(e, Entry::Category(c) if c.id == key))?;
        let Entry::Category(cat) = &entries[top] else { return None };
        if up && index > 0 {
            return Some(move_channel(entries, channel, Some(&key), index - 1));
        }
        if !up && index + 1 < cat.channels.len() {
            return Some(move_channel(entries, channel, Some(&key), index + 1));
        }
        // Out of the category: just above it, or just below it.
        return Some(move_channel(entries, channel, None, if up { top } else { top + 1 }));
    }
    let neighbour = if up { index.checked_sub(1).and_then(|i| entries.get(i)) } else { entries.get(index + 1) }?;
    match neighbour {
        // Into the category next to it: at its end from below, at its start from above.
        Entry::Category(c) => Some(move_channel(entries, channel, Some(&c.id), if up { c.channels.len() } else { 0 })),
        Entry::Channel(_) => Some(move_channel(entries, channel, None, if up { index - 1 } else { index + 1 })),
    }
}

/// One step up or down for a category among the top-level entries. `None` at either end.
pub fn step_category(entries: &[Entry], category: &str, up: bool) -> Option<Vec<Entry>> {
    let at = entries.iter().position(|e| matches!(e, Entry::Category(c) if c.id == category))?;
    let to = if up { at.checked_sub(1)? } else { at + 1 };
    if to >= entries.len() {
        return None;
    }
    Some(move_category(entries, category, to))
}

/// A new, empty category at the end, under the local key `new:<seq>` until the engine names it.
pub fn add_category(entries: &[Entry], name: &str, seq: u64) -> Vec<Entry> {
    let mut out = entries.to_vec();
    out.push(Entry::Category(Category { id: format!("{LOCAL}{seq}"), name: name.trim().into(), collapsed: false, channels: Vec::new() }));
    out
}

pub fn rename_category(entries: &[Entry], category: &str, name: &str) -> Vec<Entry> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Category(c) if c.id == category => Entry::Category(Category { name: name.trim().into(), ..c.clone() }),
            other => other.clone(),
        })
        .collect()
}

/// A deleted category's channels stay, outside any category, where the category was.
pub fn delete_category(entries: &[Entry], category: &str) -> Vec<Entry> {
    entries
        .iter()
        .flat_map(|e| match e {
            Entry::Category(c) if c.id == category => c.channels.iter().cloned().map(Entry::Channel).collect(),
            other => vec![other.clone()],
        })
        .collect()
}

/// The categories, for a "Move to category" menu.
pub fn categories_of(entries: &[Entry]) -> Vec<&Category> {
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::Category(c) => Some(c),
            Entry::Channel(_) => None,
        })
        .collect()
}

/// A channel just made goes at the end of `category`, when the server has a layout and holds it.
pub fn place_new(entries: &[Entry], channel: &str, category: &str) -> Option<Vec<Entry>> {
    let cat = categories_of(entries).into_iter().find(|c| c.id == category)?;
    Some(move_channel(entries, channel, Some(category), cat.channels.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(id: &str, channels: &[&str]) -> Entry {
        Entry::Category(Category { id: id.into(), name: id.to_uppercase(), collapsed: false, channels: channels.iter().map(|s| s.to_string()).collect() })
    }
    fn ch(id: &str) -> Entry {
        Entry::Channel(id.into())
    }
    /// `A[x,y]|#z` as the driver's `tree()` prints a layout.
    fn tree(e: &[Entry]) -> String {
        e.iter()
            .map(|e| match e {
                Entry::Channel(id) => format!("#{id}"),
                Entry::Category(c) => format!("{}[{}]", c.id, c.channels.join(",")),
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn no_layout_gives_the_two_built_in_groups() {
        let l = layout_of(None, [ChannelRef { id: "g", voice: false }, ChannelRef { id: "v", voice: true }, ChannelRef { id: "r", voice: false }]);
        assert_eq!(tree(&l), "virtual:text[g,r]|virtual:voice[v]");
        assert!(is_local(VIRTUAL_TEXT) && is_local("new:1") && !is_local("00ff"));
        assert_eq!(flatten(&l), ["g", "r", "v"]);
    }

    #[test]
    fn stepping_a_channel_crosses_category_bounds() {
        let l = vec![cat("a", &["x", "y"]), ch("z"), cat("b", &[])];
        let up = step_channel(&l, "x", true).expect("out of a, above it");
        assert_eq!(tree(&up), "#x|a[y]|#z|b[]");
        assert_eq!(step_channel(&up, "x", true), None, "already at the top");
        let back = step_channel(&up, "x", false).expect("into a at its start");
        assert_eq!(tree(&back), "a[x,y]|#z|b[]");
        let down = step_channel(&l, "y", false).expect("out of a, below it");
        assert_eq!(tree(&down), "a[x]|#y|#z|b[]");
        let into = step_channel(&l, "z", false).expect("into the empty category below");
        assert_eq!(tree(&into), "a[x,y]|b[z]");
        let from_below = step_channel(&l, "z", true).expect("into a at its end");
        assert_eq!(tree(&from_below), "a[x,y,z]|b[]");
    }

    #[test]
    fn categories_step_add_rename_and_delete_keeping_their_channels() {
        let l = vec![cat("a", &["x"]), cat("b", &["y"]), ch("z")];
        assert_eq!(tree(&step_category(&l, "b", true).unwrap()), "b[y]|a[x]|#z");
        assert_eq!(step_category(&l, "a", true), None);
        let added = add_category(&l, "  Projects ", 1);
        assert!(matches!(added.last(), Some(Entry::Category(c)) if c.id == "new:1" && c.name == "Projects" && c.channels.is_empty()));
        let renamed = rename_category(&l, "a", "Builds");
        assert!(matches!(&renamed[0], Entry::Category(c) if c.name == "Builds"));
        assert_eq!(tree(&delete_category(&l, "b")), "a[x]|#y|#z", "the channels stay where the category was");
        assert_eq!(categories_of(&l).len(), 2);
        assert_eq!(tree(&place_new(&l, "n", "a").unwrap()), "a[x,n]|b[y]|#z");
        assert_eq!(place_new(&l, "n", "nope"), None);
    }

    #[test]
    fn moves_clamp_their_index() {
        let l = vec![ch("x"), cat("a", &["y"])];
        assert_eq!(tree(&move_channel(&l, "x", Some("a"), 99)), "a[y,x]");
        assert_eq!(tree(&move_channel(&l, "y", None, 99)), "#x|a[]|#y");
        assert_eq!(place_of(&l, "y"), Some((Some("a".into()), 0)));
        assert_eq!(place_of(&l, "nope"), None);
    }
}
