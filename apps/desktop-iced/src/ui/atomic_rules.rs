//! Atomic Design rules (`docs/design/21-atomic-ui.md`), checked on the crate's source text.
//!
//! 1. Levels: atoms use no molecule, organism or template and no `dissent_core`/`dissent_app` type; molecules use no
//!    organism or template and neither crate; organisms use no template. No level of `ui/` uses `areas`, `views` or
//!    `app`.
//! 2. Raw widgets: files under `areas/` and `views/` build no styled iced widget themselves (`button(`,
//!    `text_input(`, `.style(|`, a literal `Border {` ...): they use atoms and molecules. A call through the kit
//!    (`atoms::checkbox(`, or a bare `checkbox(` imported from `crate::ui::atoms`) is not counted.
//! 3. Colours: no literal colour (`Color::from_rgb*`, `Color { .. }`, `Color::WHITE`/`BLACK`) outside
//!    `ui/palette.rs` and `ui/tokens.rs`.
//!
//! Rules 2 and 3 hold today's offenders in the allowlist files under `ui/atomic_allowlist/` (one per area, so moving
//! areas in parallel touches different files). A line is `<rule> <path> <count>`. The test fails when a file's count
//! differs from its line in either direction, when a file not listed has any, and when a listed file has none: the
//! list can only shrink. Lines below a file's first `#[cfg(test)]`, comment lines, and `tests.rs`/`shots.rs` files are
//! not counted.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` file under `src/`, as (`areas/chat/view.rs`, text).
fn sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).expect("read src").flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path.strip_prefix(root).expect("under src").to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read_to_string(&path).expect("read source")));
            }
        }
    }
    let root = src();
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

/// The lines that are code: no comment lines, and nothing from the first inline `#[cfg(test)] mod x {` on (a
/// `#[cfg(test)] mod x;` declaration is skipped alone; other test-only items count).
fn code(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == "#[cfg(test)]" {
            let next = lines.get(i + 1).map_or("", |l| l.trim());
            let is_mod = next.starts_with("mod ") || next.starts_with("pub mod ") || next.starts_with("pub(crate) mod ") || next.starts_with("pub(super) mod ");
            match (is_mod, next.ends_with('{')) {
                (true, true) => break,
                (true, false) => i += 2,
                // A test-only item among the code: count it like the rest.
                (false, _) => i += 1,
            }
            continue;
        }
        out.push(lines[i]);
        i += 1;
    }
    out
}

fn is_test_file(path: &str) -> bool {
    path.ends_with("/tests.rs") || path.ends_with("/shots.rs") || path == "testing.rs" || path.ends_with("/snapshot.rs")
}

/// How often `pattern` occurs in `line` where it does not continue an identifier or call a method (`button(` but not
/// `icon_button(` or `.radio(`) and is not a return type (`-> Style {`, `-> Color {`).
fn hits(line: &str, pattern: &str) -> usize {
    hits_in(line, pattern, &BTreeSet::new())
}

/// [`hits`], not counting a call that goes through the kit: `atoms::checkbox(`, or a bare `checkbox(` in a file whose
/// `checkbox` is imported from `crate::ui::atoms` (`kit`, from [`kit_names`]).
fn hits_in(line: &str, pattern: &str, kit: &BTreeSet<String>) -> usize {
    let name = pattern.strip_suffix('(').filter(|n| n.chars().all(|c| c.is_alphanumeric() || c == '_'));
    let starts_ident = pattern.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_');
    let call = pattern.ends_with('(');
    line.match_indices(pattern)
        .filter(|(i, _)| {
            let before = &line[..*i];
            let path_start = before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_' || c == ':');
            let through_kit = name.is_some_and(|n| before.ends_with("atoms::") || (!before.ends_with(':') && kit.contains(n)));
            (!starts_ident || !before.chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || (call && c == '.')))
                && !path_start.trim_end().ends_with("->")
                && !through_kit
        })
        .count()
}

