//! Syntax colouring for fenced code blocks (the web UI's `lib/code-highlight.ts`).
//!
//! The web UI loaded highlight.js and read its HTML into a tree. That HTML half is ported as it is
//! ([`parse_highlighted`], with the web UI's tests), for anything that still hands over highlight.js output. The
//! colouring itself is a small lexer of our own for the same languages and fence words ([`language_of`]), not a
//! grammar engine: comments, strings, numbers, keywords, literals, types, built-ins, function names and each format's
//! own parts (JSON keys, YAML keys, INI sections, diff lines, markdown marks, XML tags, CSS selectors). Its token kinds
//! are named after highlight.js's classes ([`TokenKind::class`]), so a theme written for one reads the other. The
//! tokens always add up to the code exactly, so nothing is lost or added.

use crate::text::chars;

/// The languages a fenced block can name, with their common spellings. TOML has no grammar in the web UI's
/// highlight.js; INI is the closest it had, so TOML uses it here too.
const ALIASES: [(&str, &str); 18] = [
    ("js", "javascript"),
    ("jsx", "javascript"),
    ("ts", "typescript"),
    ("tsx", "typescript"),
    ("py", "python"),
    ("golang", "go"),
    ("c++", "cpp"),
    ("cc", "cpp"),
    ("c#", "csharp"),
    ("cs", "csharp"),
    ("yml", "yaml"),
    ("toml", "ini"),
    ("sh", "bash"),
    ("zsh", "bash"),
    ("console", "bash"),
    ("html", "xml"),
    ("svg", "xml"),
    ("md", "markdown"),
];

/// The languages coloured, by canonical name.
pub const LANGUAGES: [&str; 19] = [
    "javascript", "typescript", "rust", "python", "go", "java", "c", "cpp", "csharp", "json", "yaml", "ini", "bash", "shell",
    "sql", "xml", "css", "diff", "markdown",
];

/// The canonical language name for a fence's word, or `None` when it is not one this module colours.
pub fn language_of(fence: &str) -> Option<&'static str> {
    let word = crate::text::js_trim(fence).to_lowercase();
    let name = ALIASES.iter().find(|(a, _)| *a == word).map_or(word.as_str(), |(_, n)| n);
    LANGUAGES.iter().find(|l| **l == name).copied()
}

/// A highlighted run of highlight.js's HTML: plain text, or a span with its classes and what is inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeNode {
    Text(String),
    Span { cls: String, children: Vec<CodeNode> },
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'outer: while let Some(k) = rest.find('&') {
        out.push_str(&rest[..k]);
        rest = &rest[k..];
        for (entity, ch) in [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&#x27;", '\''), ("&#39;", '\'')] {
            if let Some(after) = rest.strip_prefix(entity) {
                out.push(ch);
                rest = after;
                continue 'outer;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

// The class names of a highlight.js span, when they are all plain names and the first is a `hljs-` one.
fn safe_classes(attr: &str) -> Option<String> {
    let names: Vec<&str> = attr.split(crate::text::is_js_space).filter(|n| !n.is_empty()).collect();
    let first = names.first().copied().unwrap_or("");
    let plain = |n: &&str| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    (first.starts_with("hljs-") && names.iter().all(plain)).then(|| names.join(" "))
}

/// Reads highlight.js's HTML into a tree. Only `<span class="hljs-...">` tags are understood; any other tag is text
/// (highlight.js escapes the code, so a `<` in the code arrives as `&lt;`).
pub fn parse_highlighted(html: &str) -> Vec<CodeNode> {
    // A stack of open spans' (classes, children); the root is the bottom entry.
    let mut stack: Vec<(String, Vec<CodeNode>)> = vec![(String::new(), Vec::new())];
    let open = "<span class=\"";
    let close = "</span>";
    let mut last = 0;
    let mut i = 0;
    while i < html.len() {
        let rest = &html[i..];
        let tag = if rest.starts_with(close) {
            Some((close.len(), None))
        } else if let Some(after) = rest.strip_prefix(open) {
            after.find('"').filter(|&q| after[q..].starts_with("\">")).map(|q| (open.len() + q + 2, Some(&after[..q])))
        } else {
            None
        };
        let Some((len, cls)) = tag else {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        if i > last {
            stack.last_mut().expect("root").1.push(CodeNode::Text(decode(&html[last..i])));
        }
        match cls.and_then(safe_classes) {
            Some(cls) => stack.push((cls, Vec::new())),
            None => {
                // A close (or an unsafe open, which highlight.js never writes) ends the innermost span.
                if stack.len() > 1 {
                    let (cls, children) = stack.pop().expect("open span");
                    stack.last_mut().expect("root").1.push(CodeNode::Span { cls, children });
                }
            }
        }
        i += len;
        last = i;
    }
    if last < html.len() {
        stack.last_mut().expect("root").1.push(CodeNode::Text(decode(&html[last..])));
    }
    while stack.len() > 1 {
        let (cls, children) = stack.pop().expect("open span");
        stack.last_mut().expect("root").1.push(CodeNode::Span { cls, children });
    }
    stack.pop().map(|(_, c)| c).unwrap_or_default()
}

/// What a run of code is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Keyword,
    BuiltIn,
    Type,
    Literal,
    Number,
    String,
    Comment,
    /// A function, class or other name being defined or called.
    Title,
    /// A key: a JSON or YAML key, an INI key, a CSS property, an XML attribute.
    Attr,
    Variable,
    /// Preprocessor lines, decorators, shell prompts, diff headers.
    Meta,
    /// An XML tag's brackets.
    Tag,
    /// An XML tag's name.
    Name,
    /// An INI section, a markdown heading.
    Section,
    Bullet,
    Emphasis,
    Strong,
    /// Code inside markdown.
    Code,
    Link,
    Quote,
    Addition,
    Deletion,
    SelectorTag,
    SelectorClass,
    SelectorId,
    SelectorPseudo,
    SelectorAttr,
    /// Rust lifetimes, XML entities.
    Symbol,
}

impl TokenKind {
    /// The highlight.js class this kind matches.
    pub fn class(self) -> &'static str {
        match self {
            Self::Keyword => "hljs-keyword",
            Self::BuiltIn => "hljs-built_in",
            Self::Type => "hljs-type",
            Self::Literal => "hljs-literal",
            Self::Number => "hljs-number",
            Self::String => "hljs-string",
            Self::Comment => "hljs-comment",
            Self::Title => "hljs-title",
            Self::Attr => "hljs-attr",
            Self::Variable => "hljs-variable",
            Self::Meta => "hljs-meta",
            Self::Tag => "hljs-tag",
            Self::Name => "hljs-name",
            Self::Section => "hljs-section",
            Self::Bullet => "hljs-bullet",
            Self::Emphasis => "hljs-emphasis",
            Self::Strong => "hljs-strong",
            Self::Code => "hljs-code",
            Self::Link => "hljs-link",
            Self::Quote => "hljs-quote",
            Self::Addition => "hljs-addition",
            Self::Deletion => "hljs-deletion",
            Self::SelectorTag => "hljs-selector-tag",
            Self::SelectorClass => "hljs-selector-class",
            Self::SelectorId => "hljs-selector-id",
            Self::SelectorPseudo => "hljs-selector-pseudo",
            Self::SelectorAttr => "hljs-selector-attr",
            Self::Symbol => "hljs-symbol",
        }
    }
}

/// A run of code: plain (`kind` is `None`) or coloured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeToken {
    pub kind: Option<TokenKind>,
    pub text: String,
}

