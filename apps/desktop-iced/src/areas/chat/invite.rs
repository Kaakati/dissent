//! The invite card under a message with a `dissent://invite/...` link (`invite-card.tsx`), a chat feature organism.
//!
//! The preview comes from the engine, which asks a member of the server, so the app never fetches a link itself. Asking
//! a member reaches the devices and relay the link names, and whoever posted the link may run them, so nothing is
//! asked until the viewer presses Show preview (privacy audit P-04). That holds on every network setting, not only
//! behind relays or Tor. A preview asked for once this session shows at once wherever the link appears again.
//!
//! Resolved, the card is the server card (banner, icon, name, counts, description) with one wide button under it: Join,
//! Joining…, Joined (opens the server; also for a server this device is already in), or Invite expired or revoked.

use std::sync::Arc;

use dissent_core::{InvitePreviewView, InviteStatus};
use iced::widget::{column, container, text};
use iced::{Alignment, Element, Length, Padding};

use super::Msg;
use crate::store::lru::Lru;
use crate::ui::atoms::{btn, button_with, muted, tip, ButtonKind, TipPosition};
use crate::ui::icons::Icons;
use crate::ui::organisms::server_card;
use crate::ui::{fonts, style, tokens, ImageCache};

/// Invite previews kept for the session (a preview shown once shows again without a click).
pub const INVITES: usize = 64;

/// The closed card's widest (`max-w-[400px]`).
const NOTE_MAX_W: f32 = 400.0;

/// One link's card, once Show preview was pressed. A link with no entry shows the closed card.
#[derive(Clone, Debug)]
pub enum InviteCard {
    Loading,
    Ready { preview: Arc<InvitePreviewView>, joining: bool },
    Failed(String),
}

/// The resolved card's button (`buttonLabel` in `invite-card.tsx`), in that order of precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinButton {
    /// Already a member: "Joined", pressing it opens the server.
    Open,
    /// The invite was revoked or has expired: disabled.
    Dead,
    /// A join is running: disabled.
    Joining,
    Join,
}

impl JoinButton {
    pub fn of(p: &InvitePreviewView, joining: bool) -> Self {
        if p.already_member {
            Self::Open
        } else if matches!(p.invite, InviteStatus::Revoked | InviteStatus::Expired) {
            Self::Dead
        } else if joining {
            Self::Joining
        } else {
            Self::Join
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Joined",
            Self::Dead => "Invite expired or revoked",
            Self::Joining => "Joining…",
            Self::Join => "Join",
        }
    }
}

/// The invite cards of the session, by link.
pub struct Invites {
    cards: Lru<String, InviteCard>,
}

impl Default for Invites {
    fn default() -> Self {
        Self { cards: Lru::new(INVITES) }
    }
}

impl Invites {
    pub fn get(&self, link: &str) -> Option<&InviteCard> {
        self.cards.get(&link.to_string())
    }

    /// Show preview (or Try again) was pressed: the card loads.
    pub fn show(&mut self, link: String) {
        *self.cards.touch(link, || InviteCard::Loading) = InviteCard::Loading;
    }

    pub fn loaded(&mut self, link: String, result: Result<Arc<InvitePreviewView>, String>) {
        *self.cards.touch(link, || InviteCard::Loading) = match result {
            Ok(preview) => InviteCard::Ready { preview, joining: false },
            Err(e) => InviteCard::Failed(e),
        };
    }

    /// Join was pressed: true when a join should start (the card offers Join and none is running).
    pub fn start_join(&mut self, link: &str) -> bool {
        match self.cards.get_mut(&link.to_string()) {
            Some(InviteCard::Ready { preview, joining }) if JoinButton::of(preview, *joining) == JoinButton::Join => {
                *joining = true;
                true
            }
            _ => false,
        }
    }

    /// A join finished. Joined, the card says Joined (as `setLoaded({ ...preview, already_member: true })`); failed, it
    /// offers Join again.
    pub fn joined(&mut self, link: &str, ok: bool) {
        if let Some(InviteCard::Ready { preview, joining }) = self.cards.get_mut(&link.to_string()) {
            *joining = false;
            if ok {
                Arc::make_mut(preview).already_member = true;
            }
        }
    }

    /// The icon and banner files the resolved cards show, for the shell's image cache: (avatars, pictures).
    pub fn wanted_pictures(&self) -> (Vec<String>, Vec<String>) {
        let mut out = (Vec::new(), Vec::new());
        for (_, card) in self.cards.iter() {
            if let InviteCard::Ready { preview, .. } = card {
                let (icon, banner) = server_card::picture_paths(preview);
                out.0.extend(icon.map(str::to_string));
                out.1.extend(banner.map(str::to_string));
            }
        }
        out
    }
}

