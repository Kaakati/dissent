//! Text emoticons such as `:D` or `<3`, turned into emoji as Discord does (a port of the web UI's `lib/emoticons.ts`):
//! in the composer, so the message is sent with the emoji and every reader sees it. Only a whole emoticon converts: one
//! at the start of the text or after whitespace, and before whitespace, punctuation or the end. Code, links and words
//! are left as they are, and a backslash before an emoticon keeps it as typed.

use crate::text::{byte_of_char, char_of_byte, chars, is_ascii_word, is_js_space, starts_at};

/// The emoticons and their emoji, in the web UI's order. Longer forms are tried first, so `>:(`
/// wins over `:(` and `:-)` over `:)`.
pub const EMOTICONS: [(&str, &str); 24] = [
    (":)", "🙂"),
    (":-)", "🙂"),
    (":(", "🙁"),
    (":-(", "🙁"),
    (":D", "😄"),
    (":-D", "😄"),
    (";)", "😉"),
    (";-)", "😉"),
    (":P", "😛"),
    (":p", "😛"),
    (":-P", "😛"),
    (":O", "😮"),
    (":o", "😮"),
    (":'(", "😢"),
    ("<3", "\u{2764}\u{FE0F}"),
    ("</3", "💔"),
    (":|", "😐"),
    (":/", "😕"),
    ("XD", "😆"),
    ("8)", "😎"),
    (">:(", "😠"),
    (":*", "😘"),
    ("^_^", "😊"),
    ("-_-", "😑"),
];

/// The emoticons longest first; equal lengths keep the table's order.
fn by_length() -> Vec<(Vec<char>, &'static str, &'static str)> {
    let mut list: Vec<_> = EMOTICONS.iter().map(|&(e, emoji)| (chars(e), e, emoji)).collect();
    list.sort_by_key(|e| std::cmp::Reverse(e.0.len()));
    list
}

// What may follow an emoticon: whitespace, or punctuation that ends a sentence or a clause.
fn is_after(c: char) -> bool {
    is_js_space(c) || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}' | '"' | '\'' | '…')
}

// The parts of the text that are never converted: fenced code blocks, inline code, and links. An unclosed fence runs
// to the end and an unclosed backtick to the end of its line, so a code block still being typed is left alone.
fn protected_ranges(s: &[char]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let fence = ['`', '`', '`'];

    // /```[\s\S]*?(```|$)/g
    let mut p = 0;
    while let Some(k) = (p..s.len()).find(|&k| starts_at(s, k, &fence)) {
        let end = (k + 3..s.len()).find(|&j| starts_at(s, j, &fence)).map_or(s.len(), |j| j + 3);
        out.push((k, end));
        p = end.max(k + 1);
    }

    // /`[^`\n]*(`|$)/gm, skipping matches that start inside a fence.
    let fences = out.clone();
    let mut p = 0;
    while let Some(k) = (p..s.len()).find(|&k| s[k] == '`') {
        let mut j = k + 1;
        while j < s.len() && s[j] != '`' && s[j] != '\n' {
            j += 1;
        }
        let end = if j < s.len() && s[j] == '`' { j + 1 } else { j };
        if !fences.iter().any(|&(a, b)| k >= a && k < b) {
            out.push((k, end));
        }
        p = end;
    }

    // /\b[a-z][a-z0-9+.-]*:\/\/\S+|\bwww\.\S+/gi
    let mut p = 0;
    while p < s.len() {
        match link_at(s, p) {
            Some(end) => {
                out.push((p, end));
                p = end;
            }
            None => p += 1,
        }
    }
    out
}

fn non_space_run(s: &[char], from: usize) -> Option<usize> {
    let end = (from..s.len()).find(|&j| is_js_space(s[j])).unwrap_or(s.len());
    (end > from).then_some(end)
}

fn link_at(s: &[char], k: usize) -> Option<usize> {
    if k > 0 && is_ascii_word(s[k - 1]) {
        return None;
    }
    if s[k].is_ascii_alphabetic() {
        let mut j = k + 1;
        while j < s.len() && (s[j].is_ascii_alphanumeric() || matches!(s[j], '+' | '.' | '-')) {
            j += 1;
        }
        if starts_at(s, j, &[':', '/', '/']) {
            if let Some(end) = non_space_run(s, j + 3) {
                return Some(end);
            }
        }
    }
    let www = s.len() >= k + 4 && s[k..k + 4].iter().collect::<String>().eq_ignore_ascii_case("www.");
    if www {
        return non_space_run(s, k + 4);
    }
    None
}

// A list number such as "8) item" at the start of a line is a list, not 😎.
fn is_list_number(s: &[char], i: usize, emoticon: &str) -> bool {
    emoticon == "8)" && (i == 0 || s[i - 1] == '\n') && s.get(i + 2) == Some(&' ')
}

