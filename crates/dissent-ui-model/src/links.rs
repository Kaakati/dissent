//! Links in messages and the links Dissent opens: bare http(s) links in text (`lib/text.ts`), invite links
//! (`chat/invite-card.tsx`), message links (`chat/message-link.tsx`, `chat/message-menu.ts` `linkOf`), deep-link
//! routing (`lib/deep-link.ts`) and the confirm-before-opening dialog's address parts (`dialogs/external-link.tsx`).

use crate::markdown::url_ranges;
use crate::text::{chars, is_js_space, string};

/// A run of text: plain, or an http(s) link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPart {
    pub text: String,
    /// The address, when this run is a link (the same as `text`).
    pub href: Option<String>,
}

/// Splits text into plain runs and http(s) links, in order.
pub fn link_parts(text: &str) -> Vec<TextPart> {
    let s = chars(text);
    let mut out = Vec::new();
    let mut last = 0;
    for (start, end) in url_ranges(&s) {
        if start > last {
            out.push(TextPart { text: string(&s[last..start]), href: None });
        }
        let link = string(&s[start..end]);
        out.push(TextPart { text: link.clone(), href: Some(link) });
        last = end;
    }
    if last < s.len() {
        out.push(TextPart { text: string(&s[last..]), href: None });
    }
    out
}

// The links starting with `prefix` (matched as written, lowercase) and running to whitespace, `<`, `>`, `"` or `'`.
fn links_with_prefix(text: &str, prefix: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(k) = text[from..].find(prefix).map(|k| k + from) {
        let rest = &text[k + prefix.len()..];
        let len = rest.find(|c: char| is_js_space(c) || matches!(c, '<' | '>' | '"' | '\'')).unwrap_or(rest.len());
        if len == 0 {
            from = k + prefix.len();
            continue;
        }
        let end = k + prefix.len() + len;
        out.push((k, end));
        from = end;
    }
    out
}

// Without the punctuation a sentence puts after a link.
fn trim_sentence_end(link: &str) -> &str {
    link.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}'])
}

const INVITE_PREFIX: &str = "dissent://invite/";
const MESSAGE_PREFIX: &str = "dissent://message/";

/// The invite links in a message, without the punctuation a sentence puts after one.
pub fn invite_links(text: &str) -> Vec<String> {
    links_with_prefix(text, INVITE_PREFIX).into_iter().map(|(a, b)| trim_sentence_end(&text[a..b]).to_string()).collect()
}

/// The body a message with one invite link shows: with only a short label beside the link ("Join X: <link>"), the
/// label, and the invite card carries the link. Any other text is shown as written.
pub fn invite_body_text(text: &str) -> String {
    let found = links_with_prefix(text, INVITE_PREFIX);
    if found.len() != 1 {
        return text.to_string();
    }
    let (a, b) = found[0];
    let without = format!("{}{}", &text[..a], &text[b..]);
    let edge = |c: char| is_js_space(c) || matches!(c, ':' | '\u{2013}' | '\u{2014}' | '-');
    let label = without.trim_matches(edge);
    if label.encode_utf16().count() <= 60 && !label.contains('\n') {
        label.to_string()
    } else {
        text.to_string()
    }
}

/// Where a message lives, as a message link names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessagePlace {
    Channel { community: String, channel: String },
    /// A direct conversation, by the peer's root id.
    Dm { peer: String },
    Group { group: String },
}

/// A message a link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLink {
    pub place: MessagePlace,
    pub message_id: String,
}

/// The message a `dissent://message/...` link names: `<community>/<channel>/<id>`, `dm/<peer>/<id>` or
/// `group/<group>/<id>`. `None` when the link is not one of ours.
pub fn ref_of_link(link: &str) -> Option<MessageLink> {
    let rest = link.strip_prefix(MESSAGE_PREFIX).unwrap_or(link);
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let (a, b, id) = (parts[0], parts[1], parts[2]);
    let place = match a {
        "dm" => MessagePlace::Dm { peer: b.into() },
        "group" => MessagePlace::Group { group: b.into() },
        _ => MessagePlace::Channel { community: a.into(), channel: b.into() },
    };
    Some(MessageLink { place, message_id: id.into() })
}

/// The message links in a body, without the punctuation a sentence puts after one.
pub fn message_links(text: &str) -> Vec<MessageLink> {
    links_with_prefix(text, MESSAGE_PREFIX).into_iter().filter_map(|(a, b)| ref_of_link(trim_sentence_end(&text[a..b]))).collect()
}

