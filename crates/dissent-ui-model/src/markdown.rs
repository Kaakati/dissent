//! Discord's chat markdown, read into a tree (a port of the web UI's `lib/markdown.ts`). The message text stays plain on
//! the wire; this only decides how it is shown. It builds data, never markup: raw HTML in a message is text.
//!
//! Syntax follows Discord's "Markdown Text 101": bold, italic, underline, strikethrough, spoilers, headers, subtext,
//! masked links, lists, inline and fenced code, block quotes, and backslash escapes.
//!
//! Mentions are not part of the tree: the renderer splits each [`Inline::Text`] run with
//! [`crate::mentions::split_mentions`], as the web UI's text renderer does, so a pill shows inside formatted text too.
//! A text run keeps its line breaks (`\n`), which the renderer shows as breaks.

use std::collections::HashMap;
use std::sync::Arc;

use crate::text::{
    chars, index_of, is_ascii_word, is_js_space, is_letter_or_number, is_line_terminator, js_trim, starts_at, string,
};

/// Inline markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Plain text, possibly with line breaks.
    Text(String),
    /// A bare http or https link found in plain text.
    Url(String),
    /// Inline code: nothing inside it is markup.
    Code(String),
    /// A masked link `[label](https://...)`. Before opening it, check [`mismatched_host`] with the label's plain text.
    Link { href: String, label: Vec<Inline> },
    Em(Vec<Inline>),
    Strong(Vec<Inline>),
    Underline(Vec<Inline>),
    Strike(Vec<Inline>),
    /// Hidden until pressed. Revealing is one way.
    Spoiler(Vec<Inline>),
}

/// One item of a list, with the lists nested under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub inline: Vec<Inline>,
    pub children: Vec<Block>,
}

/// A block of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Para(Vec<Inline>),
    /// `# `, `## ` or `### `: level 1 to 3.
    Heading { level: u8, inline: Vec<Inline> },
    /// `-# small print`.
    Subtext(Vec<Inline>),
    Quote(Vec<Block>),
    List { ordered: bool, items: Vec<ListItem> },
    /// A fenced block. `lang` is the fence's word as written (empty for none); see [`crate::code_highlight`].
    Code { lang: String, text: String },
}

// ASCII punctuation, the characters a backslash can escape.
fn is_punct(c: Option<&char>) -> bool {
    matches!(c, Some(c) if c.is_ascii_punctuation())
}

// Whether the character at `index` is preceded by an odd number of backslashes, so it is escaped.
fn escaped(s: &[char], index: usize) -> bool {
    s[..index].iter().rev().take_while(|&&c| c == '\\').count() % 2 == 1
}

// The first unescaped `delim` at or after `from`.
fn closer_at(s: &[char], delim: &[char], from: usize) -> Option<usize> {
    let mut j = index_of(s, delim, from);
    while let Some(k) = j {
        if !escaped(s, k) {
            break;
        }
        j = index_of(s, delim, k + 1);
    }
    j
}