/// The language `code` most likely is, for a fence that names none, or `None` when nothing in it says. Each language
/// scores the marks only it (or few others) has; the best score of at least two wins, so a line of prose stays plain.
pub fn guess_language(code: &str) -> Option<&'static str> {
    let t = code.trim();
    if t.is_empty() {
        return None;
    }
    let lines: Vec<&str> = t.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    // Whole-text shapes first: they are certain where they apply.
    let (first, last) = (t.chars().next(), t.chars().last());
    if matches!((first, last), (Some('{'), Some('}')) | (Some('['), Some(']'))) && t.contains("\":") && !t.contains(';') {
        return Some("json");
    }
    if first == Some('<') && (t.contains("</") || t.contains("/>")) {
        return Some("xml");
    }
    let marked = lines.iter().filter(|l| l.starts_with('+') || l.starts_with('-') || l.starts_with("@@")).count();
    if lines.len() >= 2 && marked == lines.len() && lines.iter().any(|l| l.starts_with('+')) && lines.iter().any(|l| l.starts_with('-')) {
        return Some("diff");
    }
    let upper = t.to_uppercase();
    let has = |needles: &[&str]| needles.iter().filter(|n| t.contains(**n)).count();
    let words = |needles: &[&str]| needles.iter().filter(|n| upper.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == **n)).count();
    let starts = |needles: &[&str]| lines.iter().filter(|l| needles.iter().any(|n| l.trim_start().starts_with(n))).count();
    let js = has(&["const ", "let ", "var ", "function", "=>", "console.", "===", "!==", "require(", "export ", "undefined", "await ", "async ", "fetch(", "document.", "null;"]);
    let ts = has(&[": string", ": number", ": boolean", "interface ", "type ", "as const", "<T>", "): void"]);
    let scores = [
        ("rust", has(&["fn ", "let mut ", "::", "->", "impl ", "pub ", "&str", "println!", "Vec<", "Option<", "match ", "use ", "#[derive"])),
        ("python", has(&["def ", "elif ", "self.", "None", "print(", "__init__", "import ", "lambda ", "True", "False"]) + starts(&["from ", "class "]).min(1)),
        ("typescript", if ts > 0 { js + ts + 1 } else { 0 }),
        ("javascript", js),
        ("go", has(&["func ", "package ", ":=", "fmt.", "go ", "chan ", "defer "])),
        ("java", has(&["public class", "System.out", "public static void", "private ", "@Override", "extends ", "import java"])),
        ("csharp", has(&["using System", "namespace ", "Console.", "public void", "var ", "async Task", "{ get; set; }"])),
        ("cpp", has(&["#include", "std::", "cout", "template<", "nullptr", "int main"])),
        ("c", has(&["#include", "printf(", "int main", "malloc(", "->", "NULL"])),
        ("sql", words(&["SELECT", "FROM", "WHERE", "INSERT", "INTO", "UPDATE", "DELETE", "JOIN", "CREATE", "TABLE", "VALUES"])),
        ("bash", starts(&["$ ", "#!/", "sudo ", "echo ", "cd ", "export ", "apt ", "npm ", "cargo ", "git ", "curl ", "ls "]) * 2 + has(&["&&", "| grep", "$("])),
        ("css", if t.contains('{') && lines.iter().filter(|l| { let l = l.trim(); l.ends_with(';') && l.contains(':') && !l.contains('(') }).count() >= 1 && lines.iter().any(|l| l.trim_end().ends_with('{') && !l.contains('(')) { 3 } else { 0 }),
        ("yaml", if lines.len() >= 2 && !t.contains('{') && !t.contains(';') && lines.iter().all(|l| yaml_line(l.trim_start())) { 2 } else { 0 }),
    ];
    // The first of equal scores wins: the list runs from the most to the least distinctive.
    let (lang, best) = scores.iter().fold(("", 0), |acc, (l, s)| if *s > acc.1 { (l, *s) } else { acc });
    (best >= 2).then_some(lang)
}

/// A YAML-looking line: a list item, a comment, or a `key:` whose key is one word.
fn yaml_line(l: &str) -> bool {
    let key = |k: &str| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
    l.starts_with("- ") || l.starts_with('#') || l.split_once(": ").is_some_and(|(k, _)| key(k)) || l.strip_suffix(':').is_some_and(key)
}

/// The coloured runs of `code` in the language a fence names, or in the one [`guess_language`] finds when the fence
/// names none. `None` when the language is not one coloured here (the block stays plain). The runs' texts joined are
/// exactly `code`.
pub fn highlight(code: &str, fence: &str) -> Option<Vec<CodeToken>> {
    let lang = if crate::text::js_trim(fence).is_empty() { guess_language(code)? } else { language_of(fence)? };
    let s = chars(code);
    let mut out = Out::default();
    match lang {
        "json" => json(&s, &mut out),
        "yaml" => yaml(&s, &mut out),
        "ini" => ini(&s, &mut out),
        "diff" => diff(&s, &mut out),
        "markdown" => markdown(&s, &mut out),
        "xml" => xml(&s, &mut out),
        "css" => css(&s, &mut out),
        "shell" => shell(&s, &mut out),
        other => generic(&s, spec(other), &mut out),
    }
    Some(out.tokens)
}

#[derive(Default)]
struct Out {
    tokens: Vec<CodeToken>,
}

impl Out {
    fn push(&mut self, kind: Option<TokenKind>, text: &[char]) {
        if text.is_empty() {
            return;
        }
        match self.tokens.last_mut() {
            Some(last) if last.kind == kind => last.text.extend(text),
            _ => self.tokens.push(CodeToken { kind, text: text.iter().collect() }),
        }
    }

    fn plain(&mut self, text: &[char]) {
        self.push(None, text);
    }

    fn kind(&mut self, kind: TokenKind, text: &[char]) {
        self.push(Some(kind), text);
    }
}

fn starts(s: &[char], at: usize, pat: &str) -> bool {
    pat.chars().enumerate().all(|(k, c)| s.get(at + k) == Some(&c))
}

fn line_end(s: &[char], from: usize) -> usize {
    (from..s.len()).find(|&k| s[k] == '\n').unwrap_or(s.len())
}

// The lines of `s` as (start, end) ranges without their '\n'.
fn lines(s: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let end = line_end(s, start);
        out.push((start, end));
        if end >= s.len() {
            return out;
        }
        start = end + 1;
    }
}

// Pushes each line through `f`, with the newlines between them plain.
fn by_line(s: &[char], out: &mut Out, mut f: impl FnMut(&[char], &mut Out)) {
    for (k, (a, b)) in lines(s).into_iter().enumerate() {
        if k > 0 {
            out.plain(&['\n']);
        }
        f(&s[a..b], out);
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// A quoted string from `i` (at the quote): its end, past the closing quote, or at the line end when it is not closed
// and `multiline` is off.
fn string_end(s: &[char], i: usize, quote: char, multiline: bool, escapes: bool) -> usize {
    let mut j = i + 1;
    while j < s.len() {
        let c = s[j];
        if escapes && c == '\\' {
            j += 2;
            continue;
        }
        if c == quote {
            return j + 1;
        }
        if c == '\n' && !multiline {
            return j;
        }
        j += 1;
    }
    s.len()
}

fn number_end(s: &[char], i: usize) -> usize {
    let mut j = i;
    while j < s.len() {
        let c = s[j];
        let exponent_sign = (c == '+' || c == '-') && j > i && matches!(s[j - 1], 'e' | 'E') && !starts(s, i, "0x");
        if c.is_alphanumeric() || c == '_' || exponent_sign || (c == '.' && s.get(j + 1).is_some_and(char::is_ascii_digit)) {
            j += 1;
        } else {
            break;
        }
    }
    j
}

/// A C-like language's words and marks.
#[derive(Default)]
struct Spec {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static [char],
    /// Quotes whose strings may span lines (JS template strings, Go raw strings).
    multiline: &'static [char],
    triple: bool,
    keywords: &'static [&'static str],
    literals: &'static [&'static str],
    types: &'static [&'static str],
    built_ins: &'static [&'static str],
    /// Keywords after which a name is being defined.
    title_after: &'static [&'static str],
    case_insensitive: bool,
    /// `$name` and `${...}` variables, and `#` comments only at a word start.
    shell: bool,
    /// `#` lines are preprocessor lines.
    preprocessor: bool,
    /// `@name` decorators and annotations.
    decorators: bool,
    /// Lifetimes and `name!` macros.
    rust: bool,
    /// `$` is part of a name.
    dollar_ident: bool,
    /// A name before `(` is a function.
    calls: bool,
}

