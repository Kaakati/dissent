//! External links. A link opens outside the app only after the person confirmed it, only for `http`, `https` and
//! `mailto`, and only when it is exactly a URL. The UI opens the URL [`external_url`] returns.

use url::Url;

use crate::error::{AppError, Result};

/// The schemes an external link may have.
const SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// `raw` as a link to open outside the app, or why not. It must be exactly a URL: no surrounding whitespace and no control
/// characters anywhere, which a parser would otherwise strip or encode. The scheme is compared after parsing, so
/// `JavaScript:` is `javascript`.
pub fn external_url(raw: &str) -> Result<Url> {
    if raw.chars().any(|c| c.is_control()) || raw.trim() != raw || raw.is_empty() {
        return Err("This link has hidden characters in it, so it was not opened.".into());
    }
    let url = Url::parse(raw).map_err(|_| AppError::from("This is not a link that can be opened."))?;
    if !SCHEMES.contains(&url.scheme()) {
        return Err(AppError::Message(format!("Links starting with {}: are not opened outside the app.", url.scheme())));
    }
    // A web link is written `scheme://host...`. A parser forgives `http:///host`, `https:host`, `https:\\host` and the
    // like by finding a host anyway; such a link is refused rather than guessed at.
    if url.scheme() != "mailto" {
        let after = raw.split_once(':').map_or("", |(_, rest)| rest);
        let authority = after.strip_prefix("//").and_then(|rest| rest.chars().next());
        if !authority.is_some_and(|c| c != '/' && c != '\\') {
            return Err("This link is not written the usual way, so it was not opened.".into());
        }
    }
    if url.scheme() != "mailto" && url.host_str().is_none_or(str::is_empty) {
        return Err("This link has no site in it, so it was not opened.".into());
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_links_open() {
        for ok in ["https://example.com/a?b=c#d", "http://example.com", "HTTPS://Example.com/path", "mailto:someone@example.com", "https://xn--80ak6aa92e.com/"] {
            assert!(external_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "file:///C:/Windows/System32/calc.exe",
            "file://server/share",
            "dissent://invite/abc",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox",
            "ms-settings:privacy",
            "steam://run/1",
            "about:blank",
            "https:",
            "https://",
            "http:///path",
            "https:///example.com",
            "https:example.com",
            "https:/example.com",
            "https:\\\\example.com",
            "https:/\\example.com",
            "https://\\example.com",
            "https:\\/example.com",
            "HTTPS:///example.com",
            "example.com",
            "",
        ] {
            assert!(external_url(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn hidden_characters_do_not_sneak_a_scheme_past() {
        for bad in [
            " javascript:alert(1)",
            "javascript:alert(1) ",
            "\tjavascript:alert(1)",
            "java\nscript:alert(1)",
            "java\tscript:alert(1)",
            "\u{0}https://example.com",
            "https://example.com\u{7}",
            "https://exa\rmple.com",
            "\u{1b}https://example.com",
            "https://example.com\n",
            " https://example.com",
        ] {
            assert!(external_url(bad).is_err(), "{bad:?} must be refused");
        }
    }
}