/// The bare links in `s`, as `\bhttps?:\/\/[^\s<>"']+` finds them: (start, end) char ranges, in order.
pub(crate) fn url_ranges(s: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if let Some(end) = url_at(s, i) {
            out.push((i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

// The end of a bare link starting at `i`, if one does.
fn url_at(s: &[char], i: usize) -> Option<usize> {
    if i > 0 && is_ascii_word(s[i - 1]) {
        return None;
    }
    ["https://", "http://"].into_iter().find_map(|scheme| {
        let scheme = chars(scheme);
        if !starts_at(s, i, &scheme) {
            return None;
        }
        let from = i + scheme.len();
        let mut end = from;
        while end < s.len() && !is_js_space(s[end]) && !matches!(s[end], '<' | '>' | '"' | '\'') {
            end += 1;
        }
        (end > from).then_some(end)
    })
}

// Plain text, with bare links split out as links.
fn text_nodes(text: &[char], in_link: bool, out: &mut Vec<Inline>) {
    if in_link {
        out.push(Inline::Text(string(text)));
        return;
    }
    let mut last = 0;
    for (start, end) in url_ranges(text) {
        if start > last {
            out.push(Inline::Text(string(&text[last..start])));
        }
        out.push(Inline::Url(string(&text[start..end])));
        last = end;
    }
    if last < text.len() {
        out.push(Inline::Text(string(&text[last..])));
    }
}

#[derive(Clone, Copy)]
enum Pair {
    StrongEm,
    Strong,
    Underline,
    Strike,
    Spoiler,
    EmStar,
    EmUnderscore,
}

// Emphasis and the other paired markers, longest first, so `***` wins over `**` and `**` over `*`.
const PAIRS: [(&str, Pair, bool); 7] = [
    ("***", Pair::StrongEm, false),
    ("**", Pair::Strong, false),
    ("__", Pair::Underline, true),
    ("~~", Pair::Strike, false),
    ("||", Pair::Spoiler, false),
    ("*", Pair::EmStar, false),
    ("_", Pair::EmUnderscore, true),
];

fn make(pair: Pair, c: Vec<Inline>) -> Inline {
    match pair {
        Pair::StrongEm => Inline::Strong(vec![Inline::Em(c)]),
        Pair::Strong => Inline::Strong(c),
        Pair::Underline => Inline::Underline(c),
        Pair::Strike => Inline::Strike(c),
        Pair::Spoiler => Inline::Spoiler(c),
        Pair::EmStar | Pair::EmUnderscore => Inline::Em(c),
    }
}

/// Inline markup. `in_link` is set inside a masked link's label, where bare links are not split out again.
pub fn parse_inline(s: &str, in_link: bool) -> Vec<Inline> {
    inline_of(&chars(s), in_link)
}

fn inline_of(s: &[char], in_link: bool) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut buf: Vec<char> = Vec::new();
    let flush = |buf: &mut Vec<char>, out: &mut Vec<Inline>| {
        if !buf.is_empty() {
            text_nodes(buf, in_link, out);
            buf.clear();
        }
    };
    let mut i = 0;
    'scan: while i < s.len() {
        let c = s[i];

        // A backslash before punctuation shows that character, with no markup.
        if c == '\\' && is_punct(s.get(i + 1)) {
            buf.push(s[i + 1]);
            i += 2;
            continue;
        }

        // Inline code: a run of backticks closed by a run of the same length. Nothing inside it is read as markup.
        if c == '`' {
            let mut n = 0;
            while s.get(i + n) == Some(&'`') {
                n += 1;
            }
            let fence = vec!['`'; n];
            let mut j = index_of(s, &fence, i + n);
            while let Some(k) = j {
                if s.get(k + n) != Some(&'`') {
                    break;
                }
                j = index_of(s, &fence, k + n + 1);
            }
            if let Some(j) = j {
                flush(&mut buf, &mut out);
                out.push(Inline::Code(string(&s[i + n..j])));
                i = j + n;
            } else {
                buf.extend_from_slice(&fence);
                i += n;
            }
            continue;
        }

        // Masked link: [label](https://...). Only http and https addresses make a link; anything else is shown as written.
        if c == '[' {
            if let Some(close) = index_of(s, &[']'], i + 1) {
                if s.get(close + 1) == Some(&'(') {
                    let end = index_of(s, &[')'], close + 2);
                    let href = match end {
                        Some(end) => js_trim(&string(&s[close + 2..end])).to_string(),
                        None => String::new(),
                    };
                    let label = &s[i + 1..close];
                    if !js_trim(&string(label)).is_empty() && safe_href(&href).is_some() {
                        flush(&mut buf, &mut out);
                        out.push(Inline::Link { href, label: inline_of(label, true) });
                        // safe_href passed, so the address was found and `end` is set.
                        i = end.map_or(s.len(), |e| e + 1);
                        continue;
                    }
                }
            }
            buf.push(c);
            i += 1;
            continue;
        }

        // Paired markers. The content is read as markup too, so `**_both_**` and `~~**x**~~` nest.
        for (delim, pair, word) in PAIRS {
            let delim = chars(delim);
            if !starts_at(s, i, &delim) {
                continue;
            }
            let start = i + delim.len();
            let close = match closer_at(s, &delim, start) {
                Some(close) if close > start => close,
                _ => continue,
            };
            // A single marker opens only before a non-space and closes only after one.
            if (delim.len() == 1 || matches!(pair, Pair::Underline)) && (is_js_space(s[start]) || is_js_space(s[close - 1])) {
                continue;
            }
            // Underscores inside a word (snake_case) are not markup.
            let before = i.checked_sub(1).map(|k| s[k]);
            let after = s.get(close + delim.len()).copied();
            if word && (before.is_some_and(is_letter_or_number) || after.is_some_and(is_letter_or_number)) {
                continue;
            }
            flush(&mut buf, &mut out);
            out.push(make(pair, inline_of(&s[start..close], in_link)));
            i = close + delim.len();
            continue 'scan;
        }

        buf.push(c);
        i += 1;
    }
    flush(&mut buf, &mut out);
    out
}

/// The address when it is http or https (any case), else `None`.
pub fn safe_href(href: &str) -> Option<&str> {
    let lower = href.get(..8).map(str::to_ascii_lowercase).unwrap_or_default();
    let rest = if lower.starts_with("https://") {
        &href[8..]
    } else if lower.starts_with("http://") {
        &href[7..]
    } else {
        return None;
    };
    let ok = !rest.is_empty() && rest.chars().all(|c| !is_js_space(c) && !matches!(c, '<' | '>' | '"' | '\''));
    ok.then_some(href)
}

// The text after `prefix`, when the rest of the line has no character `.` would refuse (the regexes end in `(.*)$`).
fn rest_of_line<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(prefix)?;
    (!rest.chars().any(is_line_terminator)).then_some(rest)
}

// `^(#{1,3}) (.*)$`
fn heading_of(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|&c| c == '#').count();
    if !(1..=3).contains(&hashes) {
        return None;
    }
    rest_of_line(&line[hashes..], " ").map(|rest| (hashes as u8, rest))
}

