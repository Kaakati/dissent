//! Who may do what to a server member (`profile/member-actions.ts`, the Bans page's `canUnban`, the channel access
//! picker). These rules mirror `dissent-events`' replay; the engine enforces them too, so they only decide what a
//! view offers. Roles are the engine's names: `owner`, `admin`, `moderator`, `member`.

/// A moderation action, as `dissent_core::ModAction` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Ban,
    Unban,
    GrantModerator,
    RevokeModerator,
    GrantAdmin,
    RevokeAdmin,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Ban => "Ban",
            Action::Unban => "Unban",
            Action::GrantModerator => "Grant Moderator",
            Action::RevokeModerator => "Revoke Moderator",
            Action::GrantAdmin => "Grant Admin",
            Action::RevokeAdmin => "Revoke Admin",
        }
    }

    pub fn danger(self) -> bool {
        self == Action::Ban
    }

    /// The role a member has after the action, for an optimistic row.
    pub fn role_after(self, role: &str) -> String {
        match self {
            Action::GrantModerator => "moderator",
            Action::GrantAdmin => "admin",
            Action::RevokeModerator | Action::RevokeAdmin => "member",
            Action::Ban | Action::Unban => role,
        }
        .to_string()
    }
}

/// Whether `role` may open server and channel settings.
pub fn may_manage(role: &str) -> bool {
    role == "owner" || role == "admin"
}

/// The moderation actions `mine` may take on a member whose role is `target`, in the card's order. None on
/// yourself or the owner, and none for a plain member.
pub fn actions(mine: &str, target: &str, banned: bool, is_me: bool) -> Vec<Action> {
    if is_me || target == "owner" || !matches!(mine, "owner" | "admin" | "moderator") {
        return Vec::new();
    }
    let can_ban = mine == "owner" || (mine == "admin" && target != "admin") || (mine == "moderator" && target == "member");
    let can_mod_role = matches!(mine, "owner" | "admin") && matches!(target, "member" | "moderator");
    let can_admin_role = mine == "owner";
    let mut out = Vec::new();
    if can_ban {
        out.push(if banned { Action::Unban } else { Action::Ban });
    }
    if can_mod_role {
        out.push(if target == "moderator" { Action::RevokeModerator } else { Action::GrantModerator });
    }
    if can_admin_role {
        out.push(if target == "admin" { Action::RevokeAdmin } else { Action::GrantAdmin });
    }
    out
}

/// Who may lift a ban: the owner for anyone, an admin for anyone who was not an admin.
pub fn can_unban(mine: &str, target: &str) -> bool {
    mine == "owner" || (mine == "admin" && target != "admin" && target != "owner")
}

/// The confirm text before an action, when it asks one.
pub fn confirm_text(action: Action, name: &str, server: &str) -> Option<String> {
    match action {
        Action::Ban => Some(format!("Ban {name}? They leave {server} and cannot rejoin until they are unbanned.")),
        Action::Unban => Some(format!("Unban {name}? They can rejoin {server} with an invite link.")),
        _ => None,
    }
}

/// The roles a private channel can list: the engine's name and the picker's label. Admins always read it, so their
/// box is ticked and fixed.
pub const ACCESS_ROLES: [(&str, &str); 2] = [("admin", "Admins"), ("moderator", "Moderators")];

pub fn access_role_fixed(role: &str) -> bool {
    role == "admin"
}

#[cfg(test)]
mod tests {
    use super::Action::*;
    use super::*;

    #[test]
    fn the_owner_does_everything_to_anyone_but_itself() {
        assert_eq!(actions("owner", "member", false, false), [Ban, GrantModerator, GrantAdmin]);
        assert_eq!(actions("owner", "moderator", false, false), [Ban, RevokeModerator, GrantAdmin]);
        assert_eq!(actions("owner", "admin", true, false), [Unban, RevokeAdmin]);
        assert!(actions("owner", "member", false, true).is_empty(), "never on yourself");
        assert!(actions("admin", "owner", false, false).is_empty(), "never on the owner");
    }

    #[test]
    fn admins_and_moderators_act_below_themselves() {
        assert_eq!(actions("admin", "member", false, false), [Ban, GrantModerator]);
        assert!(actions("admin", "admin", false, false).is_empty());
        assert_eq!(actions("moderator", "member", false, false), [Ban]);
        assert!(actions("moderator", "moderator", false, false).is_empty());
        assert!(actions("member", "member", false, false).is_empty());
    }

    #[test]
    fn unban_rules_and_texts() {
        assert!(can_unban("owner", "admin") && can_unban("admin", "member") && !can_unban("admin", "admin") && !can_unban("moderator", "member"));
        assert_eq!(confirm_text(Unban, "Ken", "Club").as_deref(), Some("Unban Ken? They can rejoin Club with an invite link."));
        assert!(confirm_text(GrantAdmin, "Ken", "Club").is_none());
        assert_eq!(GrantAdmin.role_after("member"), "admin");
        assert_eq!(Ban.role_after("moderator"), "moderator");
        assert!(may_manage("admin") && !may_manage("moderator"));
        assert!(access_role_fixed("admin") && !access_role_fixed("moderator"));
    }
}