/// The names a file imports from the kit's atoms: `use crate::ui::atoms::{checkbox, slider};`, `use
/// crate::ui::atoms::checkbox;`, also nested (`use crate::ui::{atoms::{checkbox}, ..}`). Renamed imports (`x as y`)
/// are left out: the new name is not a raw widget's.
fn kit_names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let code: Vec<&str> = code(text);
    let mut i = 0;
    while i < code.len() {
        let line = code[i].trim_start();
        if !(line.starts_with("use ") || line.starts_with("pub use ")) {
            i += 1;
            continue;
        }
        let mut stmt = String::new();
        while i < code.len() {
            stmt.push_str(code[i]);
            stmt.push(' ');
            i += 1;
            if stmt.trim_end().ends_with(';') {
                break;
            }
        }
        for (at, _) in stmt.match_indices("atoms::") {
            if !stmt[..at].contains("ui::") {
                continue;
            }
            let rest = &stmt[at + "atoms::".len()..];
            let list = match rest.strip_prefix('{') {
                Some(inner) => {
                    let mut depth = 1;
                    let end = inner.char_indices().find(|(_, c)| {
                        match c {
                            '{' => depth += 1,
                            '}' => depth -= 1,
                            _ => {}
                        }
                        depth == 0
                    });
                    inner[..end.map_or(inner.len(), |(e, _)| e)].to_string()
                }
                None => rest.split(';').next().unwrap_or("").to_string(),
            };
            // Top-level items only: `avatar::{X}` and `x as y` are skipped.
            let mut depth = 0;
            let mut item = String::new();
            for c in list.chars().chain([',']) {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    ',' if depth == 0 => {
                        let t = item.trim();
                        if !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || c == '_') {
                            names.insert(t.to_string());
                        }
                        item.clear();
                        continue;
                    }
                    _ => {}
                }
                item.push(c);
            }
        }
    }
    names
}

fn count(text: &str, patterns: &[&str]) -> usize {
    let kit = kit_names(text);
    code(text).into_iter().map(|l| patterns.iter().map(|p| hits_in(l, p, &kit)).sum::<usize>()).sum()
}

/// Raw iced widgets and inline styles a page builds itself instead of using an atom or molecule.
const RAW_WIDGETS: &[&str] = &[
    "button(",
    "text_input(",
    "text_editor(",
    "checkbox(",
    "toggler(",
    "slider(",
    "pick_list(",
    "radio(",
    "progress_bar(",
    "tooltip(",
    ".style(|",
    ".style(move |",
    "Border {",
    "Style {",
];

/// Colours written out instead of read from the palette.
const COLOUR_LITERALS: &[&str] = &["Color::from_rgb", "Color {", "Color::WHITE", "Color::BLACK"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rule {
    Raw,
    Colour,
}

impl Rule {
    fn name(self) -> &'static str {
        match self {
            Rule::Raw => "raw",
            Rule::Colour => "colour",
        }
    }
}

/// The allowlist file a source file's lines live in: `areas-chat` for `areas/chat/...`, else the first directory
/// (`views`, `ui`, ...), or `root` for a file directly in `src/`.
fn group(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["areas", area, _, ..] => format!("areas-{area}"),
        [dir, _, ..] => dir.to_string(),
        _ => "root".into(),
    }
}

fn allow_dir() -> PathBuf {
    src().join("ui/atomic_allowlist")
}

/// (rule, path) -> count, from every allowlist file. Lines starting with `#` are comments.
fn allowlist() -> BTreeMap<(Rule, String), usize> {
    let mut map = BTreeMap::new();
    for entry in std::fs::read_dir(allow_dir()).expect("ui/atomic_allowlist").flatten() {
        let file = entry.path();
        let text = std::fs::read_to_string(&file).expect("read allowlist");
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let f: Vec<&str> = line.split_whitespace().collect();
            let [rule, path, n] = f.as_slice() else { panic!("{}: bad line {line:?}", file.display()) };
            let rule = match *rule {
                "raw" => Rule::Raw,
                "colour" => Rule::Colour,
                other => panic!("{}: unknown rule {other:?}", file.display()),
            };
            let stem = file.file_stem().unwrap().to_string_lossy().to_string();
            assert_eq!(group(path), stem, "{path} belongs in {}.txt", group(path));
            map.insert((rule, path.to_string()), n.parse().unwrap_or_else(|_| panic!("{line:?}: bad count")));
        }
    }
    map
}

/// Today's counts of rules 2 and 3, per file with any.
fn counts() -> BTreeMap<(Rule, String), usize> {
    let mut map = BTreeMap::new();
    for (path, text) in sources() {
        if is_test_file(&path) || path.starts_with("ui/atomic_rules") {
            continue;
        }
        if path.starts_with("areas/") || path.starts_with("views/") {
            let n = count(&text, RAW_WIDGETS);
            if n > 0 {
                map.insert((Rule::Raw, path.clone()), n);
            }
        }
        if path != "ui/palette.rs" && path != "ui/tokens.rs" {
            let n = count(&text, COLOUR_LITERALS);
            if n > 0 {
                map.insert((Rule::Colour, path.clone()), n);
            }
        }
    }
    map
}

/// The allowlist files as they should read for today's counts.
fn regenerated(counts: &BTreeMap<(Rule, String), usize>) -> BTreeMap<String, String> {
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for ((rule, path), n) in counts {
        files.entry(group(path)).or_default().push_str(&format!("{} {path} {n}\n", rule.name()));
    }
    files
}

