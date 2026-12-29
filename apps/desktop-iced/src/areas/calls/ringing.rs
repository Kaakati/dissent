//! A ringing call (`call/incoming.tsx`, `part6::ringing_payload`): who calls, whether their safety number was
//! verified, and for a group call who is in it already.

use dissent_core::{CallScope, Engine, RootId};

/// The quick replies a callee can send instead of answering.
pub const QUICK_REPLIES: [&str; 3] = ["Joining in 5 minutes", "Can\u{2019}t make it, catch me up", "Text me instead"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub root_id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ringing {
    pub call_id: String,
    /// The group conversation of a group call; `None` for a direct call.
    pub group: Option<String>,
    /// The group's name, or the caller's.
    pub name: String,
    pub caller: Member,
    /// The caller's safety number was compared and their key has not changed since.
    pub verified: bool,
    pub in_call: usize,
    pub total: usize,
    pub members_in: Vec<Member>,
}

impl Ringing {
    /// Reads what the dialog shows. Blocking: run it on the blocking pool.
    pub fn read(engine: &Engine, call_id: String, from: String, scope: CallScope, conv: Option<String>) -> Ringing {
        let display_name = from.parse::<RootId>().map(|r| engine.user_profile(r).display_name).unwrap_or_default();
        let verified = dissent_app::identity::caller_verified(engine, &from);
        let caller = Member { root_id: from.clone(), display_name };
        match conv.filter(|_| scope == CallScope::Group) {
            Some(group_id) => {
                let summary = engine.conversations().into_iter().find(|c| c.id == group_id);
                let name = summary.as_ref().map(|c| c.name.clone()).unwrap_or_default();
                let total = summary.as_ref().map_or(0, |c| c.members.len());
                let mut members_in: Vec<Member> = summary
                    .and_then(|c| c.live_call)
                    .map(|live| live.participants)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| Member { root_id: p.root_id, display_name: p.display_name })
                    .collect();
                // The caller is in the call it started, even before its roster reached this device.
                if !members_in.iter().any(|m| m.root_id == from) {
                    members_in.insert(0, caller.clone());
                }
                Ringing { call_id, group: Some(group_id), name, caller, verified, in_call: members_in.len(), total, members_in }
            }
            None => Ringing {
                call_id,
                group: None,
                name: caller.display_name.clone(),
                caller,
                verified,
                in_call: 1,
                total: 2,
                members_in: Vec::new(),
            },
        }
    }

    pub fn is_group(&self) -> bool {
        self.group.is_some()
    }

    /// The line under the title.
    pub fn subtitle(&self) -> String {
        if self.is_group() {
            format!("{} started a voice call in your group. Only the group\u{2019}s {} members can join.", self.caller.display_name, self.total)
        } else {
            format!("{} is calling you.", self.caller.display_name)
        }
    }

    /// "Maya and Omar are in the call", for a group call someone is in.
    pub fn in_call_line(&self) -> Option<String> {
        if !self.is_group() || self.members_in.is_empty() {
            return None;
        }
        let names: Vec<&str> = self.members_in.iter().map(|m| m.display_name.as_str()).collect();
        Some(format!("{} {} in the call", join_names(&names), if names.len() > 1 { "are" } else { "is" }))
    }
}

/// A list of names as a sentence: "Maya, Omar and Rana".
pub fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_a_sentence() {
        assert_eq!(join_names(&[]), "");
        assert_eq!(join_names(&["Maya"]), "Maya");
        assert_eq!(join_names(&["Maya", "Omar"]), "Maya and Omar");
        assert_eq!(join_names(&["Maya", "Omar", "Rana"]), "Maya, Omar and Rana");
    }

    #[test]
    fn group_and_direct_calls_read_differently() {
        let caller = Member { root_id: "a".into(), display_name: "Maya".into() };
        let mut r = Ringing {
            call_id: "c".into(),
            group: None,
            name: "Maya".into(),
            caller: caller.clone(),
            verified: false,
            in_call: 1,
            total: 2,
            members_in: Vec::new(),
        };
        assert_eq!(r.subtitle(), "Maya is calling you.");
        assert_eq!(r.in_call_line(), None);
        r.group = Some("g".into());
        r.total = 4;
        r.members_in = vec![caller, Member { root_id: "b".into(), display_name: "Omar".into() }];
        assert!(r.subtitle().contains("4 members"));
        assert_eq!(r.in_call_line().as_deref(), Some("Maya and Omar are in the call"));
    }
}
