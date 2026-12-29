//! Where a link goes (`lib/deep-link.ts` and `routeLink` in `external-link.tsx`): pure rules, no engine.

use dissent_core::RootId;
use dissent_ui_model::links::{self, DeepLink, MessageLink, NOT_OPENABLE};

/// The message for a message link this device cannot show.
pub const MESSAGE_MISSING: &str = "You can't see that message on this device.";

/// What a link does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// An `http`, `https` or `mailto` link: confirm, then the browser. `claimed` is the host the link's text named when
    /// it differs from where it goes.
    External { href: String, claimed: Option<String> },
    /// `dissent://invite/…`: the Join server dialog.
    Invite(String),
    /// `dissent://contact/…`: the Add contact dialog for this user id.
    Contact { link: String, id: String },
    /// `dissent://message/…`: go to the message.
    Message(MessageLink),
    /// `dissent://recover|approve|guardians/…`: the recovery flows.
    Recovery(String),
    /// `dissent://link/…`: Settings › Devices with the code filled in.
    DeviceLink(String),
    /// Not opened; the text says why.
    Refused(String),
}

/// Routes a link the person clicked. `label` is the link's text, for the mismatched-site warning.
pub fn route(href: &str, label: &str) -> Route {
    let lower = href.get(..href.len().min(12)).unwrap_or(href).to_ascii_lowercase();
    if lower.starts_with("dissent:") {
        return deep(href);
    }
    match dissent_app::links::external_url(href) {
        Ok(_) => Route::External { href: href.to_string(), claimed: if label.is_empty() { None } else { dissent_ui_model::markdown::mismatched_host(label, href) } },
        Err(e) => Route::Refused(e.to_string()),
    }
}

/// Routes a `dissent://` link, from a click or from the OS (a second launch, the browser).
pub fn deep(raw: &str) -> Route {
    let Some(link) = dissent_app::deep_link::accept(raw) else { return Route::Refused(NOT_OPENABLE.into()) };
    match links::deep_link_kind(&link) {
        Some(DeepLink::Invite) => Route::Invite(link),
        Some(DeepLink::Contact) => match contact_id(&link) {
            Ok(Some(id)) => Route::Contact { link, id },
            Ok(None) => Route::Refused(NOT_OPENABLE.into()),
            Err(e) => Route::Refused(e),
        },
        Some(DeepLink::Message) => links::ref_of_link(&link).map_or(Route::Refused(NOT_OPENABLE.into()), Route::Message),
        Some(DeepLink::Recovery) => Route::Recovery(link),
        Some(DeepLink::DeviceLink) => Route::DeviceLink(link),
        None => Route::Refused(NOT_OPENABLE.into()),
    }
}

/// The user id behind a contact link (`parseAddressInput`): `None` when the link carries no address, an error when
/// the address is broken or names a server or a device.
pub fn contact_id(link: &str) -> Result<Option<String>, String> {
    let squeezed: String = link.chars().filter(|c| !c.is_whitespace()).collect();
    let rest = match squeezed.get(..18) {
        Some(p) if p.eq_ignore_ascii_case("dissent://contact/") => &squeezed[18..],
        _ => squeezed.as_str(),
    };
    let b = rest.as_bytes();
    if b.len() < 4 || !b[..2].eq_ignore_ascii_case(b"ds") || !b[2].is_ascii_alphabetic() || b[3] != b'1' {
        return Ok(None);
    }
    let kind = match b[2].to_ascii_lowercase() {
        b'u' => "user",
        b's' => "server",
        b'd' => "device",
        _ => return Err("That is not a Dissent address.".into()),
    };
    if kind != "user" {
        return Err(format!("That is a {kind} address. Ask for a person's contact link."));
    }
    RootId::parse_address(rest).map(|id| Some(id.to_string())).map_err(|e| e.to_string())
}
