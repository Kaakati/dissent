//! Guardian recovery's texts (`lib/recovery.ts`, `components/recovery/recovery-dialogs.tsx`).

/// Only the digits of a code someone typed, so "123 456 789", "123-456-789" and "123456789" are the same.
pub fn code_digits(code: &str) -> String {
    code.chars().filter(char::is_ascii_digit).collect()
}

/// A guardian may approve once the code they heard has all nine digits.
pub fn code_ready(code: &str) -> bool {
    code_digits(code).len() == 9
}

/// "2 of 3 guardian approvals needed", or the count alone while the guardian list has not arrived.
pub fn progress_text(approvals: usize, threshold: Option<u8>) -> String {
    match threshold {
        None => format!("{approvals} approval{} so far. The guardian list arrives with the first approval.", if approvals == 1 { "" } else { "s" }),
        Some(t) => format!("{} of {t} guardian approvals needed", approvals.min(usize::from(t))),
    }
}

/// How far the approvals are towards the threshold, 0 to 1 (0 while the list is unknown).
pub fn progress_fraction(approvals: usize, threshold: Option<u8>) -> f32 {
    match threshold {
        Some(t) if t > 0 => (approvals as f32 / f32::from(t)).min(1.0),
        _ => 0.0,
    }
}

/// A guardian's answer state on the recovering device's list.
pub fn state_label(state: &str) -> &'static str {
    match state {
        "approved" => "Approved",
        "declined" => "Declined",
        _ => "Waiting",
    }
}

/// The toast after finishing: how many servers took the new key.
pub fn finished_text(servers: usize) -> String {
    if servers == 1 {
        "Recovered. 1 server now knows your new key.".into()
    } else {
        format!("Recovered. {servers} servers now know your new key.")
    }
}

/// The note under the guardian list about invites that came with the answers.
pub fn invites_text(invites: usize) -> Option<String> {
    (invites > 0).then(|| format!("{invites} server invite{} came with the answers, to rejoin when you finish.", if invites == 1 { "" } else { "s" }))
}

/// Which recovery flow a pasted or opened link starts (`openRecoveryLink`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoveryLink {
    /// `dissent://recover/…`: a friend asks this device, as their guardian, to approve.
    Request(String),
    /// `dissent://guardians/…`: the lost account's guardian list, to start or feed a recovery.
    Guardians(String),
    /// `dissent://approve/…`: a guardian's approval, sent by hand.
    Approval(String),
    /// Anything else.
    Other,
}

pub const NOT_A_RECOVERY_LINK: &str = "Paste a dissent://recover/… link a friend sent you.";

pub fn recovery_link(link: &str) -> RecoveryLink {
    let l = link.trim();
    let lower = l.to_ascii_lowercase();
    if lower.starts_with("dissent://recover/") {
        RecoveryLink::Request(l.to_string())
    } else if lower.starts_with("dissent://guardians/") {
        RecoveryLink::Guardians(l.to_string())
    } else if lower.starts_with("dissent://approve/") {
        RecoveryLink::Approval(l.to_string())
    } else {
        RecoveryLink::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_compare_by_their_digits() {
        assert_eq!(code_digits("123 456-789"), "123456789");
        assert!(code_ready("481 205 736") && !code_ready("481 205") && !code_ready("1234567890"));
    }

    #[test]
    fn progress_reads_as_the_web_ui_says_it() {
        assert_eq!(progress_text(1, None), "1 approval so far. The guardian list arrives with the first approval.");
        assert_eq!(progress_text(0, None), "0 approvals so far. The guardian list arrives with the first approval.");
        assert_eq!(progress_text(1, Some(2)), "1 of 2 guardian approvals needed");
        assert_eq!(progress_text(5, Some(2)), "2 of 2 guardian approvals needed");
        assert_eq!(progress_fraction(1, Some(2)), 0.5);
        assert_eq!(progress_fraction(3, None), 0.0);
        assert_eq!(finished_text(1), "Recovered. 1 server now knows your new key.");
        assert_eq!(finished_text(3), "Recovered. 3 servers now know your new key.");
        assert_eq!(invites_text(0), None);
        assert_eq!(invites_text(1).as_deref(), Some("1 server invite came with the answers, to rejoin when you finish."));
        assert_eq!(state_label("declined"), "Declined");
    }

    #[test]
    fn links_route_by_their_kind() {
        assert_eq!(recovery_link(" dissent://recover/abc "), RecoveryLink::Request("dissent://recover/abc".into()));
        assert_eq!(recovery_link("DISSENT://guardians/x"), RecoveryLink::Guardians("DISSENT://guardians/x".into()));
        assert_eq!(recovery_link("dissent://approve/y"), RecoveryLink::Approval("dissent://approve/y".into()));
        assert_eq!(recovery_link("https://example.com"), RecoveryLink::Other);
    }
}