// `^-# (.*)$`
fn subtext_of(line: &str) -> Option<&str> {
    rest_of_line(line, "-# ")
}

// `^```(\S*)\s*$`
fn fence_of(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("```")?;
    let word_end = rest.find(is_js_space).unwrap_or(rest.len());
    rest[word_end..].chars().all(is_js_space).then_some(&rest[..word_end])
}

struct Item<'a> {
    indent: usize,
    ordered: bool,
    text: &'a str,
}

// `^( *)([-*]|\d+\.) (.*)$`
fn item_of(line: &str) -> Option<Item<'_>> {
    let indent = line.chars().take_while(|&c| c == ' ').count();
    let rest = &line[indent..];
    let (ordered, after) = if let Some(after) = rest.strip_prefix('-').or_else(|| rest.strip_prefix('*')) {
        (false, after)
    } else {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        (true, rest[digits..].strip_prefix('.')?)
    };
    let text = rest_of_line(after, " ")?;
    Some(Item { indent, ordered, text })
}

// A list starting at `start`. Items indented under an item become that item's children.
fn parse_list(lines: &[&str], start: usize) -> (Block, usize) {
    let first = item_of(lines[start]).expect("a list starts at an item");
    let base = first.indent;
    let mut items = Vec::new();
    let mut i = start;
    while i < lines.len() {
        let Some(item) = item_of(lines[i]) else { break };
        if item.indent < base || (item.indent == base && item.ordered != first.ordered) || item.indent > base {
            break;
        }
        let mut entry = ListItem { inline: parse_inline(item.text, false), children: Vec::new() };
        i += 1;
        if i < lines.len() && item_of(lines[i]).is_some_and(|child| child.indent > base) {
            let (nested, next) = parse_list(lines, i);
            entry.children.push(nested);
            i = next;
        }
        items.push(entry);
    }
    (Block::List { ordered: first.ordered, items }, i)
}

// Whether a line starts a block of its own, so a paragraph ends before it.
fn starts_block(line: &str) -> bool {
    heading_of(line).is_some()
        || subtext_of(line).is_some()
        || line.starts_with('>')
        || item_of(line).is_some()
        || fence_of(line).is_some()
}