const JS_KEYWORDS: &[&str] = &[
    "break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do", "else", "export", "extends",
    "finally", "for", "function", "if", "import", "in", "instanceof", "let", "new", "return", "super", "switch", "this",
    "throw", "try", "typeof", "var", "void", "while", "with", "yield", "async", "await", "of", "static", "get", "set", "from",
    "as",
];
const TS_KEYWORDS: &[&str] = &[
    "break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do", "else", "export", "extends",
    "finally", "for", "function", "if", "import", "in", "instanceof", "let", "new", "return", "super", "switch", "this",
    "throw", "try", "typeof", "var", "void", "while", "with", "yield", "async", "await", "of", "static", "get", "set", "from",
    "as", "interface", "type", "enum", "implements", "namespace", "declare", "abstract", "private", "protected", "public",
    "readonly", "keyof", "infer", "is", "asserts", "satisfies", "override",
];
const JS_LITERALS: &[&str] = &["true", "false", "null", "undefined", "NaN", "Infinity"];
const JS_BUILT_INS: &[&str] = &[
    "console", "window", "document", "Math", "JSON", "Object", "Array", "String", "Number", "Boolean", "Promise", "Map",
    "Set", "Symbol", "Error", "RegExp", "Date", "parseInt", "parseFloat", "require", "module", "exports", "globalThis",
];
const TS_TYPES: &[&str] = &["string", "number", "boolean", "any", "unknown", "never", "object", "bigint", "symbol"];

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "fn", "for", "if", "impl",
    "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
    "trait", "type", "union", "unsafe", "use", "where", "while", "macro_rules",
];
const RUST_LITERALS: &[&str] = &["true", "false", "Some", "None", "Ok", "Err"];
const RUST_TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32", "f64", "bool", "char",
    "str", "String", "Vec", "Option", "Result", "Box",
];

const PY_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "finally",
    "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try",
    "while", "with", "yield", "match", "case",
];
const PY_BUILT_INS: &[&str] = &[
    "print", "len", "range", "int", "str", "float", "list", "dict", "set", "tuple", "open", "isinstance", "super", "self",
    "type", "enumerate", "zip", "map", "filter", "sorted", "min", "max", "sum", "abs", "any", "all",
];

const GO_KEYWORDS: &[&str] = &[
    "break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough", "for", "func", "go", "goto",
    "if", "import", "interface", "map", "package", "range", "return", "select", "struct", "switch", "type", "var",
];
const GO_TYPES: &[&str] = &[
    "bool", "byte", "complex64", "complex128", "error", "float32", "float64", "int", "int8", "int16", "int32", "int64", "rune",
    "string", "uint", "uint8", "uint16", "uint32", "uint64", "uintptr", "any",
];
const GO_BUILT_INS: &[&str] =
    &["append", "cap", "close", "copy", "delete", "len", "make", "new", "panic", "print", "println", "recover"];

const JAVA_KEYWORDS: &[&str] = &[
    "abstract", "assert", "break", "case", "catch", "class", "continue", "default", "do", "else", "enum", "extends", "final",
    "finally", "for", "if", "implements", "import", "instanceof", "interface", "native", "new", "package", "private",
    "protected", "public", "return", "static", "strictfp", "super", "switch", "synchronized", "this", "throw", "throws",
    "transient", "try", "volatile", "while", "var", "record", "yield", "sealed", "permits",
];
const JAVA_TYPES: &[&str] = &["boolean", "byte", "char", "double", "float", "int", "long", "short", "void", "String"];

const C_KEYWORDS: &[&str] = &[
    "auto", "break", "case", "const", "continue", "default", "do", "else", "enum", "extern", "for", "goto", "if", "inline",
    "register", "restrict", "return", "sizeof", "static", "struct", "switch", "typedef", "union", "volatile", "while",
];
const C_TYPES: &[&str] = &[
    "char", "double", "float", "int", "long", "short", "signed", "unsigned", "void", "size_t", "int8_t", "int16_t",
    "int32_t", "int64_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t", "bool", "FILE", "_Bool",
];
const C_BUILT_INS: &[&str] =
    &["printf", "fprintf", "sprintf", "malloc", "calloc", "realloc", "free", "memcpy", "memset", "strlen", "strcmp", "puts"];
const CPP_KEYWORDS: &[&str] = &[
    "auto", "break", "case", "const", "continue", "default", "do", "else", "enum", "extern", "for", "goto", "if", "inline",
    "register", "return", "sizeof", "static", "struct", "switch", "typedef", "union", "volatile", "while", "alignas",
    "alignof", "catch", "class", "concept", "consteval", "constexpr", "constinit", "const_cast", "co_await", "co_return",
    "co_yield", "decltype", "delete", "dynamic_cast", "explicit", "export", "friend", "mutable", "namespace", "new",
    "noexcept", "operator", "private", "protected", "public", "reinterpret_cast", "requires", "static_assert",
    "static_cast", "template", "this", "thread_local", "throw", "try", "typeid", "typename", "using", "virtual", "override",
    "final",
];
const CPP_TYPES: &[&str] = &[
    "char", "double", "float", "int", "long", "short", "signed", "unsigned", "void", "size_t", "bool", "wchar_t", "int8_t",
    "int16_t", "int32_t", "int64_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t", "string", "vector",
];
const CPP_BUILT_INS: &[&str] = &["std", "cout", "cin", "cerr", "endl", "printf", "malloc", "free", "make_unique", "make_shared", "move"];

const CS_KEYWORDS: &[&str] = &[
    "abstract", "as", "base", "break", "case", "catch", "checked", "class", "const", "continue", "default", "delegate", "do",
    "else", "enum", "event", "explicit", "extern", "finally", "fixed", "for", "foreach", "goto", "if", "implicit", "in",
    "interface", "internal", "is", "lock", "namespace", "new", "operator", "out", "override", "params", "private",
    "protected", "public", "readonly", "ref", "return", "sealed", "sizeof", "stackalloc", "static", "struct", "switch",
    "this", "throw", "try", "typeof", "unchecked", "unsafe", "using", "virtual", "volatile", "while", "async", "await", "var",
    "record", "get", "set", "init", "value", "where", "yield",
];
const CS_TYPES: &[&str] = &[
    "bool", "byte", "char", "decimal", "double", "float", "int", "long", "object", "sbyte", "short", "string", "uint", "ulong",
    "ushort", "void", "dynamic",
];

const SQL_KEYWORDS: &[&str] = &[
    "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "drop", "alter",
    "add", "column", "index", "view", "join", "inner", "left", "right", "outer", "full", "cross", "on", "as", "and", "or",
    "not", "is", "in", "exists", "between", "like", "limit", "offset", "order", "by", "group", "having", "distinct", "union",
    "all", "case", "when", "then", "else", "end", "primary", "key", "foreign", "references", "default", "unique", "check",
    "constraint", "begin", "commit", "rollback", "transaction", "with", "returning", "if", "replace", "asc", "desc",
];
const SQL_TYPES: &[&str] = &[
    "int", "integer", "bigint", "smallint", "text", "varchar", "char", "boolean", "date", "timestamp", "real", "float",
    "double", "numeric", "decimal", "blob", "serial",
];
const SQL_BUILT_INS: &[&str] = &["count", "sum", "avg", "min", "max", "coalesce", "now", "lower", "upper", "length"];

const BASH_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "case", "esac", "for", "while", "until", "do", "done", "in", "function", "select",
    "return", "break", "continue", "local", "export", "readonly", "declare", "unset", "shift", "time",
];
const BASH_BUILT_INS: &[&str] = &[
    "echo", "cd", "pwd", "ls", "cat", "grep", "sed", "awk", "printf", "read", "source", "exit", "set", "test", "eval", "exec",
    "kill", "mkdir", "rm", "cp", "mv", "chmod", "chown", "touch", "sudo", "git", "cargo", "npm", "curl", "find", "xargs",
    "sort", "uniq", "head", "tail", "wc", "tr", "cut", "tee",
];

