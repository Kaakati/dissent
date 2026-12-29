//! People rules from the web UI: the Friends page (`components/friends/*`), the member list's role groups
//! (`components/shell/right-panel.tsx`; who may moderate whom is [`crate::moderation`]), the new group dialog (`components/dialogs/new-group-dialog.tsx`), the status and mute choices of the user bar and the
//! menus, and the offline-inbox notices (`lib/inbox-notices.ts`). Pure: the app passes in what the engine said.

/// A person's presence, as the engine reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Presence {
    Online,
    Idle,
    Dnd,
    Offline,
}

impl Presence {
    /// The line under a name: "Online", "Idle", "Do Not Disturb", "Offline".
    pub fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::Idle => "Idle",
            Self::Dnd => "Do Not Disturb",
            Self::Offline => "Offline",
        }
    }

    /// Anything but offline counts as up (the Online tab, Active Now).
    pub fn is_up(self) -> bool {
        self != Self::Offline
    }
}

/// The shortened address shown in tags and cards: the first 8 and last 6 characters.
pub fn short_address(address: &str) -> String {
    let chars: Vec<char> = address.chars().collect();
    if chars.len() > 15 {
        let head: String = chars[..8].iter().collect();
        let tail: String = chars[chars.len() - 6..].iter().collect();
        format!("{head}…{tail}")
    } else {
        address.to_string()
    }
}

/// Whether a person matches a search (`q` already trimmed and lowercased): the name contains it, or the tag does.
/// A pasted address is matched by the caller, which can parse it.
pub fn matches_search(display_name: &str, suffix: &str, q: &str) -> bool {
    q.is_empty() || display_name.to_lowercase().contains(q) || suffix.contains(q)
}

/// The Friends page's tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FriendsTab {
    #[default]
    Online,
    All,
    Pending,
    Blocked,
}

impl FriendsTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::All => "All",
            Self::Pending => "Pending",
            Self::Blocked => "Blocked",
        }
    }

    /// The list's heading: "Online — 3".
    pub fn section(self, n: usize) -> String {
        let name = match self {
            Self::Online => "Online",
            Self::All => "All friends",
            Self::Pending => "Pending",
            Self::Blocked => "Blocked",
        };
        format!("{name} — {n}")
    }

    /// What an empty tab says: a title and a line.
    pub fn empty(self) -> (&'static str, &'static str) {
        match self {
            Self::Online => ("Nobody’s online", "Friends appear here when their app is running."),
            Self::All => ("No friends yet", "Add someone with their contact link."),
            Self::Pending => ("No pending requests", "Requests you send or receive show up here."),
            Self::Blocked => ("Nobody is blocked", "People you block can’t message you or send requests."),
        }
    }
}

/// The tabs shown: Blocked only while someone is blocked (or while it is the open tab).
pub fn friends_tabs(blocked: usize, open: FriendsTab) -> Vec<FriendsTab> {
    let mut tabs = vec![FriendsTab::Online, FriendsTab::All, FriendsTab::Pending];
    if blocked > 0 || open == FriendsTab::Blocked {
        tabs.push(FriendsTab::Blocked);
    }
    tabs
}

/// Above pending requests.
pub const PENDING_TIP: &str = "Names can repeat. Check the tag after the dot matches the person you know before you accept.";

/// The line under a request.
pub fn request_line(incoming: bool, online: bool) -> &'static str {
    match (incoming, online) {
        (true, true) => "Incoming request · Online",
        (true, false) => "Incoming request",
        (false, _) => "Outgoing request · Waiting for them",
    }
}

/// A member's place in a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Owner,
    Admin,
    Moderator,
    Member,
}

impl Role {
    /// The engine's role name ("owner", "admin", "moderator"; anything else is a member).
    pub fn parse(name: &str) -> Self {
        match name {
            "owner" => Self::Owner,
            "admin" => Self::Admin,
            "moderator" => Self::Moderator,
            _ => Self::Member,
        }
    }