fn parse_lines(lines: &[&str]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];

        if js_trim(line).is_empty() {
            i += 1;
            continue;
        }

        if let Some(lang) = fence_of(line) {
            if let Some(close) = lines[i + 1..].iter().position(|l| *l == "```") {
                let close = i + 1 + close;
                blocks.push(Block::Code { lang: lang.to_string(), text: lines[i + 1..close].join("\n") });
                i = close + 1;
                continue;
            }
        }

        if let Some((level, text)) = heading_of(line) {
            blocks.push(Block::Heading { level, inline: parse_inline(text, false) });
            i += 1;
            continue;
        }

        if let Some(text) = subtext_of(line) {
            blocks.push(Block::Subtext(parse_inline(text, false)));
            i += 1;
            continue;
        }

        if line.starts_with('>') {
            // A quote is the run of `>` lines. The `>>> ` form quotes the rest of the message, in the caller.
            let mut quoted = Vec::new();
            while i < lines.len() && lines[i].starts_with('>') {
                let rest = &lines[i][1..];
                quoted.push(rest.strip_prefix(' ').unwrap_or(rest));
                i += 1;
            }
            blocks.push(Block::Quote(parse_lines(&quoted)));
            continue;
        }

        if item_of(line).is_some() {
            let (list, next) = parse_list(lines, i);
            blocks.push(list);
            i = next;
            continue;
        }

        // A paragraph runs until a blank line or the start of another block.
        let mut para = vec![line];
        i += 1;
        while i < lines.len() && !js_trim(lines[i]).is_empty() && !starts_block(lines[i]) {
            para.push(lines[i]);
            i += 1;
        }
        blocks.push(Block::Para(parse_inline(&para.join("\n"), false)));
    }
    blocks
}

/// The blocks of a message. A `>>> ` line quotes everything after it.
pub fn parse_blocks(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(at) = lines.iter().position(|l| l.starts_with(">>> ") || *l == ">>>") else {
        return parse_lines(&lines);
    };
    let mut blocks = parse_lines(&lines[..at]);
    let mut rest = vec![lines[at].get(4..).unwrap_or("")];
    rest.extend_from_slice(&lines[at + 1..]);
    blocks.push(Block::Quote(parse_lines(&rest)));
    blocks
}

/// The most parses a [`MarkdownCache`] keeps before it starts over.
pub const MAX_CACHE: usize = 500;

/// Parses by text, so the same text is read once. Cleared whole when it reaches [`MAX_CACHE`] entries, as the web UI's.
#[derive(Debug, Default)]
pub struct MarkdownCache {
    parsed: HashMap<String, Arc<[Block]>>,
}

impl MarkdownCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// The blocks of `text`, from the cache when it was parsed before.
    pub fn parse(&mut self, text: &str) -> Arc<[Block]> {
        if let Some(hit) = self.parsed.get(text) {
            return hit.clone();
        }
        let blocks: Arc<[Block]> = parse_blocks(text).into();
        if self.parsed.len() >= MAX_CACHE {
            self.parsed.clear();
        }
        self.parsed.insert(text.to_string(), blocks.clone());
        blocks
    }

    pub fn len(&self) -> usize {
        self.parsed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parsed.is_empty()
    }
}

/// The text of inline nodes, with the markers gone.
pub fn inline_plain(nodes: &[Inline]) -> String {
    let mut out = String::new();
    for n in nodes {
        match n {
            Inline::Text(t) | Inline::Url(t) | Inline::Code(t) => out.push_str(t),
            Inline::Link { label, .. } => out.push_str(&inline_plain(label)),
            Inline::Em(c) | Inline::Strong(c) | Inline::Underline(c) | Inline::Strike(c) | Inline::Spoiler(c) => {
                out.push_str(&inline_plain(c))
            }
        }
    }
    out
}

fn block_plain(blocks: &[Block], out: &mut Vec<String>) {
    for b in blocks {
        match b {
            Block::Para(inline) | Block::Heading { inline, .. } | Block::Subtext(inline) => out.push(inline_plain(inline)),
            Block::Quote(inner) => block_plain(inner, out),
            Block::List { items, .. } => {
                for item in items {
                    out.push(inline_plain(&item.inline));
                    block_plain(&item.children, out);
                }
            }
            Block::Code { text, .. } => out.push(text.clone()),
        }
    }
}

/// The message as plain text: markers gone, link labels and code kept. For notifications and the sidebar preview.
pub fn markdown_plain(text: &str) -> String {
    let mut lines = Vec::new();
    block_plain(&parse_blocks(text), &mut lines);
    lines.join("\n")
}

/// Whether `text` ends inside a fenced code block: an odd number of ``` fences. The composer's Enter then adds a line
/// instead of sending, as Discord's does.
pub fn open_fence(text: &str) -> bool {
    text.matches("```").count() % 2 == 1
}