/// The link to a message, as "Copy Message Link" writes it.
pub fn message_link(place: &MessagePlace, message_id: &str) -> String {
    match place {
        MessagePlace::Channel { community, channel } => format!("{MESSAGE_PREFIX}{community}/{channel}/{message_id}"),
        MessagePlace::Dm { peer } => format!("{MESSAGE_PREFIX}dm/{peer}/{message_id}"),
        MessagePlace::Group { group } => format!("{MESSAGE_PREFIX}group/{group}/{message_id}"),
    }
}

/// What a `dissent://` link opens. Joining, adding a contact and approving a device still wait for a button press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepLink {
    Invite,
    Contact,
    Message,
    /// `recover/`, `approve/` or `guardians/`: the recovery flows.
    Recovery,
    /// `link/`: a device link code for Settings > Devices.
    DeviceLink,
}

/// The message shown for a link Dissent cannot open.
pub const NOT_OPENABLE: &str = "That link isn't one Dissent can open.";

/// What a deep link opens, by its start (the scheme and kind ignore case), or `None` for a link that is refused with
/// [`NOT_OPENABLE`].
pub fn deep_link_kind(link: &str) -> Option<DeepLink> {
    let lower = link.get(..20.min(link.len())).unwrap_or(link).to_ascii_lowercase();
    let rest = lower.strip_prefix("dissent://")?;
    let kinds = [
        ("invite/", DeepLink::Invite),
        ("contact/", DeepLink::Contact),
        ("message/", DeepLink::Message),
        ("recover/", DeepLink::Recovery),
        ("approve/", DeepLink::Recovery),
        ("guardians/", DeepLink::Recovery),
        ("link/", DeepLink::DeviceLink),
    ];
    kinds.into_iter().find(|(p, _)| rest.starts_with(p)).map(|(_, k)| k)
}

/// Where a link pressed in the app goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRoute {
    /// A `dissent:` link: handled in the app (see [`deep_link_kind`]).
    Internal,
    /// http, https or mailto: confirmed, then opened in the browser.
    External,
    /// Not a URL, or another scheme: not opened.
    Refused,
}

/// Where a pressed link goes. The web UI's same-origin `page` case has no meaning outside a web view.
pub fn route_link(href: &str) -> LinkRoute {
    match url::Url::parse(href) {
        Ok(url) if url.scheme() == "dissent" => LinkRoute::Internal,
        Ok(url) if matches!(url.scheme(), "http" | "https" | "mailto") => LinkRoute::External,
        _ => LinkRoute::Refused,
    }
}

/// An address split for the confirm dialog: the scheme (with any user name), the host in bold, and the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressParts {
    pub scheme: String,
    pub host: String,
    pub rest: String,
}

/// The address split for showing: scheme, host (as the browser sees it, so punycode stays punycode), and the rest. A
/// password is never shown. `None` when the address does not parse.
pub fn address_parts(href: &str) -> Option<AddressParts> {
    let url = url::Url::parse(href).ok()?;
    let search = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    let hash = url.fragment().map(|f| format!("#{f}")).unwrap_or_default();
    if url.scheme() == "mailto" {
        return Some(AddressParts { scheme: "mailto:".into(), host: url.path().into(), rest: search });
    }
    let userinfo = if url.username().is_empty() {
        String::new()
    } else {
        format!("{}{}@", url.username(), if url.password().is_some() { ":…" } else { "" })
    };
    let host = match (url.host_str(), url.port()) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.to_string(),
        _ => String::new(),
    };
    let path = if url.path() == "/" && search.is_empty() && hash.is_empty() { "" } else { url.path() };
    Some(AddressParts { scheme: format!("{}://{userinfo}", url.scheme()), host, rest: format!("{path}{search}{hash}") })
}

/// How much of a long address shows on each side of the cut.
const KEEP_START: usize = 60;
const KEEP_END: usize = 24;