    /// The member list's group heading.
    pub fn group(self) -> &'static str {
        match self {
            Self::Owner => "Owner",
            Self::Admin => "Admins",
            Self::Moderator => "Moderators",
            Self::Member => "Members",
        }
    }

    /// The pill on a profile card; none for a member.
    pub fn pill(self) -> Option<&'static str> {
        match self {
            Self::Owner => Some("Owner"),
            Self::Admin => Some("Admin"),
            Self::Moderator => Some("Moderator"),
            Self::Member => None,
        }
    }
}

/// "Admins — 2", the heading of one group of the member list.
pub fn group_heading(role: Role, n: usize) -> String {
    format!("{} — {n}", role.group())
}

/// "No mutual servers", "1 mutual server", "3 mutual servers".
pub fn mutual_servers(n: usize) -> String {
    match n {
        0 => "No mutual servers".into(),
        1 => "1 mutual server".into(),
        n => format!("{n} mutual servers"),
    }
}

/// "1 mutual friend", "4 mutual friends".
pub fn mutual_friends(n: usize) -> String {
    if n == 1 {
        "1 mutual friend".into()
    } else {
        format!("{n} mutual friends")
    }
}

/// The fewest people picked for a group, not counting me.
pub const GROUP_MIN_PEOPLE: usize = 2;
/// The name a new group starts with.
pub const NEW_GROUP_NAME: &str = "New group";

/// The new group dialog's count line and whether the group can be made: "2 selected · group of 3 with you", or
/// "Pick 1 more".
pub fn group_pick_line(picked: usize) -> (String, bool) {
    if picked >= GROUP_MIN_PEOPLE {
        (format!("{picked} selected · group of {} with you", picked + 1), true)
    } else {
        (format!("Pick {} more", GROUP_MIN_PEOPLE - picked), false)
    }
}

/// The create button: "Create group of 3", or "Create group" while too few are picked.
pub fn group_create_label(picked: usize) -> String {
    if picked >= GROUP_MIN_PEOPLE {
        format!("Create group of {}", picked + 1)
    } else {
        "Create group".into()
    }
}

/// The status a person picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusChoice {
    Online,
    Idle,
    Dnd,
    Invisible,
}

impl StatusChoice {
    pub const ALL: [StatusChoice; 4] = [Self::Online, Self::Idle, Self::Dnd, Self::Invisible];

    pub fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::Idle => "Idle",
            Self::Dnd => "Do Not Disturb",
            Self::Invisible => "Invisible",
        }
    }

    /// The line under the choice in the menu.
    pub fn subtitle(self) -> Option<&'static str> {
        match self {
            Self::Dnd => Some("You will not receive desktop notifications"),
            Self::Invisible => Some("You will appear offline"),
            _ => None,
        }
    }

    /// Timed statuses open a duration submenu.
    pub fn timed(self) -> bool {
        self != Self::Online
    }

    /// The dot others see.
    pub fn presence(self) -> Presence {
        match self {
            Self::Online => Presence::Online,
            Self::Idle => Presence::Idle,
            Self::Dnd => Presence::Dnd,
            Self::Invisible => Presence::Offline,
        }
    }
}

const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;
const DAY: u64 = 24 * HOUR;

/// A timed status's durations; `None` lasts until changed.
pub const STATUS_DURATIONS: [(&str, Option<u64>); 6] = [
    ("For 15 minutes", Some(15 * MIN)),
    ("For 1 hour", Some(HOUR)),
    ("For 8 hours", Some(8 * HOUR)),
    ("For 24 hours", Some(DAY)),
    ("For 3 days", Some(3 * DAY)),
    ("Forever", None),
];

/// The server menu's Mute Server choices; `None` is until turned back on.
pub const SERVER_MUTES: [(&str, Option<u64>); 6] = [
    ("For 15 Minutes", Some(15 * MIN)),
    ("For 1 Hour", Some(HOUR)),
    ("For 3 Hours", Some(3 * HOUR)),
    ("For 8 Hours", Some(8 * HOUR)),
    ("For 24 Hours", Some(DAY)),
    ("Until I turn it back on", None),
];

