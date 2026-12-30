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
//! 4. Removed paths: no source names the old re-export modules (`ui::modal`, `ui::avatar::`, `ui::popover::`,
//!    `ui::toast::`, `ui::menu::`); import from the level instead (`ui::organisms::menu`, `ui::atoms::avatar` ...).
//!
//! Rules 2 and 3 are strict: any hit fails the test. There is no allowlist; a missing look is a new variant of an atom
//! or molecule, or a new palette token. Lines below a file's first `#[cfg(test)]`, comment lines, and
//! `tests.rs`/`shots.rs` files are not counted.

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
                && !before.ends_with("fn ")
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
    "text(",
    "rich_text(",
    "rich_text!",
    "span(",
    "Span::new(",
    "Text::new(",
    ".style(",
    ".font(",
    ".text_size(",
    ".size(FS_",
    ".size(tokens::FS_",
    "Border {",
    "Style {",
];

/// The `iced::widget` items a page may name: layout and the types of widget state. Anything with a look of its own
/// comes from the kit.
const LAYOUT_WIDGETS: &[&str] = &[
    "column", "Column", "row", "Row", "keyed_column", "Space", "space", "stack", "Stack", "pin", "container", "Container",
    "scrollable", "Scrollable", "mouse_area", "sensor", "responsive", "lazy", "image", "Image", "center", "opaque", "Id",
    "operation", "Button", "TextInput", "Text", "text_editor", "text", "button", "text_input",
];