/// A text with a selection, as [`wrap_selection`] returns it. Offsets are UTF-8 byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrapped {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

/// Wraps the selection `[start, end)` (byte offsets on char boundaries) in `marker`, or puts an empty pair at the caret.
/// The selection stays on the same words, so a second press wraps them again.
pub fn wrap_selection(text: &str, start: usize, end: usize, marker: &str) -> Wrapped {
    Wrapped {
        text: format!("{}{marker}{}{marker}{}", &text[..start], &text[start..end], &text[end..]),
        start: start + marker.len(),
        end: end + marker.len(),
    }
}

fn starts_with_http(s: &str) -> bool {
    let lower = s.get(..8).map(str::to_ascii_lowercase).or_else(|| s.get(..7).map(str::to_ascii_lowercase));
    lower.is_some_and(|l| l.starts_with("https://") || l.starts_with("http://"))
}

// `^[\w-]+(\.[\w-]+)+(\/\S*)?$`: a bare domain, possibly with a path.
fn looks_like_domain(s: &str) -> bool {
    let (host, path) = match s.find('/') {
        Some(k) => (&s[..k], Some(&s[k..])),
        None => (s, None),
    };
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| is_ascii_word(c) || c == '-'))
        && path.is_none_or(|p| !p.chars().any(is_js_space))
}

// `URL.host`: the host name, with the port when it is not the scheme's default.
fn host_of(url: &url::Url) -> String {
    let host = url.host_str().unwrap_or("");
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    }
}