/// The part after the host, cut in the middle when it is long, so where it goes and how it ends both show.
pub fn short_rest(rest: &str) -> String {
    let s = chars(rest);
    if s.len() <= KEEP_START + KEEP_END + 1 {
        return rest.to_string();
    }
    format!("{}…{}", string(&s[..KEEP_START]), string(&s[s.len() - KEEP_END..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_parts_split_http_links_out() {
        assert_eq!(
            link_parts("see https://a.example/x, ok"),
            vec![
                TextPart { text: "see ".into(), href: None },
                TextPart { text: "https://a.example/x,".into(), href: Some("https://a.example/x,".into()) },
                TextPart { text: " ok".into(), href: None },
            ]
        );
        assert_eq!(link_parts("ftp://a.example"), vec![TextPart { text: "ftp://a.example".into(), href: None }]);
        assert!(link_parts("").is_empty());
    }

    #[test]
    fn invite_links_drop_sentence_punctuation_and_a_short_label_stays() {
        let text = "Join Rustaceans: dissent://invite/abc123.";
        assert_eq!(invite_links(text), ["dissent://invite/abc123"]);
        assert_eq!(invite_body_text(text), "Join Rustaceans");
        assert_eq!(invite_body_text("dissent://invite/a dissent://invite/b"), "dissent://invite/a dissent://invite/b");
        let long = format!("{} dissent://invite/a", "x".repeat(61));
        assert_eq!(invite_body_text(&long), long);
        assert_eq!(invite_body_text("a\nb dissent://invite/a"), "a\nb dissent://invite/a");
        assert_eq!(invite_body_text("— dissent://invite/a —"), "");
        assert!(invite_links("dissent://invite/").is_empty());
    }

    #[test]
    fn message_links_name_a_channel_dm_or_group_message() {
        let channel = MessagePlace::Channel { community: "c".into(), channel: "h".into() };
        assert_eq!(message_link(&channel, "m"), "dissent://message/c/h/m");
        assert_eq!(ref_of_link("dissent://message/c/h/m"), Some(MessageLink { place: channel, message_id: "m".into() }));
        assert_eq!(
            ref_of_link("dissent://message/dm/p/m").map(|r| r.place),
            Some(MessagePlace::Dm { peer: "p".into() })
        );
        assert_eq!(
            ref_of_link(&message_link(&MessagePlace::Group { group: "g".into() }, "m")).map(|r| r.place),
            Some(MessagePlace::Group { group: "g".into() })
        );
        assert_eq!(ref_of_link("dissent://message/a/b"), None);
        assert_eq!(ref_of_link("dissent://message/a//m"), None);
        let found = message_links("look: dissent://message/c/h/m). and dissent://message/x");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].message_id, "m");
    }

    #[test]
    fn deep_links_route_by_their_start() {
        assert_eq!(deep_link_kind("dissent://invite/x"), Some(DeepLink::Invite));
        assert_eq!(deep_link_kind("DISSENT://Contact/x"), Some(DeepLink::Contact));
        assert_eq!(deep_link_kind("dissent://message/a/b/c"), Some(DeepLink::Message));
        assert_eq!(deep_link_kind("dissent://guardians/x"), Some(DeepLink::Recovery));
        assert_eq!(deep_link_kind("dissent://approve/x"), Some(DeepLink::Recovery));
        assert_eq!(deep_link_kind("dissent://link/x"), Some(DeepLink::DeviceLink));
        assert_eq!(deep_link_kind("dissent://other/x"), None);
        assert_eq!(deep_link_kind("https://invite/x"), None);
    }

    #[test]
    fn pressed_links_route_by_scheme() {
        assert_eq!(route_link("https://a.example"), LinkRoute::External);
        assert_eq!(route_link("mailto:a@b.example"), LinkRoute::External);
        assert_eq!(route_link("dissent://invite/x"), LinkRoute::Internal);
        assert_eq!(route_link("javascript:alert(1)"), LinkRoute::Refused);
        assert_eq!(route_link("not a url"), LinkRoute::Refused);
    }

    #[test]
    fn address_parts_show_the_host_and_hide_a_password() {
        assert_eq!(
            address_parts("https://user:pw@a.example:8443/p?q=1#h"),
            Some(AddressParts { scheme: "https://user:…@".into(), host: "a.example:8443".into(), rest: "/p?q=1#h".into() })
        );
        assert_eq!(
            address_parts("https://a.example/"),
            Some(AddressParts { scheme: "https://".into(), host: "a.example".into(), rest: "".into() })
        );
        assert_eq!(address_parts("https://bücher.example").map(|p| p.host), Some("xn--bcher-kva.example".into()));
        assert_eq!(
            address_parts("mailto:a@b.example?subject=x"),
            Some(AddressParts { scheme: "mailto:".into(), host: "a@b.example".into(), rest: "?subject=x".into() })
        );
    }

    #[test]
    fn a_long_rest_is_cut_in_the_middle() {
        let short = "a".repeat(85);
        assert_eq!(short_rest(&short), short);
        let long = format!("{}{}", "a".repeat(60), "b".repeat(40));
        assert_eq!(short_rest(&long), format!("{}…{}", "a".repeat(60), "b".repeat(24)));
    }
}