/// The card for `link` in its state: closed, loading, failed, or the server card with its button.
pub fn card<'a>(invites: &'a Invites, link: &str, icons: &Icons, images: Option<&'a ImageCache>) -> Element<'a, Msg> {
    let note = |title: &'static str, line: String, action: Option<Element<'a, Msg>>| -> Element<'a, Msg> {
        let mut c = column![
            text(title).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
            muted(line).size(tokens::FS_SM)
        ]
        .spacing(tokens::S1);
        if let Some(a) = action {
            c = c.push(container(a).padding(Padding { top: tokens::S2, ..Padding::ZERO }));
        }
        container(c).padding(tokens::S4).width(Length::Fill).max_width(NOTE_MAX_W).style(style::container::sidebar_note).into()
    };
    match invites.get(link) {
        None => note(
            "Invite to a server",
            "Showing the preview contacts the devices this link names, so whoever runs them can see your IP address.".into(),
            Some(btn("Show preview", Some(Msg::ShowInvite(link.to_string())), ButtonKind::Secondary).into()),
        ),
        Some(InviteCard::Loading) => container(muted("Loading invite…").size(tokens::FS_SM))
            .padding(tokens::S4)
            .width(Length::Fill)
            .max_width(NOTE_MAX_W)
            .style(style::container::sidebar_note)
            .into(),
        Some(InviteCard::Failed(e)) => note("Could not load this invite", e.clone(), Some(btn("Try again", Some(Msg::ShowInvite(link.to_string())), ButtonKind::Secondary).into())),
        Some(InviteCard::Ready { preview, joining }) => {
            let state = JoinButton::of(preview, *joining);
            let press = match state {
                JoinButton::Open => Some(Msg::Out(super::Out::OpenServer(preview.community.clone()))),
                JoinButton::Join => Some(Msg::JoinInvite(link.to_string())),
                JoinButton::Dead | JoinButton::Joining => None,
            };
            // `w-full justify-center font-semibold`: the label centred across the card.
            let label = text(state.label()).size(tokens::FS_SM).font(fonts::SEMIBOLD).width(Length::Fill).align_x(Alignment::Center);
            let button = button_with(label, ButtonKind::Invite { joined: state == JoinButton::Open }).padding([11.0, tokens::S5]).width(Length::Fill).on_press_maybe(press);
            let button: Element<'a, Msg> = if state == JoinButton::Open { tip(button, "Go to server", TipPosition::Top) } else { button.into() };
            server_card(icons, images, preview, Some(button))
        }
    }
}

/// A resolved preview for tests and screenshots: "Dissent Official", 2 online of 6, with an icon and a banner file.
#[cfg(test)]
pub(super) fn sample(member: bool, invite: InviteStatus) -> InvitePreviewView {
    InvitePreviewView {
        community: "c4f7x2mlkq9rustaceans".into(),
        name: "Dissent Official".into(),
        icon: Some("icon.png".into()),
        icon_poster: None,
        banner: Some("banner.png".into()),
        banner_poster: None,
        banner_preset: None,
        description: "The home of Dissent.".into(),
        traits: Vec::new(),
        member_count: 6,
        online_count: 2,
        created_ms: 0,
        invite,
        already_member: member,
        boost_level: 0,
        boost_hosts: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_follows_membership_then_the_invite_then_the_join() {
        let live = sample(false, InviteStatus::Live);
        assert_eq!(JoinButton::of(&live, false), JoinButton::Join);
        assert_eq!(JoinButton::of(&live, true), JoinButton::Joining);
        assert_eq!(JoinButton::of(&sample(true, InviteStatus::Live), false), JoinButton::Open, "a member opens, never joins");
        assert_eq!(JoinButton::of(&sample(true, InviteStatus::Expired), false), JoinButton::Open);
        assert_eq!(JoinButton::of(&sample(false, InviteStatus::Revoked), false), JoinButton::Dead);
        assert_eq!(JoinButton::of(&sample(false, InviteStatus::Expired), false), JoinButton::Dead);
        assert_eq!(JoinButton::of(&sample(false, InviteStatus::Unknown), false), JoinButton::Join, "as React: only revoked and expired are dead");
        assert_eq!(JoinButton::Open.label(), "Joined");
    }

    #[test]
    fn a_card_waits_for_the_click_then_loads_and_remembers() {
        let mut inv = Invites::default();
        let link = "dissent://invite/abc";
        assert!(inv.get(link).is_none(), "unasked: the closed card, nothing fetched");
        inv.show(link.into());
        assert!(matches!(inv.get(link), Some(InviteCard::Loading)));
        inv.loaded(link.into(), Err("no member answered".into()));
        assert!(matches!(inv.get(link), Some(InviteCard::Failed(e)) if e == "no member answered"));
        inv.show(link.into());
        inv.loaded(link.into(), Ok(Arc::new(sample(false, InviteStatus::Live))));
        assert!(matches!(inv.get(link), Some(InviteCard::Ready { joining: false, .. })));
        assert_eq!(inv.wanted_pictures(), (vec!["icon.png".to_string()], vec!["banner.png".to_string()]));
    }

    #[test]
    fn a_join_runs_once_and_ends_joined_or_back_on_join() {
        let mut inv = Invites::default();
        let link = "dissent://invite/abc";
        assert!(!inv.start_join(link), "no preview, no join");
        inv.loaded(link.into(), Ok(Arc::new(sample(false, InviteStatus::Live))));
        assert!(inv.start_join(link));
        assert!(!inv.start_join(link), "a second press while joining does nothing");
        inv.joined(link, false);
        assert!(matches!(inv.get(link), Some(InviteCard::Ready { preview, joining: false }) if !preview.already_member));
        assert!(inv.start_join(link));
        inv.joined(link, true);
        let Some(InviteCard::Ready { preview, joining }) = inv.get(link) else { panic!("ready") };
        assert_eq!(JoinButton::of(preview, *joining), JoinButton::Open);
        assert!(!inv.start_join(link), "a member does not join again");
    }

    #[test]
    fn a_member_or_a_dead_invite_never_starts_a_join() {
        let mut inv = Invites::default();
        inv.loaded("a".into(), Ok(Arc::new(sample(true, InviteStatus::Live))));
        inv.loaded("b".into(), Ok(Arc::new(sample(false, InviteStatus::Expired))));
        assert!(!inv.start_join("a"));
        assert!(!inv.start_join("b"));
    }
}
