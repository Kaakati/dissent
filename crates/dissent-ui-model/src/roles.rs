//! Custom roles and the switches older apps cannot follow (`lib/roles.ts`, `roles-section.tsx`, `lib/gate.ts`): the
//! permission labels by the names `dissent_events::Perms::NAMED` uses, what an editor may change, and the gate texts.

/// The longest role name, in characters (`dissent_events::MAX_ROLE_NAME_CHARS`).
pub const MAX_ROLE_NAME: usize = 32;
/// The highest position a role can have.
pub const MAX_POSITION: u16 = u16::MAX;

/// What each permission lets a holder do: name (as the engine spells it), label and hint.
pub const PERM_LABELS: [(&str, &str, &str); 11] = [
    ("manage_roles", "Manage roles", "Make, edit and give roles below their own, with permissions they hold"),
    ("manage_channels", "Manage channels", "Create, edit, order and delete channels"),
    ("manage_server", "Manage server", "Icon, banner, profile, relays and history"),
    ("manage_messages", "Manage messages", "Delete other members' messages"),
    ("ban_members", "Ban members", "Ban and unban members below them"),
    ("manage_invites", "Manage invites", "Revoke invites"),
    ("mention_everyone", "Mention everyone", "Use @everyone"),
    ("bypass_slowmode", "Bypass slowmode", "Post without waiting for slowmode"),
    ("manage_files", "Manage files", "File categories, other members’ listings, reputation"),
    ("manage_bots", "Manage bots", "Add and remove bots"),
    ("manage_storage", "Manage storage", "Grant seeders storage"),
];

/// The label and hint of a permission name; an unknown name shows as itself.
pub fn perm_label(name: &str) -> (&str, &str) {
    PERM_LABELS.iter().find(|(n, ..)| *n == name).map_or((name, ""), |(_, l, h)| (*l, *h))
}

/// What the person editing roles holds, from the engine's `RolesView`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Editor {
    pub my_perms: Vec<String>,
    /// Positions below this one may be given; `None` for moderators and above.
    pub my_ceiling: Option<u16>,
}

impl Editor {
    pub fn can_manage_roles(&self) -> bool {
        self.my_perms.iter().any(|p| p == "manage_roles")
    }

    pub fn can_manage_bots(&self) -> bool {
        self.my_perms.iter().any(|p| p == "manage_bots")
    }

    /// Whether a role at `position` is one this person may edit, assign and delete.
    pub fn can_edit(&self, position: u16) -> bool {
        self.can_manage_roles() && self.my_ceiling.is_none_or(|c| position < c)
    }

    /// Whether this person may tick `perm` in an editor: only bits they hold.
    pub fn can_grant(&self, perm: &str) -> bool {
        self.my_perms.iter().any(|p| p == perm)
    }

    /// The highest position this person may give.
    pub fn max_position(&self) -> u16 {
        self.my_ceiling.map_or(MAX_POSITION, |c| c.saturating_sub(1))
    }

    /// A new role goes just under this person's ceiling, or above the current top for moderators and above.
    pub fn next_position(&self, positions: impl IntoIterator<Item = u16>) -> u16 {
        match self.my_ceiling {
            None => positions.into_iter().max().map_or(1, |t| t.saturating_add(1)),
            Some(c) => c.saturating_sub(1),
        }
    }

    /// A typed position, clamped to what this person may give.
    pub fn clamp_position(&self, typed: &str) -> u16 {
        let n: u64 = typed.trim().parse().unwrap_or(0);
        (n.min(u64::from(self.max_position()))) as u16
    }
}

/// The form of one role.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleDraft {
    pub name: String,
    /// `#rrggbb`, or empty for none.
    pub color: String,
    pub perms: Vec<String>,
    pub position: u16,
}

impl RoleDraft {
    /// Ticks or unticks `perm`, when the editor holds it. Returns whether it changed.
    pub fn toggle(&mut self, editor: &Editor, perm: &str) -> bool {
        if !editor.can_grant(perm) {
            return false;
        }
        if let Some(i) = self.perms.iter().position(|p| p == perm) {
            self.perms.remove(i);
        } else {
            self.perms.push(perm.to_string());
        }
        true
    }

    /// Why Save refuses, if it does.
    pub fn problem(&self) -> Option<&'static str> {
        if self.name.trim().is_empty() {
            return Some("Give the role a name");
        }
        if parse_color(&self.color).is_none() {
            return Some("A colour is #rrggbb");
        }
        None
    }
}

/// `#rrggbb` (or empty) as a number, `Some(0)` for none, `None` when malformed.
pub fn parse_color(text: &str) -> Option<u32> {
    let t = text.trim().trim_start_matches('#');
    if t.is_empty() {
        return Some(0);
    }
    if t.len() != 6 {
        return None;
    }
    u32::from_str_radix(t, 16).ok()
}

/// The swatches a role colour picks from (Discord's role colours), as `#rrggbb`.
pub const ROLE_COLORS: [&str; 12] = [
    "#1abc9c", "#2ecc71", "#3498db", "#9b59b6", "#e91e63", "#f1c40f", "#e67e22", "#e74c3c", "#95a5a6", "#607d8b", "#11806a",
    "#206694",
];

/// "N member" / "N members".
pub fn members_label(n: usize) -> String {
    format!("{n} member{}", if n == 1 { "" } else { "s" })
}

/// A device a switch is waiting for, as the engine's `GateDevice`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateDevice {
    pub device: String,
    pub name: String,
}

