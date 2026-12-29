//! Character rules shared by the parsers, written to match JavaScript's regular expressions exactly, since the web UI's
//! behaviour is the specification: `\s`, `String.prototype.trim`, `\p{L}\p{N}` and `toFixed(1)`.
//!
//! The parsers work on `char`s, where the web UI worked on UTF-16 code units. The two agree everywhere except on a
//! letter outside the Basic Multilingual Plane next to a marker, which JavaScript could not see as a letter.

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

/// JavaScript's `\s`: WhiteSpace and LineTerminator. Unlike `char::is_whitespace`, it includes U+FEFF and not U+0085.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
            | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// JavaScript's `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// The characters JavaScript's `.` does not match (without the `s` flag).
pub(crate) fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `[\p{L}\p{N}]`: a letter or a number of any script.
pub fn is_letter_or_number(c: char) -> bool {
    matches!(c.general_category_group(), GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number)
}

/// `[\p{L}\p{N}_]`.
pub fn is_word_char(c: char) -> bool {
    c == '_' || is_letter_or_number(c)
}

/// The regex `\w` without the `u` flag: `[A-Za-z0-9_]`.
pub(crate) fn is_ascii_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether `s` holds `pat` at `at`.
pub(crate) fn starts_at(s: &[char], at: usize, pat: &[char]) -> bool {
    at <= s.len() && s.len() - at >= pat.len() && s[at..at + pat.len()] == *pat
}

/// The first `pat` at or after `from`, like `String.prototype.indexOf`.
pub(crate) fn index_of(s: &[char], pat: &[char], from: usize) -> Option<usize> {
    if pat.is_empty() {
        return Some(from.min(s.len()));
    }
    (from..s.len()).find(|&k| starts_at(s, k, pat))
}

pub(crate) fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

pub(crate) fn string(s: &[char]) -> String {
    s.iter().collect()
}

/// `x.toFixed(digits)` for a non-negative number. JavaScript rounds an exact tie up (1.25 gives "1.3"), where Rust's
/// formatter rounds it to even ("1.2").
pub fn to_fixed(x: f64, digits: usize) -> String {
    let scale = 10f64.powi(digits as i32);
    let doubled = x * 2.0 * scale;
    // A tie is a value exactly halfway between two steps: x * 2 * 10^digits is an odd integer, with no rounding in the
    // product (the fused multiply-add gives the product's exact error).
    let exact = x.mul_add(2.0 * scale, -doubled) == 0.0;
    if exact && doubled.fract() == 0.0 && doubled.abs() < 9.0e15 && (doubled as i64) % 2 != 0 {
        let up = ((x * scale).floor() + 1.0) / scale;
        return format!("{up:.digits$}");
    }
    format!("{x:.digits$}")
}

/// `x.toFixed(1)`.
pub fn to_fixed1(x: f64) -> String {
    to_fixed(x, 1)
}

/// `Number(x.toFixed(digits))` printed: rounded, without trailing zeros ("1.5", "2").
pub fn rounded(x: f64, digits: usize) -> String {
    let n: f64 = to_fixed(x, digits).parse().unwrap_or(x);
    format!("{n}")
}

/// The byte offset of char index `n` in `s` (the end of `s` past its last char).
pub(crate) fn byte_of_char(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(b, _)| b)
}

/// The char index of byte offset `b` in `s`. `b` must be on a char boundary.
pub(crate) fn char_of_byte(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}

/// An approximation of `a.localeCompare(b)` in en-US: case and accents are a tie-break only, and lowercase sorts
/// before uppercase. It orders names the same as the browser for the Latin letters and digits names use.
pub fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let fold = |s: &str| s.to_lowercase();
    fold(a).cmp(&fold(b)).then_with(|| {
        for (x, y) in a.chars().zip(b.chars()) {
            if x != y {
                // Lowercase first, as ICU's default collation does.
                return match (x.is_lowercase(), y.is_lowercase()) {
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    _ => x.cmp(&y),
                };
            }
        }
        a.chars().count().cmp(&b.chars().count())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_rounds_ties_up_like_javascript() {
        assert_eq!(to_fixed1(1.25), "1.3");
        assert_eq!(to_fixed1(0.25), "0.3");
        assert_eq!(to_fixed1(1.0), "1.0");
        assert_eq!(to_fixed1(9.96), "10.0");
        assert_eq!(to_fixed1(1.2345), "1.2");
        // 0.35 is not exactly representable: it is a little under, so it rounds down in both languages.
        assert_eq!(to_fixed1(0.35), "0.3");
        assert_eq!(to_fixed(1.0625, 3), "1.063");
        assert_eq!(rounded(1.50, 1), "1.5");
        assert_eq!(rounded(2.0, 3), "2");
    }

    #[test]
    fn js_space_and_trim_follow_javascript() {
        assert!(is_js_space('\u{FEFF}'));
        assert!(!is_js_space('\u{85}'));
        assert_eq!(js_trim("\u{FEFF} a \u{A0}"), "a");
    }

    #[test]
    fn word_chars_are_letters_and_numbers_of_any_script() {
        assert!(is_letter_or_number('é'));
        assert!(is_letter_or_number('٣'));
        assert!(!is_letter_or_number('_'));
        assert!(is_word_char('_'));
        assert!(!is_word_char('-'));
    }

    #[test]
    fn locale_compare_ignores_case_first() {
        use std::cmp::Ordering::*;
        assert_eq!(locale_compare("alice", "Bob"), Less);
        assert_eq!(locale_compare("a", "A"), Less);
        assert_eq!(locale_compare("Zed", "adam"), Greater);
    }
}
