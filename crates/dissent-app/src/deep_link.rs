//! Links that open Dissent: `dissent://invite/…`, `dissent://contact/…`, `dissent://message/…` and `dissent://link/…`.
//! The OS starts the installed app with the link as its argument, or hands the link to the running copy. This module
//! only checks a link; the UI shows what the link would do, and acts only when the person confirms in a dialog.

/// The scheme this app takes, without `://`.
pub const SCHEME: &str = "dissent";
/// The longest link taken, in bytes. A longer one is ignored.
pub const MAX_LINK_BYTES: usize = 4096;
/// The link if it is a `dissent://` URL this app takes: within the length cap, and with no control characters. The
/// scheme is matched without regard to case, as URL schemes are.
pub fn accept(raw: &str) -> Option<String> {
    if raw.len() > MAX_LINK_BYTES || raw.chars().any(char::is_control) {
        return None;
    }
    let prefix = raw.get(..SCHEME.len() + "://".len())?;
    prefix.eq_ignore_ascii_case(&format!("{SCHEME}://")).then(|| raw.to_string())
}

/// The `dissent://` links among command-line arguments. The first argument is the program itself, so it is skipped.
pub fn links_in<'a>(args: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    args.into_iter().skip(1).filter_map(accept).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dissent_link_is_accepted_whatever_the_case_of_its_scheme() {
        assert_eq!(accept("dissent://invite/abc").as_deref(), Some("dissent://invite/abc"));
        assert_eq!(accept("DISSENT://contact/dsu1x").as_deref(), Some("DISSENT://contact/dsu1x"));
    }

    #[test]
    fn other_schemes_and_plain_text_are_refused() {
        assert_eq!(accept("https://example.com/dissent://invite/abc"), None);
        assert_eq!(accept("dissentx://invite/abc"), None);
        assert_eq!(accept("dissent:/invite"), None);
        assert_eq!(accept(""), None);
    }

    #[test]
    fn a_link_over_the_length_cap_is_refused() {
        let long = format!("dissent://invite/{}", "a".repeat(MAX_LINK_BYTES));
        assert_eq!(accept(&long), None);
        let at_cap = format!("dissent://invite/{}", "a".repeat(MAX_LINK_BYTES - "dissent://invite/".len()));
        assert_eq!(at_cap.len(), MAX_LINK_BYTES);
        assert!(accept(&at_cap).is_some());
    }

    #[test]
    fn control_characters_are_refused() {
        assert_eq!(accept("dissent://invite/abc\n"), None);
        assert_eq!(accept("dissent://invite/a\u{0007}bc"), None);
        assert_eq!(accept("dissent://invite/a\tbc"), None);
    }

    #[test]
    fn only_the_arguments_after_the_program_are_read() {
        let args = ["dissent.exe", "dissent://contact/dsu1x", "--other", "dissent://link/code"];
        assert_eq!(links_in(args), ["dissent://contact/dsu1x", "dissent://link/code"]);
        assert!(links_in(["dissent://invite/abc"]).is_empty(), "the first argument is the program");
        assert!(links_in(["dissent.exe", "https://example.com"]).is_empty());
    }
}