/// A conversation's or channel's Mute choices.
pub const CONVERSATION_MUTES: [(&str, Option<u64>); 4] =
    [("15 minutes", Some(15 * MIN)), ("1 hour", Some(HOUR)), ("8 hours", Some(8 * HOUR)), ("Until I turn it back on", None)];

/// The mute row's label: "Mute @Ada" for a DM, "Mute Book Club" for a group.
pub fn mute_label(name: &str, group: bool, muted: bool) -> String {
    let who = if group { name.to_string() } else { format!("@{name}") };
    if muted {
        format!("Unmute {who}")
    } else {
        format!("Mute {who}")
    }
}

/// The toast when a person starts or stops holding this user's messages while they are offline.
pub fn inbox_notice(name: &str, on: bool) -> String {
    if on {
        format!("{name} now holds your messages while you are offline. Pick it in Settings › Offline delivery.")
    } else {
        format!("{name} stopped holding your messages while you are offline.")
    }
}

/// What a conversation row says under its name when a call is live: "In a call with you" when I am in it, else
/// "Call · 2 in".
pub fn live_call_line(participants: usize, me_in: bool) -> String {
    if me_in {
        "In a call with you".into()
    } else {
        format!("Call · {participants} in")
    }
}

/// Counts over 99 show as "99+".
pub fn count_label(n: u32) -> String {
    if n > 99 {
        "99+".into()
    } else {
        n.to_string()
    }
}

/// The confirm for removing a contact: title, body, button.
pub fn remove_contact_confirm(name: &str) -> (String, String, &'static str) {
    (format!("Remove {name}?"), format!("Remove {name} from your contacts? Your conversation stays on this device."), "Remove")
}

/// The confirm for blocking someone.
pub fn block_confirm(name: &str) -> (String, String, &'static str) {
    (format!("Block {name}?"), format!("Block {name}? They won't be told, and their messages stop reaching you."), "Block")
}

/// The confirm for leaving a group.
pub fn leave_group_confirm(name: &str) -> (String, String, &'static str) {
    (format!("Leave {name}?"), format!("Leave {name}? You'll stop receiving its messages."), "Leave")
}

/// The confirm for leaving a server.
pub fn leave_server_confirm(name: &str) -> (String, String, &'static str) {
    (format!("Leave {name}?"), format!("Leave {name}? You can rejoin with an invite link."), "Leave")
}

/// The safety dialog's title and line, depending on whether the peer's key changed.
pub fn safety_copy(name: &str, key_changed: bool) -> (String, String) {
    if key_changed {
        (
            format!("Safety number with {name}"),
            format!("Compare these numbers with {name} in person or on a call. If they match on both screens, nobody has swapped in a different key for either of you."),
        )
    } else {
        (
            "Verify safety number".into(),
            format!("Compare these numbers with {name} in person or on a call. If they match on both screens, your chat is verified."),
        )
    }
}

/// "Jul 4, 2026", the long date of "Member Since".
pub fn long_date<Tz: chrono::TimeZone>(ms: u64, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    chrono::DateTime::from_timestamp_millis(ms as i64).map_or_else(String::new, |d| d.with_timezone(tz).format("%b %-d, %Y").to_string())
}

/// "Jul 4", the short date of the safety line.
pub fn short_date<Tz: chrono::TimeZone>(ms: u64, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    chrono::DateTime::from_timestamp_millis(ms as i64).map_or_else(String::new, |d| d.with_timezone(tz).format("%b %-d").to_string())
}