/// Converts the emoticons in `text`. With `keep_escapes` (while typing), an escaped emoticon keeps its backslash, so the
/// send can still see it. Without it (the send), the backslash goes and the emoticon is sent as typed.
pub fn convert_emoticons(text: &str, keep_escapes: bool) -> String {
    let s = chars(text);
    let ranges = protected_ranges(&s);
    let is_protected = |i: usize| ranges.iter().any(|&(a, b)| i >= a && i < b);
    let table = by_length();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < s.len() {
        let after_space = i == 0 || is_js_space(s[i - 1]);
        let escaped = s[i] == '\\' && after_space;
        let at = if escaped { i + 1 } else { i };
        if (after_space || escaped) && !is_protected(i) {
            let found = table.iter().find(|(e, _, _)| {
                starts_at(&s, at, e) && (at + e.len() == s.len() || is_after(s[at + e.len()]))
            });
            if let Some((e, name, emoji)) = found {
                if !is_list_number(&s, at, name) {
                    if escaped {
                        if keep_escapes {
                            out.push('\\');
                        }
                        out.push_str(name);
                    } else {
                        out.push_str(emoji);
                    }
                    i = at + e.len();
                    continue;
                }
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// The live conversion while typing: once a whitespace character is typed, the emoticons in the text before the caret
/// become emoji. Returns the new text and caret (byte offsets), or `None` when nothing changes. Only an insertion
/// converts (`inserted`), so deleting back over an emoji never turns it into something else. Escapes are kept.
pub fn convert_while_typing(value: &str, caret: usize, inserted: bool) -> Option<(String, usize)> {
    let before = value[..caret].chars().next_back()?;
    if !inserted || !is_js_space(before) {
        return None;
    }
    let head = &value[..caret];
    let converted = convert_emoticons(head, true);
    if converted == head {
        return None;
    }
    let caret = converted.len();
    Some((converted + &value[head.len()..], caret))
}

/// [`convert_while_typing`] for a caret counted in chars, as some text editors count it.
pub fn convert_while_typing_chars(value: &str, caret: usize, inserted: bool) -> Option<(String, usize)> {
    let (text, at) = convert_while_typing(value, byte_of_char(value, caret), inserted)?;
    let chars = char_of_byte(&text, at);
    Some((text, chars))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(s: &str) -> String {
        convert_emoticons(s, false)
    }

    #[test]
    fn every_emoticon_converts_on_its_own() {
        for (emoticon, emoji) in EMOTICONS {
            assert_eq!(conv(emoticon), emoji, "{emoticon}");
        }
    }

    #[test]
    fn whole_emoticons_convert_at_start_after_space_and_before_punctuation_or_end() {
        let cases = [
            (":D hi", "😄 hi"),
            ("hi :P", "hi 😛"),
            ("ok :).", "ok 🙂."),
            ("sad :(, really", "sad 🙁, really"),
            ("wow :O!", "wow 😮!"),
            ("love <3 you", "love \u{2764}\u{FE0F} you"),
            ("line one\n:D", "line one\n😄"),
            ("angry >:( now", "angry 😠 now"),
            ("tears :'( here", "tears 😢 here"),
            ("ha XD", "ha 😆"),
            ("cool 8) yes", "cool 😎 yes"),
            ("hmm :/ ok", "hmm 😕 ok"),
            ("two :D :P", "two 😄 😛"),
            ("> :D quoted", "> 😄 quoted"),
        ];
        for (input, expected) in cases {
            assert_eq!(conv(input), expected, "{input}");
        }
    }

    #[test]
    fn emoticons_inside_words_numbers_links_and_code_stay() {
        let unchanged = [
            "meet at 10:30",
            "a:b",
            "std::path::Path",
            "x:D2",
            ":D2 is a part number",
            "see https://example.com/a",
            "go to dissent://invite/abc:D",
            "http://x.org :/path",
            "www.example.com/:D",
            "the `:D` face",
            "run `a :P b` here",
            "```\n:D\n```",
            "```js\nconst a = 1; // :)\n",
            "**:D**",
            "[:D](https://x.org)",
            "XDA developers",
            "mail me:D",
            "@maya:D",
            "#general:)",
            "<30 people",
        ];
        for text in unchanged {
            assert_eq!(conv(text), text, "{text}");
        }
    }

    #[test]
    fn a_list_number_at_line_start_stays_a_list() {
        assert_eq!(conv("7) seven\n8) eight"), "7) seven\n8) eight");
        assert_eq!(conv("that was 8)"), "that was 😎");
    }

    #[test]
    fn a_backslash_keeps_an_emoticon_and_the_send_drops_it() {
        assert_eq!(conv("\\:D hi"), ":D hi");
        assert_eq!(conv("say \\<3"), "say <3");
        assert_eq!(convert_emoticons("say \\:D", true), "say \\:D");
        // While typing the backslash stays, so the send still sees it and keeps the emoticon.
        assert_eq!(conv(&convert_emoticons("say \\:D :D", true)), "say :D 😄");
    }

    #[test]
    fn converting_twice_changes_nothing_more() {
        let once = conv(":D and :P and `:)`");
        assert_eq!(conv(&once), once);
    }

    #[test]
    fn while_typing_a_space_converts_before_the_caret() {
        // ":P " typed: the caret after the space. Carets are byte offsets ("😛" is 4 bytes; the web UI's 3 was UTF-16).
        assert_eq!(convert_while_typing(":P ", 3, true), Some(("😛 ".into(), 5)));
        // The text after the caret is left alone, even an emoticon in it.
        assert_eq!(convert_while_typing(":D  :P", 3, true), Some(("😄  :P".into(), 5)));
        // No whitespace just before the caret, a deletion, or nothing to convert: no change.
        assert_eq!(convert_while_typing(":P", 2, true), None);
        assert_eq!(convert_while_typing(":P ", 3, false), None);
        assert_eq!(convert_while_typing("hello ", 6, true), None);
        // An escape keeps its backslash while typing.
        assert_eq!(convert_while_typing("\\:D ", 4, true), None);
        assert_eq!(convert_while_typing("", 0, true), None);
    }

    #[test]
    fn while_typing_with_char_carets() {
        assert_eq!(convert_while_typing_chars(":P ", 3, true), Some(("😛 ".into(), 2)));
    }
}
