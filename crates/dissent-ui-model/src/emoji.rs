//! The reaction picker's emoji, their search words and their `:shortcode:` names (a port of the web UI's
//! `lib/emoji.ts`), and the picker's search.

/// Each emoji with its search words.
pub const EMOJI: [(&str, &str); 32] = [
    ("👍", "thumbs up like yes"),
    ("👎", "thumbs down no"),
    ("\u{2764}\u{FE0F}", "heart love"),
    ("😂", "joy laugh lol"),
    ("😮", "open mouth wow surprised"),
    ("😢", "cry sad tear"),
    ("😡", "angry rage mad"),
    ("🎉", "party tada celebrate"),
    ("🔥", "fire hot lit"),
    ("👀", "eyes looking"),
    ("✅", "check done yes"),
    ("❌", "cross no wrong"),
    ("🙏", "pray thanks please"),
    ("👏", "clap applause"),
    ("💯", "hundred perfect"),
    ("🤔", "thinking hmm"),
    ("😍", "heart eyes love"),
    ("😅", "sweat smile phew"),
    ("🙌", "raised hands hooray"),
    ("🚀", "rocket ship launch"),
    ("⭐", "star favourite"),
    ("💡", "bulb idea"),
    ("🐛", "bug"),
    ("☕", "coffee tea"),
    ("🍕", "pizza food"),
    ("🎂", "cake birthday"),
    ("🤝", "handshake deal"),
    ("👋", "wave hello bye"),
    ("😎", "sunglasses cool"),
    ("🤷", "shrug dunno"),
    ("🫡", "salute ack"),
    ("✨", "sparkles shiny"),
];

/// The Discord-style name of each emoji, for the reaction submenu and the quick row.
pub const SHORTCODE: [(&str, &str); 33] = [
    ("👍", "thumbsup"),
    ("👎", "thumbsdown"),
    ("\u{2764}\u{FE0F}", "heart"),
    ("😂", "joy"),
    ("😮", "open_mouth"),
    ("😢", "cry"),
    ("😡", "rage"),
    ("🎉", "tada"),
    ("🔥", "fire"),
    ("👀", "eyes"),
    ("✅", "white_check_mark"),
    ("❌", "x"),
    ("🙏", "pray"),
    ("👏", "clap"),
    ("💯", "100"),
    ("🤔", "thinking"),
    ("😍", "heart_eyes"),
    ("😅", "sweat_smile"),
    ("🙌", "raised_hands"),
    ("🚀", "rocket"),
    ("⭐", "star"),
    ("💡", "bulb"),
    ("🐛", "bug"),
    ("☕", "coffee"),
    ("🍕", "pizza"),
    ("🎂", "birthday"),
    ("🤝", "handshake"),
    ("👋", "wave"),
    ("😎", "sunglasses"),
    ("🤷", "shrug"),
    ("🫡", "saluting_face"),
    ("✨", "sparkles"),
    ("😆", "laughing"),
];

/// ":thumbsup:", or the emoji itself when it has no name here.
pub fn shortcode_of(emoji: &str) -> String {
    match SHORTCODE.iter().find(|(e, _)| *e == emoji) {
        Some((_, name)) => format!(":{name}:"),
        None => emoji.to_string(),
    }
}

/// The picker's matches for a query: all for an empty one, else those whose words contain it (ignoring case and the
/// query's outer spaces) or that are the emoji typed.
pub fn search_emoji(query: &str) -> Vec<&'static str> {
    let q = crate::text::js_trim(query).to_lowercase();
    EMOJI.iter().filter(|(emoji, words)| q.is_empty() || words.contains(q.as_str()) || *emoji == q).map(|(e, _)| *e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcodes_name_emoji_and_leave_others() {
        assert_eq!(shortcode_of("👍"), ":thumbsup:");
        assert_eq!(shortcode_of("\u{2764}\u{FE0F}"), ":heart:");
        assert_eq!(shortcode_of("🦀"), "🦀");
    }

    #[test]
    fn search_matches_words_and_the_emoji() {
        assert_eq!(search_emoji("").len(), EMOJI.len());
        assert_eq!(search_emoji(" LOVE "), ["\u{2764}\u{FE0F}", "😍"]);
        assert_eq!(search_emoji("🔥"), ["🔥"]);
        assert!(search_emoji("zzz").is_empty());
    }
}