/// "Maya, Omar and 3 others", each person once however many devices they have.
pub fn gate_names(devices: &[GateDevice], limit: usize) -> String {
    let mut names: Vec<&str> = Vec::new();
    for d in devices {
        let n = if d.name.is_empty() { "Someone" } else { d.name.as_str() };
        if !names.contains(&n) {
            names.push(n);
        }
    }
    match names.len() {
        0 => String::new(),
        1 => names[0].to_string(),
        n if n <= limit => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
        n => format!("{} and {} others", names[..limit].join(", "), n - limit),
    }
}

fn devices_text(n: usize) -> String {
    format!("{n} member {}", if n == 1 { "device" } else { "devices" })
}

/// The status line under a switch.
pub fn gate_summary(offline: &[GateDevice], outdated: &[GateDevice]) -> String {
    let mut parts = Vec::new();
    if !outdated.is_empty() {
        let verb = if outdated.len() == 1 { "needs" } else { "need" };
        parts.push(format!("{} {verb} to update the app: {}.", devices_text(outdated.len()), gate_names(outdated, 5)));
    }
    if !offline.is_empty() {
        parts.push(format!("{} did not answer, so they may be offline: {}.", devices_text(offline.len()), gate_names(offline, 5)));
    }
    parts.join(" ")
}

/// The confirm a gated switch asks, when anyone is listed: its body, and whether it is a danger confirm (someone is
/// on an old app). `None` when nobody is listed, so the switch goes ahead without asking.
pub fn gate_confirm(offline: &[GateDevice], outdated: &[GateDevice], seen: &str) -> Option<(String, bool)> {
    if offline.is_empty() && outdated.is_empty() {
        return None;
    }
    Some((format!("{} {seen} Updating the app catches them up.", gate_summary(offline, outdated)), !outdated.is_empty()))
}

/// What people on an old app see until they update, for the "Roles grant permissions" switch.
pub const ROLES_SEEN: &str = "Until they update, their app keeps the old rules: channels, deletions and bans made through a custom role do not show there, so they see a different server.";
/// For member-only details.
pub const MEMBER_ONLY_SEEN: &str = "Until they update, server details changed from now on (members, names, roles, channels and settings) show as locked on their app.";
/// For the history setting.
pub const HISTORY_SEEN: &str = "Until they update, their app cannot read this setting and keeps following the old one.";

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(name: &str, id: &str) -> GateDevice {
        GateDevice { device: id.into(), name: name.into() }
    }

    #[test]
    fn the_permission_matrix_uses_the_engines_names_in_bit_order() {
        let names: Vec<&str> = PERM_LABELS.iter().map(|(n, ..)| *n).collect();
        assert_eq!(names[0], "manage_roles");
        assert_eq!(names[10], "manage_storage");
        assert_eq!(perm_label("ban_members").0, "Ban members");
        assert_eq!(perm_label("new_bit"), ("new_bit", ""));
    }

    #[test]
    fn an_editor_grants_only_bits_it_holds_and_edits_only_roles_below_it() {
        let ed = Editor { my_perms: vec!["manage_roles".into(), "ban_members".into()], my_ceiling: Some(5) };
        assert!(ed.can_edit(4) && !ed.can_edit(5));
        let mut d = RoleDraft::default();
        assert!(d.toggle(&ed, "ban_members"));
        assert!(!d.toggle(&ed, "manage_server"), "not held, so not given");
        assert_eq!(d.perms, ["ban_members"]);
        assert!(d.toggle(&ed, "ban_members"));
        assert!(d.perms.is_empty());
        assert_eq!(ed.max_position(), 4);
        assert_eq!(ed.next_position([1, 9]), 4);
        assert_eq!(ed.clamp_position("70000"), 4);
        assert_eq!(ed.clamp_position("x"), 0);
        let top = Editor { my_perms: vec!["manage_roles".into()], my_ceiling: None };
        assert_eq!(top.next_position([1, 9]), 10);
        assert_eq!(top.next_position([]), 1);
        assert!(top.can_edit(u16::MAX));
        assert!(!Editor::default().can_edit(0), "no manage_roles, no editing");
    }

    #[test]
    fn a_role_needs_a_name_and_a_colour_is_hex() {
        let mut d = RoleDraft { name: " ".into(), ..Default::default() };
        assert_eq!(d.problem(), Some("Give the role a name"));
        d.name = "Testers".into();
        assert_eq!(d.problem(), None);
        d.color = "#12345".into();
        assert!(d.problem().is_some());
        assert_eq!(parse_color("#00ff00"), Some(0xff00));
        assert_eq!(parse_color(""), Some(0));
        assert_eq!(members_label(1), "1 member");
    }

    #[test]
    fn gate_text_names_each_person_once() {
        let out = [dev("Lena", "d1"), dev("Lena", "d2")];
        let off = [dev("Maya", "d3"), dev("", "d4")];
        assert_eq!(gate_names(&out, 5), "Lena");
        assert_eq!(gate_names(&off, 5), "Maya and Someone");
        let many: Vec<_> = (0..8).map(|i| dev(&format!("P{i}"), "d")).collect();
        assert_eq!(gate_names(&many, 5), "P0, P1, P2, P3, P4 and 3 others");
        let s = gate_summary(&off, &out);
        assert!(s.starts_with("2 member devices need to update the app: Lena."), "{s}");
        assert!(s.contains("did not answer, so they may be offline: Maya and Someone."));
        assert_eq!(gate_confirm(&[], &[], ROLES_SEEN), None);
        let (body, danger) = gate_confirm(&off, &[], ROLES_SEEN).expect("asks");
        assert!(!danger && body.contains("they see a different server") && body.ends_with("Updating the app catches them up."));
        assert!(gate_confirm(&[], &out, ROLES_SEEN).expect("asks").1);
    }
}