fn spec(lang: &str) -> Spec {
    let c_like = Spec { line: &["//"], block: Some(("/*", "*/")), quotes: &['"', '\''], calls: true, ..Spec::default() };
    match lang {
        "javascript" | "typescript" => Spec {
            quotes: &['"', '\'', '`'],
            multiline: &['`'],
            keywords: if lang == "typescript" { TS_KEYWORDS } else { JS_KEYWORDS },
            literals: JS_LITERALS,
            types: if lang == "typescript" { TS_TYPES } else { &[] },
            built_ins: JS_BUILT_INS,
            title_after: &["function", "class", "interface", "type", "enum"],
            decorators: lang == "typescript",
            dollar_ident: true,
            ..c_like
        },
        "rust" => Spec {
            quotes: &['"', '\''],
            multiline: &['"'],
            keywords: RUST_KEYWORDS,
            literals: RUST_LITERALS,
            types: RUST_TYPES,
            title_after: &["fn", "struct", "enum", "trait", "type", "mod", "union", "macro_rules"],
            rust: true,
            ..c_like
        },
        "python" => Spec {
            line: &["#"],
            block: None,
            quotes: &['"', '\''],
            triple: true,
            keywords: PY_KEYWORDS,
            literals: &["True", "False", "None"],
            built_ins: PY_BUILT_INS,
            title_after: &["def", "class"],
            decorators: true,
            calls: true,
            ..Spec::default()
        },
        "go" => Spec {
            quotes: &['"', '\'', '`'],
            multiline: &['`'],
            keywords: GO_KEYWORDS,
            literals: &["true", "false", "nil", "iota"],
            types: GO_TYPES,
            built_ins: GO_BUILT_INS,
            title_after: &["func", "type"],
            ..c_like
        },
        "java" => Spec {
            keywords: JAVA_KEYWORDS,
            literals: &["true", "false", "null"],
            types: JAVA_TYPES,
            title_after: &["class", "interface", "enum", "record"],
            decorators: true,
            ..c_like
        },
        "c" => Spec {
            keywords: C_KEYWORDS,
            literals: &["NULL", "true", "false"],
            types: C_TYPES,
            built_ins: C_BUILT_INS,
            title_after: &["struct", "enum", "union"],
            preprocessor: true,
            ..c_like
        },
        "cpp" => Spec {
            keywords: CPP_KEYWORDS,
            literals: &["true", "false", "nullptr", "NULL"],
            types: CPP_TYPES,
            built_ins: CPP_BUILT_INS,
            title_after: &["class", "struct", "namespace", "enum", "union"],
            preprocessor: true,
            ..c_like
        },
        "csharp" => Spec {
            keywords: CS_KEYWORDS,
            literals: &["true", "false", "null"],
            types: CS_TYPES,
            title_after: &["class", "struct", "interface", "enum", "record", "namespace"],
            preprocessor: true,
            ..c_like
        },
        "sql" => Spec {
            line: &["--"],
            block: Some(("/*", "*/")),
            quotes: &['\'', '"'],
            keywords: SQL_KEYWORDS,
            literals: &["true", "false", "null"],
            types: SQL_TYPES,
            built_ins: SQL_BUILT_INS,
            case_insensitive: true,
            ..Spec::default()
        },
        // bash
        _ => Spec {
            line: &["#"],
            quotes: &['"', '\''],
            multiline: &['"', '\''],
            keywords: BASH_KEYWORDS,
            literals: &["true", "false"],
            built_ins: BASH_BUILT_INS,
            title_after: &["function"],
            shell: true,
            ..Spec::default()
        },
    }
}

// A word's kind in a spec.
fn word_kind(spec: &Spec, word: &str) -> Option<TokenKind> {
    let lower;
    let w = if spec.case_insensitive {
        lower = word.to_lowercase();
        lower.as_str()
    } else {
        word
    };
    if spec.keywords.contains(&w) {
        Some(TokenKind::Keyword)
    } else if spec.literals.contains(&w) {
        Some(TokenKind::Literal)
    } else if spec.types.contains(&w) {
        Some(TokenKind::Type)
    } else if spec.built_ins.contains(&w) {
        Some(TokenKind::BuiltIn)
    } else {
        None
    }
}

fn at_line_start(s: &[char], i: usize) -> bool {
    s[..i].iter().rev().take_while(|&&c| c != '\n').all(|c| *c == ' ' || *c == '\t')
}

fn generic(s: &[char], spec: Spec, out: &mut Out) {
    let mut i = 0;
    let mut defining = false;
    while i < s.len() {
        let c = s[i];

        if spec.preprocessor && c == '#' && at_line_start(s, i) {
            let end = line_end(s, i);
            out.kind(TokenKind::Meta, &s[i..end]);
            i = end;
            continue;
        }

        let comment_ok = !spec.shell || i == 0 || s[i - 1].is_whitespace();
        if comment_ok {
            if let Some(_marker) = spec.line.iter().find(|m| starts(s, i, m)) {
                let end = line_end(s, i);
                out.kind(TokenKind::Comment, &s[i..end]);
                i = end;
                continue;
            }
        }
        if let Some((open, close)) = spec.block {
            if starts(s, i, open) {
                let from = i + open.chars().count();
                let end = (from..s.len()).find(|&k| starts(s, k, close)).map_or(s.len(), |k| k + close.chars().count());
                out.kind(TokenKind::Comment, &s[i..end]);
                i = end;
                continue;
            }
        }

        if spec.triple && (starts(s, i, "\"\"\"") || starts(s, i, "'''")) {
            let q: String = s[i..i + 3].iter().collect();
            let end = (i + 3..s.len()).find(|&k| starts(s, k, &q)).map_or(s.len(), |k| k + 3);
            out.kind(TokenKind::String, &s[i..end]);
            i = end;
            continue;
        }

        if spec.rust && c == '\'' {
            let is_char = s.get(i + 1) == Some(&'\\') || s.get(i + 2) == Some(&'\'');
            if !is_char && s.get(i + 1).is_some_and(|&n| is_ident_start(n)) {
                let mut end = i + 1;
                while end < s.len() && is_ident(s[end]) {
                    end += 1;
                }
                out.kind(TokenKind::Symbol, &s[i..end]);
                i = end;
                continue;
            }
        }

        if spec.quotes.contains(&c) {
            let single_quote_shell = spec.shell && c == '\'';
            let end = string_end(s, i, c, spec.multiline.contains(&c), !single_quote_shell);
            out.kind(TokenKind::String, &s[i..end]);
            i = end;
            continue;
        }

        if spec.shell && c == '$' {
            let end = if s.get(i + 1) == Some(&'{') {
                (i + 2..s.len()).find(|&k| s[k] == '}').map_or(s.len(), |k| k + 1)
            } else if s.get(i + 1).is_some_and(|&n| is_ident_start(n)) {
                let mut end = i + 1;
                while end < s.len() && is_ident(s[end]) {
                    end += 1;
                }
                end
            } else if s.get(i + 1).is_some_and(|&n| n.is_ascii_digit() || "@#?*!$-".contains(n)) {
                i + 2
            } else {
                i + 1
            };
            if end > i + 1 {
                out.kind(TokenKind::Variable, &s[i..end]);
            } else {
                out.plain(&s[i..end]);
            }
            i = end;
            continue;
        }

        if spec.decorators && c == '@' && s.get(i + 1).is_some_and(|&n| is_ident_start(n)) {
            let mut end = i + 1;
            while end < s.len() && (is_ident(s[end]) || s[end] == '.') {
                end += 1;
            }
            out.kind(TokenKind::Meta, &s[i..end]);
            i = end;
            continue;
        }

        if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(char::is_ascii_digit) && !(i > 0 && is_ident(s[i - 1]))) {
            let end = number_end(s, i);
            out.kind(TokenKind::Number, &s[i..end]);
            i = end;
            continue;
        }

        if is_ident_start(c) || (spec.dollar_ident && c == '$') {
            let mut end = i + 1;
            while end < s.len() && (is_ident(s[end]) || (spec.dollar_ident && s[end] == '$')) {
                end += 1;
            }
            let word: String = s[i..end].iter().collect();
            // A word after `.` is a member, not a keyword (`x.type`, `self.match`), except in SQL and shells.
            let member = i > 0 && s[i - 1] == '.' && !spec.case_insensitive && !spec.shell;
            let kind = if member { None } else { word_kind(&spec, &word) };
            if spec.rust && s.get(end) == Some(&'!') && kind.is_none() && s.get(end + 1) != Some(&'=') {
                out.kind(TokenKind::BuiltIn, &s[i..=end]);
                i = end + 1;
                defining = false;
                continue;
            }
            let next = (end..s.len()).find(|&k| s[k] != ' ' && s[k] != '\t').map(|k| s[k]);
            match kind {
                Some(kind) => {
                    out.kind(kind, &s[i..end]);
                    defining = kind == TokenKind::Keyword && spec.title_after.contains(&word.as_str());
                }
                None if defining || (spec.calls && next == Some('(')) => {
                    out.kind(TokenKind::Title, &s[i..end]);
                    defining = false;
                }
                None => {
                    out.plain(&s[i..end]);
                    defining = false;
                }
            }
            i = end;
            continue;
        }

        out.plain(&s[i..=i]);
        i += 1;
    }
}