#[test]
fn each_level_uses_only_the_levels_below_it() {
    let app = ["crate::areas", "crate::views", "crate::app::", "crate::{app"];
    let engine = ["dissent_core", "dissent_app"];
    let rules: [(&str, Vec<&str>); 4] = [
        ("ui/atoms/", [&["molecules", "organisms", "templates"][..], &engine, &app].concat()),
        ("ui/molecules/", [&["organisms", "templates"][..], &engine, &app].concat()),
        ("ui/organisms/", [&["templates"][..], &app].concat()),
        ("ui/templates/", app.to_vec()),
    ];
    let mut bad = Vec::new();
    for (path, text) in sources() {
        for (dir, banned) in &rules {
            if !path.starts_with(dir) {
                continue;
            }
            for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                for b in banned.iter().filter(|b| line.contains(*b)) {
                    bad.push(format!("{path}:{}: uses `{b}`: {}", n + 1, line.trim()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "a level reaches above itself (docs/design/21-atomic-ui.md):\n{}", bad.join("\n"));
}

#[test]
fn pages_use_atoms_and_colours_come_from_the_palette() {
    let now = counts();
    let allowed = allowlist();
    let mut bad = Vec::new();
    for (key, n) in &now {
        match allowed.get(key) {
            None => bad.push(format!("{} {}: {n} new (use an atom or molecule, or a palette colour)", key.0.name(), key.1)),
            Some(a) if n > a => bad.push(format!("{} {}: {n}, more than the {a} allowed", key.0.name(), key.1)),
            Some(a) if n < a => bad.push(format!("{} {}: {n} now, lower its line from {a} to {n}", key.0.name(), key.1)),
            Some(_) => {}
        }
    }
    for key in allowed.keys().filter(|k| !now.contains_key(*k)) {
        bad.push(format!("{} {}: none left, remove its line", key.0.name(), key.1));
    }
    if !bad.is_empty() {
        let files = regenerated(&now);
        let listing: String = files.iter().map(|(f, body)| format!("--- ui/atomic_allowlist/{f}.txt\n{body}")).collect();
        panic!("the atomic allowlist is out of date:\n{}\n\nToday's counts, by file:\n{listing}", bad.join("\n"));
    }
}

#[test]
fn the_counter_skips_identifiers_comments_and_tests() {
    assert_eq!(hits("icon_button(x); button(y); iced::widget::button(z)", "button("), 2);
    assert_eq!(hits("a.style(|t| x).style(move |t| y)", ".style(|"), 1);
    assert_eq!(hits("Item::new(a).radio(true)", "radio("), 0);
    assert_eq!(hits("Color { a: 0.5, ..Color::BLACK }", "Color::BLACK"), 1);
    assert_eq!(hits("container::Style { a } button::Style {", "Style {"), 2);
    assert_eq!(hits("fn dim(c: Color) -> Color {", "Color {"), 0);
    assert_eq!(hits("fn s(t: &Theme) -> container::Style {", "Style {"), 0);
    assert_eq!(count("// button(\nbutton(\n#[cfg(test)]\nmod tests {\nbutton(\n", &["button("]), 1);
    assert_eq!(count("#[cfg(test)]\nmod shots;\nbutton(\n", &["button("]), 1);
    // A call through the kit is not raw: qualified, or bare when the file imports the name from the atoms.
    assert_eq!(hits("atoms::checkbox(x); crate::ui::atoms::slider(y)", "checkbox("), 0);
    assert_eq!(hits("crate::ui::atoms::slider(y)", "slider("), 0);
    assert_eq!(count("use crate::ui::atoms::{btn, checkbox, slider as s};\ncheckbox(a);\nslider(b);\n", &["checkbox(", "slider("]), 1);
    assert_eq!(count("use crate::ui::{atoms::{self, checkbox}, tokens};\ncheckbox(a);\n", &["checkbox("]), 0);
    assert_eq!(count("use iced::widget::checkbox;\ncheckbox(a);\niced::widget::checkbox(b);\n", &["checkbox("]), 2);
    assert_eq!(group("areas/chat/view.rs"), "areas-chat");
    assert_eq!(group("views/parts.rs"), "views");
    assert_eq!(group("desktop.rs"), "root");
}

/// Writes the allowlist files for today's counts (only for setting the list up or after a large move).
#[test]
#[ignore = "rewrites ui/atomic_allowlist: cargo test -p dissent-desktop-iced --lib write_atomic_allowlist -- --ignored"]
fn write_atomic_allowlist() {
    let dir = allow_dir();
    std::fs::create_dir_all(&dir).unwrap();
    for old in std::fs::read_dir(&dir).unwrap().flatten() {
        std::fs::remove_file(old.path()).unwrap();
    }
    for (file, body) in regenerated(&counts()) {
        let head = "# Atomic Design allowlist (docs/design/21-atomic-ui.md): `<rule> <path> <count>`, today's offenders only.\n# Lower a count as a file moves to atoms and molecules; remove the line at zero. Never raise one.\n";
        std::fs::write(dir.join(format!("{file}.txt")), format!("{head}{body}")).unwrap();
    }
}