/// The host of a link whose label is itself a link, when it differs from its address: a link that says one site and
/// goes to another should be confirmed before it opens. `None` when the label is not a link or both go to the same host.
pub fn mismatched_host(label: &str, href: &str) -> Option<String> {
    let shown = js_trim(label);
    let has_scheme = starts_with_http(shown);
    if !has_scheme && !looks_like_domain(shown) {
        return None;
    }
    let target = url::Url::parse(href).ok()?;
    let text = if has_scheme { url::Url::parse(shown) } else { url::Url::parse(&format!("https://{shown}")) }.ok()?;
    let (shown_host, target_host) = (host_of(&text), host_of(&target));
    (shown_host != target_host).then_some(shown_host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Inline {
        Inline::Text(s.into())
    }
    fn pi(s: &str) -> Vec<Inline> {
        parse_inline(s, false)
    }
    fn pm(s: &str) -> Vec<Block> {
        MarkdownCache::new().parse(s).to_vec()
    }

    #[test]
    fn italic_bold_underline_strike_and_spoilers() {
        assert_eq!(pi("*a*"), vec![Inline::Em(vec![t("a")])]);
        assert_eq!(pi("_a_"), vec![Inline::Em(vec![t("a")])]);
        assert_eq!(pi("**b**"), vec![Inline::Strong(vec![t("b")])]);
        assert_eq!(pi("***bi***"), vec![Inline::Strong(vec![Inline::Em(vec![t("bi")])])]);
        assert_eq!(pi("__u__"), vec![Inline::Underline(vec![t("u")])]);
        assert_eq!(pi("~~s~~"), vec![Inline::Strike(vec![t("s")])]);
        assert_eq!(pi("||hidden||"), vec![Inline::Spoiler(vec![t("hidden")])]);
    }

    #[test]
    fn markers_combine_and_inner_text_is_markup() {
        assert_eq!(pi("**__both__**"), vec![Inline::Strong(vec![Inline::Underline(vec![t("both")])])]);
        assert_eq!(pi("~~**x**~~"), vec![Inline::Strike(vec![Inline::Strong(vec![t("x")])])]);
        assert_eq!(pi("a *b* c"), vec![t("a "), Inline::Em(vec![t("b")]), t(" c")]);
    }

    #[test]
    fn underscore_inside_a_word_and_spaced_markers_are_not_markup() {
        assert_eq!(pi("snake_case_name"), vec![t("snake_case_name")]);
        assert_eq!(pi("* not a list in a sentence * ok"), vec![t("* not a list in a sentence * ok")]);
    }

    #[test]
    fn backslash_escapes_show_the_marker_as_text() {
        assert_eq!(pi("\\*not\\*"), vec![t("*not*")]);
        assert_eq!(pi("\\\\"), vec![t("\\")]);
        assert_eq!(pi("\\a"), vec![t("\\a")]);
        assert_eq!(pi("\\*a* b"), vec![t("*a* b")]);
    }

    #[test]
    fn inline_code_is_immune() {
        assert_eq!(pi("`**x** [y](https://a.example)`"), vec![Inline::Code("**x** [y](https://a.example)".into())]);
        assert_eq!(pi("``a`b``"), vec![Inline::Code("a`b".into())]);
        assert_eq!(pi("`open"), vec![t("`open")]);
    }

    #[test]
    fn masked_link_keeps_label_and_address_and_other_schemes_are_not_links() {
        assert_eq!(
            pi("[docs](https://a.example/x)"),
            vec![Inline::Link { href: "https://a.example/x".into(), label: vec![t("docs")] }]
        );
        assert_eq!(pi("[x](javascript:alert(1))"), vec![t("[x](javascript:alert(1))")]);
        assert_eq!(pi("[x](data:text/html,hi)"), vec![t("[x](data:text/html,hi)")]);
        assert_eq!(safe_href("javascript:alert(1)"), None);
        assert_eq!(safe_href("HTTPS://a.example"), Some("HTTPS://a.example"));
    }

    #[test]
    fn bare_links_are_split_out_but_not_inside_a_label() {
        assert_eq!(pi("see https://a.example/p now"), vec![t("see "), Inline::Url("https://a.example/p".into()), t(" now")]);
        assert_eq!(
            pi("[https://a.example](https://b.example)"),
            vec![Inline::Link { href: "https://b.example".into(), label: vec![t("https://a.example")] }]
        );
    }

    #[test]
    fn headers_subtext_quotes_and_rest_quotes() {
        assert_eq!(
            pm("# Big\n## Mid\n### Small"),
            vec![
                Block::Heading { level: 1, inline: vec![t("Big")] },
                Block::Heading { level: 2, inline: vec![t("Mid")] },
                Block::Heading { level: 3, inline: vec![t("Small")] },
            ]
        );
        assert_eq!(pm("-# small print"), vec![Block::Subtext(vec![t("small print")])]);
        assert_eq!(
            pm("> quoted **bold**"),
            vec![Block::Quote(vec![Block::Para(vec![t("quoted "), Inline::Strong(vec![t("bold")])])])]
        );
        assert_eq!(
            pm("before\n>>> one\ntwo"),
            vec![Block::Para(vec![t("before")]), Block::Quote(vec![Block::Para(vec![t("one\ntwo")])])]
        );
    }

    #[test]
    fn lists_nest_by_indent_and_kinds_sit_together() {
        let item = |s: &str, children: Vec<Block>| ListItem { inline: vec![t(s)], children };
        assert_eq!(
            pm("- one\n  - nested\n- two\n1. first\n2. second"),
            vec![
                Block::List {
                    ordered: false,
                    items: vec![
                        item("one", vec![Block::List { ordered: false, items: vec![item("nested", vec![])] }]),
                        item("two", vec![]),
                    ],
                },
                Block::List { ordered: true, items: vec![item("first", vec![]), item("second", vec![])] },
            ]
        );
        assert_eq!(pm("* star bullet")[0], Block::List { ordered: false, items: vec![item("star bullet", vec![])] });
    }

    #[test]
    fn fenced_code_keeps_language_and_text() {
        assert_eq!(pm("```ts\nconst a = **1**;\n```"), vec![Block::Code { lang: "ts".into(), text: "const a = **1**;".into() }]);
        assert_eq!(pm("```\nplain\n```"), vec![Block::Code { lang: "".into(), text: "plain".into() }]);
        // An unclosed fence is not a block: it is text.
        assert_eq!(pm("```\nopen"), vec![Block::Para(vec![t("```\nopen")])]);
    }

    #[test]
    fn raw_html_is_text() {
        assert_eq!(pi("<script>alert(1)</script>"), vec![t("<script>alert(1)</script>")]);
        assert_eq!(pm("<img src=x onerror=alert(1)>"), vec![Block::Para(vec![t("<img src=x onerror=alert(1)>")])]);
    }

    #[test]
    fn masked_link_naming_another_host_is_flagged() {
        assert_eq!(mismatched_host("github.com", "https://evil.example/x").as_deref(), Some("github.com"));
        assert_eq!(mismatched_host("https://github.com/a", "https://github.com/b"), None);
        assert_eq!(mismatched_host("read the docs", "https://docs.example"), None);
        assert_eq!(mismatched_host("https://a.example", "https://b.example").as_deref(), Some("a.example"));
    }

    #[test]
    fn plain_text_drops_markers_and_keeps_labels_and_code() {
        assert_eq!(markdown_plain("**bold** and [docs](https://a.example) `code`"), "bold and docs code");
        assert_eq!(markdown_plain("# Title\n- item"), "Title\nitem");
    }

    #[test]
    fn an_odd_number_of_fences_leaves_a_code_block_open() {
        assert!(!open_fence("plain"));
        assert!(open_fence("```rust\nfn main() {}"));
        assert!(!open_fence("```\ncode\n```"));
        assert!(open_fence("```a```\n```"));
    }

    #[test]
    fn wrapping_a_selection_keeps_it_on_the_words() {
        assert_eq!(wrap_selection("say hi", 4, 6, "**"), Wrapped { text: "say **hi**".into(), start: 6, end: 8 });
        assert_eq!(wrap_selection("hi", 1, 1, "*"), Wrapped { text: "h**i".into(), start: 2, end: 2 });
    }

    #[test]
    fn the_same_text_is_parsed_once() {
        let mut cache = MarkdownCache::new();
        let a = cache.parse("x **y**");
        let b = cache.parse("x **y**");
        assert!(Arc::ptr_eq(&a, &b));
    }

    // Beyond the web UI's unit tests: rules its code has that the tests above do not pin.

    #[test]
    fn a_heading_needs_its_space_and_at_most_three_hashes() {
        assert_eq!(pm("#### four"), vec![Block::Para(vec![t("#### four")])]);
        assert_eq!(pm("#tag"), vec![Block::Para(vec![t("#tag")])]);
        // `.` does not match a carriage return, so a CRLF line is not a heading in the web UI either.
        assert_eq!(pm("# T\r"), vec![Block::Para(vec![t("# T\r")])]);
    }

    #[test]
    fn a_paragraph_ends_at_a_block_and_quotes_strip_one_space() {
        assert_eq!(pm("a\n# b"), vec![Block::Para(vec![t("a")]), Block::Heading { level: 1, inline: vec![t("b")] }]);
        assert_eq!(pm(">x\n>  y"), vec![Block::Quote(vec![Block::Para(vec![t("x\n y")])])]);
        assert_eq!(pm(">>>"), vec![Block::Quote(vec![])]);
    }

    #[test]
    fn a_link_label_has_markup_but_no_bare_links() {
        assert_eq!(
            pi("[**b** https://x.example](https://y.example)"),
            vec![Inline::Link {
                href: "https://y.example".into(),
                label: vec![Inline::Strong(vec![t("b")]), t(" https://x.example")],
            }]
        );
        // A blank label makes no link; the address is then a bare link, up to the next space.
        assert_eq!(pi("[ ](https://y.example)"), vec![t("[ ]("), Inline::Url("https://y.example)".into())]);
    }

    #[test]
    fn bare_links_need_a_word_boundary_and_stop_at_quotes() {
        assert_eq!(pi("xhttps://a.example"), vec![t("xhttps://a.example")]);
        assert_eq!(pi("\"https://a.example\""), vec![t("\""), Inline::Url("https://a.example".into()), t("\"")]);
        assert_eq!(pi("https:// no"), vec![t("https:// no")]);
    }

    #[test]
    fn mismatched_host_compares_ports_and_bare_domains_with_paths() {
        assert_eq!(mismatched_host("a.example/path", "https://a.example/other"), None);
        assert_eq!(mismatched_host("a.example:8080", "https://a.example"), None, "not a domain shape: a colon");
        assert_eq!(mismatched_host("https://a.example:8443", "https://a.example").as_deref(), Some("a.example:8443"));
    }

    #[test]
    fn the_cache_starts_over_when_full() {
        let mut cache = MarkdownCache::new();
        for k in 0..MAX_CACHE {
            cache.parse(&k.to_string());
        }
        assert_eq!(cache.len(), MAX_CACHE);
        cache.parse("one more");
        assert_eq!(cache.len(), 1);
    }
}