fn json(s: &[char], out: &mut Out) {
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == '"' {
            let end = string_end(s, i, '"', false, true);
            let after = (end..s.len()).find(|&k| !s[k].is_whitespace()).map(|k| s[k]);
            out.kind(if after == Some(':') { TokenKind::Attr } else { TokenKind::String }, &s[i..end]);
            i = end;
        } else if c.is_ascii_digit() || (c == '-' && s.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let end = number_end(s, i + 1);
            out.kind(TokenKind::Number, &s[i..end]);
            i = end;
        } else if c.is_ascii_alphabetic() {
            let mut end = i;
            while end < s.len() && s[end].is_ascii_alphabetic() {
                end += 1;
            }
            let word: String = s[i..end].iter().collect();
            let lit = matches!(word.as_str(), "true" | "false" | "null");
            out.push(lit.then_some(TokenKind::Literal), &s[i..end]);
            i = end;
        } else {
            out.plain(&s[i..=i]);
            i += 1;
        }
    }
}

// A YAML or INI value: a quoted string, a literal, a number, an anchor or alias, or plain; a trailing comment.
fn scalar(v: &[char], literals: &[&str], comment: &[char], out: &mut Out) {
    let lead = v.iter().take_while(|c| c.is_whitespace()).count();
    out.plain(&v[..lead]);
    let body = &v[lead..];
    if body.is_empty() {
        return;
    }
    if comment.contains(&body[0]) {
        out.kind(TokenKind::Comment, body);
        return;
    }
    let (value_end, comment_at) = if body[0] == '"' || body[0] == '\'' {
        let end = string_end(body, 0, body[0], false, body[0] == '"');
        out.kind(TokenKind::String, &body[..end]);
        (end, (end..body.len()).find(|&k| comment.contains(&body[k]) && body[k - 1].is_whitespace()))
    } else {
        let at = (1..body.len()).find(|&k| comment.contains(&body[k]) && body[k - 1].is_whitespace());
        let end = at.unwrap_or(body.len());
        let value = &body[..end];
        let trimmed_len = value.len() - value.iter().rev().take_while(|c| c.is_whitespace()).count();
        let word: String = value[..trimmed_len].iter().collect();
        let kind = if literals.contains(&word.to_lowercase().as_str()) {
            Some(TokenKind::Literal)
        } else if !word.is_empty() && (word.parse::<f64>().is_ok() || word.starts_with("0x")) && !word.contains(' ') {
            Some(TokenKind::Number)
        } else if word.starts_with('&') || word.starts_with('*') || word.starts_with('!') {
            Some(TokenKind::Type)
        } else {
            None
        };
        out.push(kind, &value[..trimmed_len]);
        out.plain(&value[trimmed_len..]);
        (end, at)
    };
    match comment_at {
        Some(at) => {
            out.plain(&body[value_end..at]);
            out.kind(TokenKind::Comment, &body[at..]);
        }
        None => out.plain(&body[value_end..]),
    }
}

const YAML_LITERALS: &[&str] = &["true", "false", "null", "yes", "no", "on", "off", "~"];

fn yaml(s: &[char], out: &mut Out) {
    by_line(s, out, |line, out| {
        let lead = line.iter().take_while(|c| **c == ' ').count();
        out.plain(&line[..lead]);
        let mut rest = &line[lead..];
        if rest.first() == Some(&'#') {
            out.kind(TokenKind::Comment, rest);
            return;
        }
        if lead == 0 && (starts(rest, 0, "---") || starts(rest, 0, "...")) {
            out.kind(TokenKind::Meta, rest);
            return;
        }
        while rest.first() == Some(&'-') && matches!(rest.get(1), Some(' ') | None) {
            out.kind(TokenKind::Bullet, &rest[..1]);
            let spaces = rest[1..].iter().take_while(|c| **c == ' ').count();
            out.plain(&rest[1..1 + spaces]);
            rest = &rest[1 + spaces..];
        }
        // `key: value`: the key ends at the first `:` followed by a space or the line end.
        let key_end = (0..rest.len()).find(|&k| rest[k] == ':' && matches!(rest.get(k + 1), Some(' ') | None));
        // A key holds no `#`, and a quote only as a quoted key's ends.
        let is_key = |k: usize| {
            let key = &rest[..k];
            let quoted = k > 1 && (key[0] == '"' || key[0] == '\'') && key[k - 1] == key[0];
            k > 0 && !key.contains(&'#') && (quoted || !key.contains(&'"'))
        };
        match key_end {
            Some(k) if is_key(k) => {
                out.kind(TokenKind::Attr, &rest[..k]);
                out.plain(&rest[k..=k]);
                scalar(&rest[k + 1..], YAML_LITERALS, &['#'], out);
            }
            _ => scalar(rest, YAML_LITERALS, &['#'], out),
        }
    });
}

const INI_LITERALS: &[&str] = &["true", "false", "on", "off", "yes", "no"];

fn ini(s: &[char], out: &mut Out) {
    by_line(s, out, |line, out| {
        let lead = line.iter().take_while(|c| c.is_whitespace()).count();
        out.plain(&line[..lead]);
        let rest = &line[lead..];
        match rest.first() {
            Some('#') | Some(';') => out.kind(TokenKind::Comment, rest),
            Some('[') => {
                let end = rest.iter().rposition(|c| *c == ']').map_or(rest.len(), |k| k + 1);
                out.kind(TokenKind::Section, &rest[..end]);
                generic(&rest[end..], Spec { line: &["#", ";"], ..Spec::default() }, out);
            }
            _ => match rest.iter().position(|c| *c == '=') {
                Some(eq) => {
                    let key_len = eq - rest[..eq].iter().rev().take_while(|c| c.is_whitespace()).count();
                    out.kind(TokenKind::Attr, &rest[..key_len]);
                    out.plain(&rest[key_len..=eq]);
                    // Values: strings, numbers, literals and arrays, read with a small value lexer.
                    generic(&rest[eq + 1..], ini_value_spec(), out);
                }
                None => out.plain(rest),
            },
        }
    });
}

// An INI or TOML value: strings, numbers, literals and arrays, and a trailing comment.
fn ini_value_spec() -> Spec {
    Spec { line: &["#", ";"], quotes: &['"', '\''], literals: INI_LITERALS, ..Spec::default() }
}

fn diff(s: &[char], out: &mut Out) {
    by_line(s, out, |line, out| {
        let header = ["+++", "---", "diff ", "index ", "Index:", "===", "@@", "*** "].iter().any(|h| starts(line, 0, h));
        let kind = if header {
            Some(TokenKind::Meta)
        } else {
            match line.first() {
                Some('+') | Some('>') => Some(TokenKind::Addition),
                Some('-') | Some('<') => Some(TokenKind::Deletion),
                _ => None,
            }
        };
        out.push(kind, line);
    });
}