/// The profile's safety line: compared, changed since, or not yet.
pub fn safety_line(name: &str, verified_ms: Option<u64>, key_changed_ms: Option<u64>, date: impl Fn(u64) -> String) -> String {
    match (key_changed_ms, verified_ms) {
        (Some(changed), _) => format!("{name}'s key changed on {}. Compare before you trust new messages.", date(changed)),
        (None, Some(v)) => format!("Compared on {}.", date(v)),
        (None, None) => "Not compared yet.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_addresses_keep_both_ends() {
        assert_eq!(short_address("dsu1qqqqqqqqqqqqqqqqqqqqzzzzzz"), "dsu1qqqq…zzzzzz");
        assert_eq!(short_address("dsu1short"), "dsu1short");
        assert_eq!(short_address(""), "");
    }

    #[test]
    fn search_matches_name_or_tag() {
        assert!(matches_search("Ada Lovelace", "abcd1234", ""));
        assert!(matches_search("Ada Lovelace", "abcd1234", "love"));
        assert!(matches_search("Ada", "abcd1234", "cd12"));
        assert!(!matches_search("Ada", "abcd1234", "bob"));
    }

    #[test]
    fn friends_tabs_show_blocked_only_when_needed() {
        assert_eq!(friends_tabs(0, FriendsTab::Online).len(), 3);
        assert_eq!(friends_tabs(1, FriendsTab::Online).last(), Some(&FriendsTab::Blocked));
        assert_eq!(friends_tabs(0, FriendsTab::Blocked).last(), Some(&FriendsTab::Blocked));
        assert_eq!(FriendsTab::All.section(4), "All friends — 4");
        assert_eq!(FriendsTab::Pending.empty().0, "No pending requests");
    }

    #[test]
    fn roles_group_the_member_list() {
        assert_eq!(Role::parse("admin"), Role::Admin);
        assert_eq!(Role::parse("whatever"), Role::Member);
        assert!(Role::Owner < Role::Member, "the owner's group comes first");
        assert_eq!(group_heading(Role::Moderator, 2), "Moderators — 2");
        assert_eq!(Role::Member.pill(), None);
    }

    #[test]
    fn group_dialog_counts_me_in() {
        assert_eq!(group_pick_line(1), ("Pick 1 more".to_string(), false));
        assert_eq!(group_pick_line(2), ("2 selected · group of 3 with you".to_string(), true));
        assert_eq!(group_create_label(0), "Create group");
        assert_eq!(group_create_label(3), "Create group of 4");
    }

    #[test]
    fn dates_and_the_safety_line() {
        let ms = 1_783_123_200_000; // 2026-07-04 UTC
        assert_eq!(long_date(ms, &chrono::Utc), "Jul 4, 2026");
        assert_eq!(short_date(ms, &chrono::Utc), "Jul 4");
        assert_eq!(safety_line("Ada", None, None, |_| String::new()), "Not compared yet.");
        assert_eq!(safety_line("Ada", Some(1), None, |_| "Jul 4".into()), "Compared on Jul 4.");
        assert!(safety_line("Ada", Some(1), Some(2), |_| "Jul 5".into()).starts_with("Ada's key changed on Jul 5."));
    }

    #[test]
    fn labels_match_the_web_ui() {
        assert_eq!(mute_label("Ada", false, false), "Mute @Ada");
        assert_eq!(mute_label("Club", true, true), "Unmute Club");
        assert_eq!(count_label(100), "99+");
        assert_eq!(count_label(7), "7");
        assert_eq!(mutual_servers(1), "1 mutual server");
        assert_eq!(mutual_servers(0), "No mutual servers");
        assert_eq!(live_call_line(2, false), "Call · 2 in");
        assert!(inbox_notice("Seeder", true).starts_with("Seeder now holds"));
        assert_eq!(request_line(false, true), "Outgoing request · Waiting for them");
        assert_eq!(StatusChoice::Invisible.presence(), Presence::Offline);
        assert_eq!(STATUS_DURATIONS[5], ("Forever", None));
        assert_eq!(SERVER_MUTES[2].1, Some(3 * HOUR));
    }
}