/// The `iced::widget` items `text` names that a page may not: each a bare item (`iced::widget::{text, row}` gives
/// `text` and `row`) or the head of a path (`iced::widget::text_editor::Content` gives `text_editor`), checked against
/// [`LAYOUT_WIDGETS`]; a bare `text`, `button` or `text_input` is a raw widget, a path through one (`text::Span`,
/// `button::Button`) names a type.
fn foreign_widgets(text: &str) -> Vec<String> {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let joined: String = code(text).join("\n");
    for (at, _) in joined.match_indices("iced::widget::") {
        let rest = &joined[at + "iced::widget::".len()..];
        let items: Vec<String> = if let Some(inner) = rest.strip_prefix('{') {
            let mut depth = 1;
            let end = inner.char_indices().find(|(_, c)| {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            let list = &inner[..end.map_or(inner.len(), |(e, _)| e)];
            let mut depth = 0;
            let mut items = Vec::new();
            let mut item = String::new();
            for c in list.chars().chain([',']) {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    ',' if depth == 0 => {
                        items.push(item.trim().to_string());
                        item.clear();
                        continue;
                    }
                    _ => {}
                }
                item.push(c);
            }
            items
        } else {
            vec![rest.chars().take_while(|c| ident(*c) || *c == ':').collect()]
        };
        for item in items.into_iter().filter(|i| !i.is_empty() && i != "self") {
            let head: String = item.chars().take_while(|c| ident(*c)).collect();
            let is_path = item[head.len()..].trim_start().starts_with("::");
            let raw_alone = ["text", "button", "text_input"].contains(&head.as_str()) && !is_path;
            if !LAYOUT_WIDGETS.contains(&head.as_str()) || raw_alone {
                out.push(head);
            }
        }
    }
    out
}

/// Colours written out instead of read from the palette.
const COLOUR_LITERALS: &[&str] = &["Color::from_rgb", "Color {", "Color::WHITE", "Color::BLACK"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rule {
    Raw,
    Colour,
}


/// Today's counts of rules 2 and 3, per file with any.
fn counts() -> BTreeMap<(Rule, String), usize> {
    let mut map = BTreeMap::new();
    for (path, text) in sources() {
        if is_test_file(&path) || path.starts_with("ui/atomic_rules") {
            continue;
        }
        if path.starts_with("areas/") || path.starts_with("views/") {
            let n = count(&text, RAW_WIDGETS) + foreign_widgets(&text).len();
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

/// The deleted compatibility modules of `ui/` (phase 3 of `docs/design/21-atomic-ui.md`).
const REMOVED_PATHS: &[&str] = &["ui::modal", "ui::avatar::", "ui::popover::", "ui::toast::", "ui::menu::"];

/// The removed paths `line` names: each as a whole path (`crate::ui::modal::host`, not `gui::menu::` or
/// `ui::modals`); the levels' own modules (`ui::organisms::menu`, `ui::atoms::avatar`) are not these.
fn removed_paths(line: &str) -> Vec<&'static str> {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    REMOVED_PATHS
        .iter()
        .copied()
        .filter(|p| {
            line.match_indices(p).any(|(i, _)| {
                let whole_end = p.ends_with("::") || !line[i + p.len()..].chars().next().is_some_and(ident);
                !line[..i].chars().next_back().is_some_and(ident) && whole_end
            })
        })
        .collect()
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
        if !path.starts_with("ui/atomic_rules") {
            for (n, line) in text.lines().enumerate() {
                for p in removed_paths(line) {
                    bad.push(format!("{path}:{}: uses the removed path `{p}`: {}", n + 1, line.trim()));
                }
            }
        }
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
    let bad: Vec<String> = counts()
        .iter()
        .map(|((rule, path), n)| match rule {
            Rule::Raw => format!("{path}: {n} raw widget(s): use an atom or molecule, or add a variant to one"),
            Rule::Colour => format!("{path}: {n} literal colour(s): use or add a token in ui/palette.rs"),
        })
        .collect();
    assert!(bad.is_empty(), "Atomic Design rules broken (docs/design/21-atomic-ui.md):\n{}", bad.join("\n"));
}

#[test]
fn pages_name_only_layout_from_iced() {
    assert!(foreign_widgets("use iced::widget::{column, container, row, Space};").is_empty());
    assert!(foreign_widgets("use iced::widget::text_editor::{self, Content};\nlet b: iced::widget::button::Button<'a, M>;").is_empty());
    assert_eq!(foreign_widgets("use iced::widget::{column, text, tooltip};"), ["text", "tooltip"]);
    assert_eq!(foreign_widgets("let t = iced::widget::text(\"x\");"), ["text"]);
    assert!(foreign_widgets("use iced::widget::text::Span;").is_empty());
}

#[test]
fn the_counter_skips_identifiers_comments_and_tests() {
    assert_eq!(hits("icon_button(x); button(y); iced::widget::button(z)", "button("), 2);
    assert_eq!(hits("a.style(|t| x).style(move |t| y)", ".style(|"), 1);
    assert_eq!(hits("Item::new(a).radio(true)", "radio("), 0);
    assert_eq!(hits("Color { a: 0.5, ..Color::BLACK }", "Color::BLACK"), 1);
    assert_eq!(hits("container::Style { a } button::Style {", "Style {"), 2);
    assert_eq!(hits("fn dim(c: Color) -> Color {", "Color {"), 0);
    assert_eq!(hits("fn text(&mut self, id: Option<&Id>) { text(x) }", "text("), 1);
    assert_eq!(hits("fn s(t: &Theme) -> container::Style {", "Style {"), 0);
    assert_eq!(count("// button(\nbutton(\n#[cfg(test)]\nmod tests {\nbutton(\n", &["button("]), 1);
    assert_eq!(count("#[cfg(test)]\nmod shots;\nbutton(\n", &["button("]), 1);
    // A call through the kit is not raw: qualified, or bare when the file imports the name from the atoms.
    assert_eq!(hits("atoms::checkbox(x); crate::ui::atoms::slider(y)", "checkbox("), 0);
    assert_eq!(hits("crate::ui::atoms::slider(y)", "slider("), 0);
    assert_eq!(count("use crate::ui::atoms::{btn, checkbox, slider as s};\ncheckbox(a);\nslider(b);\n", &["checkbox(", "slider("]), 1);
    assert_eq!(count("use crate::ui::{atoms::{self, checkbox}, tokens};\ncheckbox(a);\n", &["checkbox("]), 0);
    assert_eq!(count("use iced::widget::checkbox;\ncheckbox(a);\niced::widget::checkbox(b);\n", &["checkbox("]), 2);
    // The removed re-export modules are caught; the levels' own modules of the same name are not.
    assert_eq!(removed_paths("use crate::ui::modal::{self, Layer};"), ["ui::modal"]);
    assert_eq!(removed_paths("crate::ui::menu::Nav::from_key(k); ui::toast::ToastKind"), ["ui::toast::", "ui::menu::"]);
    assert!(removed_paths("use crate::ui::organisms::{menu, popover, toast}; crate::ui::atoms::avatar::hue_of").is_empty());
    assert!(removed_paths("ui::organisms::menu::dropdown(x); gui::menu::open(); ui::modals").is_empty());
}