// Inline markdown: code, strong, emphasis and links.
fn markdown_inline(s: &[char], out: &mut Out) {
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let closer = |delim: &str, from: usize| (from..s.len()).find(|&k| starts(s, k, delim)).filter(|&k| k > from);
        if c == '`' {
            if let Some(end) = closer("`", i + 1) {
                out.kind(TokenKind::Code, &s[i..=end]);
                i = end + 1;
                continue;
            }
        }
        if starts(s, i, "**") || starts(s, i, "__") {
            let delim: String = s[i..i + 2].iter().collect();
            if let Some(end) = closer(&delim, i + 2) {
                out.kind(TokenKind::Strong, &s[i..end + 2]);
                i = end + 2;
                continue;
            }
        }
        if (c == '*' || c == '_') && s.get(i + 1).is_some_and(|n| !n.is_whitespace()) {
            if let Some(end) = closer(&c.to_string(), i + 1) {
                out.kind(TokenKind::Emphasis, &s[i..=end]);
                i = end + 1;
                continue;
            }
        }
        if c == '[' {
            if let Some(close) = (i + 1..s.len()).find(|&k| s[k] == ']') {
                if s.get(close + 1) == Some(&'(') {
                    if let Some(end) = (close + 2..s.len()).find(|&k| s[k] == ')') {
                        out.plain(&s[i..=i]);
                        out.kind(TokenKind::String, &s[i + 1..close]);
                        out.plain(&s[close..close + 2]);
                        out.kind(TokenKind::Link, &s[close + 2..end]);
                        out.plain(&s[end..=end]);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.plain(&s[i..=i]);
        i += 1;
    }
}

fn markdown(s: &[char], out: &mut Out) {
    let mut in_fence = false;
    by_line(s, out, |line, out| {
        let lead = line.iter().take_while(|c| **c == ' ').count();
        let rest = &line[lead..];
        if starts(rest, 0, "```") || starts(rest, 0, "~~~") {
            in_fence = !in_fence;
            out.kind(TokenKind::Code, line);
            return;
        }
        if in_fence {
            out.kind(TokenKind::Code, line);
            return;
        }
        let hashes = rest.iter().take_while(|c| **c == '#').count();
        if lead == 0 && (1..=6).contains(&hashes) && matches!(rest.get(hashes), Some(' ') | None) {
            out.kind(TokenKind::Section, line);
            return;
        }
        if rest.first() == Some(&'>') {
            out.kind(TokenKind::Quote, line);
            return;
        }
        out.plain(&line[..lead]);
        let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        let marker = if matches!(rest.first(), Some('-' | '*' | '+')) && rest.get(1) == Some(&' ') {
            1
        } else if digits > 0 && rest.get(digits) == Some(&'.') && rest.get(digits + 1) == Some(&' ') {
            digits + 1
        } else {
            0
        };
        out.kind(TokenKind::Bullet, &rest[..marker]);
        markdown_inline(&rest[marker..], out);
    });
}

fn xml(s: &[char], out: &mut Out) {
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if starts(s, i, "<!--") {
            let end = (i + 4..s.len()).find(|&k| starts(s, k, "-->")).map_or(s.len(), |k| k + 3);
            out.kind(TokenKind::Comment, &s[i..end]);
            i = end;
            continue;
        }
        if starts(s, i, "<![CDATA[") {
            let end = (i + 9..s.len()).find(|&k| starts(s, k, "]]>")).map_or(s.len(), |k| k + 3);
            out.kind(TokenKind::String, &s[i..end]);
            i = end;
            continue;
        }
        if starts(s, i, "<!") || starts(s, i, "<?") {
            let end = (i..s.len()).find(|&k| s[k] == '>').map_or(s.len(), |k| k + 1);
            out.kind(TokenKind::Meta, &s[i..end]);
            i = end;
            continue;
        }
        let closing = s.get(i + 1) == Some(&'/');
        let name_at = if closing { i + 2 } else { i + 1 };
        if c == '<' && s.get(name_at).is_some_and(|&n| is_ident_start(n)) {
            out.kind(TokenKind::Tag, &s[i..name_at]);
            let mut j = name_at;
            while j < s.len() && (is_ident(s[j]) || matches!(s[j], '-' | ':' | '.')) {
                j += 1;
            }
            out.kind(TokenKind::Name, &s[name_at..j]);
            // Attributes until the tag closes.
            while j < s.len() && s[j] != '>' {
                let a = s[j];
                if a == '"' || a == '\'' {
                    let end = string_end(s, j, a, true, false);
                    out.kind(TokenKind::String, &s[j..end]);
                    j = end;
                } else if is_ident_start(a) {
                    let mut end = j;
                    while end < s.len() && (is_ident(s[end]) || matches!(s[end], '-' | ':' | '.')) {
                        end += 1;
                    }
                    out.kind(TokenKind::Attr, &s[j..end]);
                    j = end;
                } else if a == '/' {
                    out.kind(TokenKind::Tag, &s[j..=j]);
                    j += 1;
                } else {
                    out.plain(&s[j..=j]);
                    j += 1;
                }
            }
            if j < s.len() {
                out.kind(TokenKind::Tag, &s[j..=j]);
                j += 1;
            }
            i = j;
            continue;
        }
        if c == '&' {
            if let Some(end) = (i + 1..s.len().min(i + 12)).find(|&k| s[k] == ';').filter(|&k| {
                k > i + 1 && s[i + 1..k].iter().all(|ch| ch.is_ascii_alphanumeric() || *ch == '#')
            }) {
                out.kind(TokenKind::Symbol, &s[i..=end]);
                i = end + 1;
                continue;
            }
        }
        out.plain(&s[i..=i]);
        i += 1;
    }
}

fn css_ident_end(s: &[char], from: usize) -> usize {
    let mut j = from;
    while j < s.len() && (is_ident(s[j]) || s[j] == '-') {
        j += 1;
    }
    j
}

fn css(s: &[char], out: &mut Out) {
    let mut i = 0;
    let mut depth = 0usize;
    // Whether the statement at `i` is a declaration (`prop: value;`) rather than a selector or an at-rule.
    let declaration_at = |i: usize, depth: usize| -> bool {
        depth > 0 && (i..s.len()).find(|&k| matches!(s[k], ';' | '{' | '}')).is_none_or(|k| s[k] != '{')
    };
    let mut declaring = false;
    let mut in_value = false;
    let mut statement_start = true;
    while i < s.len() {
        let c = s[i];
        if statement_start && !c.is_whitespace() {
            declaring = declaration_at(i, depth);
            in_value = false;
            statement_start = false;
        }
        if starts(s, i, "/*") {
            let end = (i + 2..s.len()).find(|&k| starts(s, k, "*/")).map_or(s.len(), |k| k + 2);
            out.kind(TokenKind::Comment, &s[i..end]);
            i = end;
            continue;
        }
        match c {
            '{' | '}' | ';' => {
                if c == '{' {
                    depth += 1;
                } else if c == '}' {
                    depth = depth.saturating_sub(1);
                }
                out.plain(&s[i..=i]);
                statement_start = true;
                i += 1;
                continue;
            }
            '"' | '\'' => {
                let end = string_end(s, i, c, false, true);
                out.kind(TokenKind::String, &s[i..end]);
                i = end;
                continue;
            }
            '@' => {
                let end = css_ident_end(s, i + 1);
                out.kind(TokenKind::Keyword, &s[i..end]);
                i = end;
                continue;
            }
            _ => {}
        }
        if declaring {
            if !in_value && (is_ident_start(c) || c == '-') {
                let end = css_ident_end(s, i);
                out.kind(TokenKind::Attr, &s[i..end]);
                i = end;
                continue;
            }
            if c == ':' && !in_value {
                in_value = true;
                out.plain(&s[i..=i]);
                i += 1;
                continue;
            }
            if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(char::is_ascii_digit)) || (c == '#' && in_value) {
                let mut end = i + 1;
                while end < s.len() && (s[end].is_ascii_alphanumeric() || s[end] == '.' || s[end] == '%') {
                    end += 1;
                }
                out.kind(TokenKind::Number, &s[i..end]);
                i = end;
                continue;
            }
            if starts(s, i, "!important") {
                out.kind(TokenKind::Meta, &s[i..i + 10]);
                i += 10;
                continue;
            }
            if is_ident_start(c) {
                let end = css_ident_end(s, i);
                out.push((s.get(end) == Some(&'(')).then_some(TokenKind::BuiltIn), &s[i..end]);
                i = end;
                continue;
            }
        } else {
            let kind = match c {
                '.' if s.get(i + 1).is_some_and(|&n| is_ident_start(n) || n == '-') => Some((TokenKind::SelectorClass, i + 1)),
                '#' if s.get(i + 1).is_some_and(|&n| is_ident(n) || n == '-') => Some((TokenKind::SelectorId, i + 1)),
                ':' => {
                    let from = if s.get(i + 1) == Some(&':') { i + 2 } else { i + 1 };
                    Some((TokenKind::SelectorPseudo, from))
                }
                _ if is_ident_start(c) || c == '*' => Some((TokenKind::SelectorTag, i)),
                _ => None,
            };
            if let Some((kind, from)) = kind {
                let end = if c == '*' { i + 1 } else { css_ident_end(s, from).max(from) };
                out.kind(kind, &s[i..end]);
                i = end;
                continue;
            }
            if c == '[' {
                let end = (i..s.len()).find(|&k| s[k] == ']').map_or(s.len(), |k| k + 1);
                out.kind(TokenKind::SelectorAttr, &s[i..end]);
                i = end;
                continue;
            }
        }
        out.plain(&s[i..=i]);
        i += 1;
    }
}

// A console session: prompt lines (`$ cmd`, `user@host:~$ cmd`, `> cmd`) are a prompt and a bash command; other lines
// are the command's output, plain.
fn shell(s: &[char], out: &mut Out) {
    by_line(s, out, |line, out| {
        let prompt_end = if starts(line, 0, "> ") {
            Some(2)
        } else {
            (0..line.len()).find(|&k| starts(line, k, "$ ")).filter(|&k| !line[..k].contains(&' ')).map(|k| k + 2)
        };
        match prompt_end {
            Some(end) => {
                out.kind(TokenKind::Meta, &line[..end]);
                generic(&line[end..], spec("bash"), out);
            }
            None => out.plain(line),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> CodeNode {
        CodeNode::Text(s.into())
    }
    fn span(cls: &str, children: Vec<CodeNode>) -> CodeNode {
        CodeNode::Span { cls: cls.into(), children }
    }

    #[test]
    fn a_fence_word_maps_to_its_grammar_with_common_spellings() {
        assert_eq!(language_of("ts"), Some("typescript"));
        assert_eq!(language_of("Rust"), Some("rust"));
        assert_eq!(language_of("c++"), Some("cpp"));
        assert_eq!(language_of("toml"), Some("ini"), "the web UI's highlight.js had no TOML grammar; INI is the nearest");
        assert_eq!(language_of("brainfuck"), None, "an unknown language stays plain");
        assert_eq!(language_of(""), None);
        assert_eq!(language_of("rs"), None, "the web UI had no `rs` spelling");
    }

    #[test]
    fn highlight_js_spans_become_a_tree_and_text_is_decoded() {
        assert_eq!(
            parse_highlighted("<span class=\"hljs-keyword\">let</span> x = &lt;a&gt; &amp; &quot;q&quot;"),
            vec![span("hljs-keyword", vec![text("let")]), text(" x = <a> & \"q\"")]
        );
        assert_eq!(
            parse_highlighted("<span class=\"hljs-string\">\"a<span class=\"hljs-number\">1</span>\"</span>"),
            vec![span("hljs-string", vec![text("\"a"), span("hljs-number", vec![text("1")]), text("\"")])]
        );
    }

    #[test]
    fn a_span_with_several_classes_is_one_span() {
        assert_eq!(
            parse_highlighted("<span class=\"hljs-title function_\">main</span>"),
            vec![span("hljs-title function_", vec![text("main")])]
        );
    }

    #[test]
    fn only_highlight_js_classes_survive() {
        assert_eq!(parse_highlighted("<img src=x onerror=alert(1)>"), vec![text("<img src=x onerror=alert(1)>")]);
        assert_eq!(
            parse_highlighted("<span class=\"evil\" onclick=\"x\">hi</span>"),
            vec![text("<span class=\"evil\" onclick=\"x\">hi")]
        );
        assert_eq!(parse_highlighted("<span class=\"hljs-keyword a{b}\">x</span>"), vec![text("x")]);
    }

    // The kinds of the tokens with that text, in order.
    fn kinds_of(tokens: &[CodeToken], text: &str) -> Vec<Option<TokenKind>> {
        tokens.iter().filter(|t| t.text == text).map(|t| t.kind).collect()
    }

    fn joined(tokens: &[CodeToken]) -> std::string::String {
        tokens.iter().map(|t| t.text.as_str()).collect()
    }

    use TokenKind::*;

    #[test]
    fn a_fence_without_a_language_is_guessed_from_the_code() {
        let cases = [
            ("fn main() {\n    let mut v: Vec<u8> = Vec::new();\n    println!(\"{v:?}\");\n}", "rust"),
            ("def greet(name):\n    return None if not name else name", "python"),
            ("const x = await fetch('/api');\nif (x.ok === true) { console.log(x); }", "javascript"),
            ("interface User { id: number; name: string }\nexport const a: User = { id: 1, name: '' };", "typescript"),
            ("package main\nimport \"fmt\"\nfunc main() { x := 1; fmt.Println(x) }", "go"),
            ("SELECT name FROM users WHERE id = 1;", "sql"),
            ("const x = await fetch(\"/api\");\nif (x.ok) { return 1; }", "javascript"),
            ("$ cargo build --release\n$ ls target", "bash"),
            ("{\"name\": \"dissent\", \"ok\": true}", "json"),
            ("<div class=\"a\"><br/></div>", "xml"),
            ("- old\n+ new", "diff"),
            ("#include <stdio.h>\nint main() { printf(\"hi\"); return 0; }", "c"),
            (".card {\n  color: red;\n  margin: 0;\n}", "css"),
            ("name: dissent\nversion: 1\nfeatures:\n  - polls", "yaml"),
        ];
        for (code, want) in cases {
            assert_eq!(guess_language(code), Some(want), "{code}");
            assert!(highlight(code, "").is_some_and(|t| t.iter().any(|t| t.kind.is_some())), "{code} is coloured");
        }
        for plain in ["just some words", "x", "hello: there is a colon", ""] {
            assert_eq!(guess_language(plain), None, "{plain:?} stays plain");
        }
    }

    #[test]
    fn an_unknown_language_is_not_coloured() {
        assert_eq!(highlight("x", "brainfuck"), None);
        assert_eq!(highlight("x", ""), None);
    }

    #[test]
    fn the_tokens_add_up_to_the_code_in_every_language() {
        let samples = [
            r#"fn main() { let s = "a\"b"; // done
}
/* open"#,
            "x = '''multi\nline''' # c\n@deco\ndef f(): pass",
            r#"{"k": [1, -2.5e3, true, null], "s": "\u00e9"}"#,
            "key: value # c\n- item: 'x'\n---\n  n: 3",
            "[section]\nkey = \"v\" # c\n; note\nflag = true",
            "diff --git a b\n@@ -1 +1 @@\n-old\n+new\n same",
            "# Title\n- **b** and *i* `c` [t](http://x)\n```\ncode\n```\n> q",
            r#"<!DOCTYPE html><a href="x" b='y'>&amp; t</a><!-- c --><br/>"#,
            "@media (max-width: 10px) { .a > #b:hover, p::before { color: #fff !important; margin: 1.5em } }",
            "$ echo \"$HOME\" ${X} # c\noutput line",
            "SELECT count(*) FROM t WHERE a = 'x' -- c",
            "#include <stdio.h>\nint main(void) { return 0x1F; }",
            "",
            "unterminated \"string",
            "é ünïcode 'x 😀 \\",
        ];
        for lang in LANGUAGES {
            for sample in samples {
                let tokens = highlight(sample, lang).unwrap();
                assert_eq!(joined(&tokens), sample, "{lang}: {sample}");
                assert!(tokens.windows(2).all(|w| w[0].kind != w[1].kind), "{lang}: runs of one kind are merged");
                assert!(tokens.iter().all(|t| !t.text.is_empty()));
            }
        }
    }

    #[test]
    fn rust_keywords_strings_comments_lifetimes_and_macros() {
        let t = highlight(r#"pub fn run<'a>(x: &'a str) -> u32 { println!("{x}"); 42 } // end"#, "rust").unwrap();
        assert_eq!(kinds_of(&t, "pub"), [Some(Keyword)]);
        assert_eq!(kinds_of(&t, "run"), [Some(Title)]);
        assert_eq!(kinds_of(&t, "'a"), [Some(Symbol), Some(Symbol)]);
        assert_eq!(kinds_of(&t, "str"), [Some(Type)]);
        assert_eq!(kinds_of(&t, "println!"), [Some(BuiltIn)]);
        assert_eq!(kinds_of(&t, r#""{x}""#), [Some(String)]);
        assert_eq!(kinds_of(&t, "42"), [Some(Number)]);
        assert_eq!(kinds_of(&t, "// end"), [Some(Comment)]);
        let c = highlight("let c = 'x';", "rust").unwrap();
        assert_eq!(kinds_of(&c, "'x'"), [Some(String)]);
    }

    #[test]
    fn javascript_and_typescript() {
        let t = highlight("const a = `t ${x}`; function go() { return null; } obj.type", "ts").unwrap();
        assert_eq!(kinds_of(&t, "const"), [Some(Keyword)]);
        assert_eq!(kinds_of(&t, "`t ${x}`"), [Some(String)]);
        assert_eq!(kinds_of(&t, "go"), [Some(Title)]);
        assert_eq!(kinds_of(&t, "null"), [Some(Literal)]);
        let last = t.last().unwrap();
        assert_eq!((last.kind, last.text.as_str()), (None, "; } obj.type"), "a member is not a keyword");
        let js = highlight("let interface = 1", "js").unwrap();
        assert!(js.iter().all(|t| t.kind != Some(Keyword) || t.text == "let"), "a TypeScript keyword is a name in JavaScript");
    }

    #[test]
    fn python_triple_strings_decorators_and_hash_comments() {
        let t = highlight("@app.route\ndef f():\n    \"\"\"doc\"\"\"\n    return None  # no", "py").unwrap();
        assert_eq!(kinds_of(&t, "@app.route"), [Some(Meta)]);
        assert_eq!(kinds_of(&t, "f"), [Some(Title)]);
        assert_eq!(kinds_of(&t, "\"\"\"doc\"\"\""), [Some(String)]);
        assert_eq!(kinds_of(&t, "None"), [Some(Literal)]);
        assert_eq!(kinds_of(&t, "# no"), [Some(Comment)]);
    }

    #[test]
    fn c_preprocessor_and_sql_case() {
        let t = highlight("#include <x.h>\nstruct Point { int x; };", "c").unwrap();
        assert_eq!(kinds_of(&t, "#include <x.h>"), [Some(Meta)]);
        assert_eq!(kinds_of(&t, "Point"), [Some(Title)]);
        let q = highlight("Select name FROM users -- all", "sql").unwrap();
        assert_eq!(kinds_of(&q, "Select"), [Some(Keyword)]);
        assert_eq!(kinds_of(&q, "FROM"), [Some(Keyword)]);
        assert_eq!(kinds_of(&q, "-- all"), [Some(Comment)]);
    }

    #[test]
    fn json_keys_and_values() {
        let t = highlight(r#"{"a": "b", "n": -1.5, "t": true}"#, "json").unwrap();
        assert_eq!(kinds_of(&t, r#""a""#), [Some(Attr)]);
        assert_eq!(kinds_of(&t, r#""b""#), [Some(String)]);
        assert_eq!(kinds_of(&t, "-1.5"), [Some(Number)]);
        assert_eq!(kinds_of(&t, "true"), [Some(Literal)]);
    }

    #[test]
    fn yaml_and_toml() {
        let y = highlight("name: dissent # app\nlist:\n  - 3\nok: yes", "yaml").unwrap();
        assert_eq!(kinds_of(&y, "name"), [Some(Attr)]);
        assert_eq!(kinds_of(&y, "# app"), [Some(Comment)]);
        assert_eq!(kinds_of(&y, "-"), [Some(Bullet)]);
        assert_eq!(kinds_of(&y, "3"), [Some(Number)]);
        assert_eq!(kinds_of(&y, "yes"), [Some(Literal)]);
        let t = highlight("[package]\nname = \"x\"\nfast = true # c", "toml").unwrap();
        assert_eq!(kinds_of(&t, "[package]"), [Some(Section)]);
        assert_eq!(kinds_of(&t, "name"), [Some(Attr)]);
        assert_eq!(kinds_of(&t, "\"x\""), [Some(String)]);
        assert_eq!(kinds_of(&t, "true"), [Some(Literal)]);
        assert_eq!(kinds_of(&t, "# c"), [Some(Comment)]);
    }

    #[test]
    fn diff_markdown_xml_css_and_shell() {
        let d = highlight("@@ -1 +1 @@\n-a\n+b", "diff").unwrap();
        assert_eq!(kinds_of(&d, "-a"), [Some(Deletion)]);
        assert_eq!(kinds_of(&d, "+b"), [Some(Addition)]);
        let m = highlight("# T\n- **b** `c`", "md").unwrap();
        assert_eq!(kinds_of(&m, "# T"), [Some(Section)]);
        assert_eq!(kinds_of(&m, "**b**"), [Some(Strong)]);
        assert_eq!(kinds_of(&m, "`c`"), [Some(Code)]);
        let x = highlight(r#"<a href="x">&amp;</a>"#, "html").unwrap();
        assert_eq!(kinds_of(&x, "a"), [Some(Name), Some(Name)]);
        assert_eq!(kinds_of(&x, "href"), [Some(Attr)]);
        assert_eq!(kinds_of(&x, r#""x""#), [Some(String)]);
        assert_eq!(kinds_of(&x, "&amp;"), [Some(Symbol)]);
        let c = highlight("a.b:hover { color: red; width: 10px }", "css").unwrap();
        assert_eq!(kinds_of(&c, "a"), [Some(SelectorTag)]);
        assert_eq!(kinds_of(&c, ".b"), [Some(SelectorClass)]);
        assert_eq!(kinds_of(&c, ":hover"), [Some(SelectorPseudo)]);
        assert_eq!(kinds_of(&c, "color"), [Some(Attr)]);
        assert_eq!(kinds_of(&c, "10px"), [Some(Number)]);
        let sh = highlight("$ echo $HOME\nhome", "console").unwrap();
        assert_eq!(kinds_of(&sh, "echo"), [Some(BuiltIn)]);
        assert_eq!(kinds_of(&sh, "$HOME"), [Some(Variable)]);
        let s = highlight("user@host:~$ ls\nfile", "shell").unwrap();
        assert_eq!(kinds_of(&s, "user@host:~$ "), [Some(Meta)]);
    }

    #[test]
    fn every_kind_names_a_highlight_js_class() {
        let all = [
            Keyword, BuiltIn, Type, Literal, Number, String, Comment, Title, Attr, Variable, Meta, Tag, Name, Section, Bullet,
            Emphasis, Strong, Code, Link, Quote, Addition, Deletion, SelectorTag, SelectorClass, SelectorId, SelectorPseudo,
            SelectorAttr, Symbol,
        ];
        for k in all {
            assert!(k.class().starts_with("hljs-"));
        }
    }
}
