//! How a call's end reads: why it ended in plain words, how long it lasted, who was there, and what the one action
//! is (Call back or Rejoin). Also the notice a call shows while this device is alone in it, counting down to the
//! engine's automatic leave, and which roster changes play the join and leave sounds.

/// What kind of call it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallKind {
    Direct,
    Group,
    Channel,
}

/// Why a call ended on this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    /// The user pressed Leave or Disconnect.
    YouLeft,
    /// The user hung up a direct call before anyone answered.
    Cancelled,
    /// Everyone else had left, then the user hung up.
    TheyLeft,
    /// The other person of a direct call pressed Decline.
    Declined,
    /// A direct call that rang out without an answer. A call the other side's call setting refuses reads this way too.
    NoAnswer,
    /// The engine left because nobody else was in the call for the alone timeout.
    Alone,
    /// The call went away without the user leaving: the connection was lost or the app's engine restarted.
    Dropped,
}

/// What the UI knows at the moment the call goes away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EndFacts {
    /// Leave was pressed on this device.
    pub you_left: bool,
    /// The engine said it left a call nobody else was in.
    pub left_alone: bool,
    /// The engine said the person called declined it.
    pub declined: bool,
    /// Someone else was in the call at some point.
    pub had_others: bool,
    /// How many others were in it at the last look.
    pub others_at_end: usize,
}

/// Why a call ended, from what the UI saw.
pub fn classify(kind: CallKind, f: EndFacts) -> EndReason {
    if f.left_alone {
        EndReason::Alone
    } else if f.you_left && kind == CallKind::Direct && !f.had_others {
        EndReason::Cancelled
    } else if f.you_left && f.had_others && f.others_at_end == 0 {
        EndReason::TheyLeft
    } else if f.you_left {
        EndReason::YouLeft
    } else if kind == CallKind::Direct && !f.had_others && f.declined {
        EndReason::Declined
    } else if kind == CallKind::Direct && !f.had_others {
        EndReason::NoAnswer
    } else {
        EndReason::Dropped
    }
}

/// The summary's title.
pub fn title(reason: EndReason) -> &'static str {
    match reason {
        EndReason::Dropped => "Call dropped",
        EndReason::NoAnswer => "No answer",
        EndReason::Declined => "Call declined",
        _ => "Call ended",
    }
}

/// Why it ended, in one sentence. `name` is the person for a direct call, the channel ("#general") or the group.
pub fn reason_text(reason: EndReason, kind: CallKind, name: &str, alone_after_secs: u64) -> String {
    let after = long_span(alone_after_secs);
    match (reason, kind) {
        (EndReason::YouLeft, CallKind::Channel) => format!("You left {name}."),
        (EndReason::YouLeft, CallKind::Direct) => "You hung up.".into(),
        (EndReason::YouLeft, CallKind::Group) => "You left the call.".into(),
        (EndReason::Cancelled, _) => format!("You hung up before {name} answered."),
        (EndReason::TheyLeft, CallKind::Direct) => format!("{name} hung up."),
        (EndReason::TheyLeft, _) => "Everyone else had left.".into(),
        (EndReason::NoAnswer, _) => format!("{name} didn\u{2019}t pick up."),
        (EndReason::Declined, _) => format!("{name} declined the call."),
        (EndReason::Alone, _) => format!("Nobody else was here for {after}, so Dissent hung up for you."),
        (EndReason::Dropped, _) => "The connection was lost. Check your network, then try again.".into(),
    }
}

/// A span in words: "45 seconds", "1 minute", "3 minutes".
fn long_span(secs: u64) -> String {
    let (n, unit) = if secs >= 60 && secs.is_multiple_of(60) { (secs / 60, "minute") } else { (secs, "second") };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// Whether the summary reads as a problem (a warning tone) rather than a plain end.
pub fn is_problem(reason: EndReason) -> bool {
    matches!(reason, EndReason::Dropped)
}

/// The one action after a call: call the person again, or go back into the room.
pub fn again_label(kind: CallKind, reason: EndReason) -> &'static str {
    match (kind, reason) {
        (CallKind::Direct, EndReason::NoAnswer | EndReason::Declined | EndReason::Cancelled) => "Call again",
        (CallKind::Direct, _) => "Call back",
        _ => "Rejoin",
    }
}

/// A call's length as a clock: "0:42", "12:04", "1:02:03".
pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// "Lasted 12:04", or `None` for a call nobody answered.
pub fn lasted(reason: EndReason, ms: u64) -> Option<String> {
    (!matches!(reason, EndReason::NoAnswer | EndReason::Declined | EndReason::Cancelled)).then(|| format!("Lasted {}", clock(ms)))
}

/// Who else was there: "With Ana", "With Ana and Ben", "With Ana, Ben and 3 others". `None` for nobody.
pub fn with_line(names: &[&str]) -> Option<String> {
    let names: Vec<&str> = names.iter().copied().filter(|n| !n.is_empty()).collect();
    Some(match names.as_slice() {
        [] => return None,
        [a] => format!("With {a}"),
        [a, b] => format!("With {a} and {b}"),
        [a, b, c] => format!("With {a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("With {a}, {b} and {} others", rest.len()),
    })
}

/// The toast to show when the call ends while its place is not on screen. Leaving by hand says nothing: the user
/// saw it.
pub fn toast_elsewhere(reason: EndReason, kind: CallKind, name: &str, alone_after_secs: u64) -> Option<String> {
    match reason {
        EndReason::YouLeft | EndReason::Cancelled | EndReason::TheyLeft => None,
        EndReason::Dropped => Some(match kind {
            CallKind::Direct => format!("Your call with {name} dropped. The connection was lost."),
            _ => format!("You were disconnected from {name}. The connection was lost."),
        }),
        _ => Some(reason_text(reason, kind, name, alone_after_secs)),
    }
}

/// The strip a call shows while this device is the only one in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AloneNotice {
    pub title: String,
    /// When the engine will leave, once that is known.
    pub detail: Option<String>,
}

/// What the call says while nobody else is in it. `had_others` tells a direct call still ringing from one whose
/// other side left. `alone_ms` is how long it has been alone; `after_ms` is when the engine leaves.
pub fn alone_notice(kind: CallKind, name: &str, had_others: bool, alone_ms: u64, after_ms: u64) -> AloneNotice {
    let left = after_ms.saturating_sub(alone_ms);
    let ends = (left > 0).then(|| clock(left.div_ceil(1000) * 1000));
    match (kind, had_others) {
        (CallKind::Direct, false) => AloneNotice { title: format!("Calling {name}\u{2026}"), detail: Some("Waiting for them to answer".into()) },
        (CallKind::Direct, true) => AloneNotice {
            title: format!("{name} left the call"),
            detail: Some(ends.map_or_else(|| "Ending the call".into(), |t| format!("The call ends in {t} unless they come back"))),
        },
        (_, true) => AloneNotice {
            title: "Everyone else left".into(),
            detail: Some(ends.map_or_else(|| "Ending the call".into(), |t| format!("The call ends in {t} unless someone joins"))),
        },
        (_, false) => AloneNotice {
            title: "You\u{2019}re the only one here".into(),
            detail: Some(ends.map_or_else(|| "Ending the call".into(), |t| format!("The call ends in {t} unless someone joins"))),
        },
    }
}

/// A sound for a roster change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RosterSound {
    Join,
    Leave,
}

/// The sound a change of who is in the call plays: this device joining or someone arriving plays Join; someone
/// going or the call ending plays Leave. `None` before and after for no call. One sound per change, joins first.
pub fn roster_sound(before: Option<&[&str]>, after: Option<&[&str]>) -> Option<RosterSound> {
    match (before, after) {
        (None, Some(_)) => Some(RosterSound::Join),
        (Some(_), None) => Some(RosterSound::Leave),
        (Some(b), Some(a)) => {
            if a.iter().any(|x| !b.contains(x)) {
                Some(RosterSound::Join)
            } else if b.iter().any(|x| !a.contains(x)) {
                Some(RosterSound::Leave)
            } else {
                None
            }
        }
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(you_left: bool, left_alone: bool, had_others: bool, others_at_end: usize) -> EndFacts {
        EndFacts { you_left, left_alone, had_others, others_at_end, declined: false }
    }

    #[test]
    fn a_declined_direct_call_says_so_and_a_rung_out_one_does_not() {
        use CallKind::*;
        let declined = EndFacts { declined: true, ..facts(false, false, false, 0) };
        assert_eq!(classify(Direct, declined), EndReason::Declined);
        assert_eq!(classify(Direct, facts(false, false, false, 0)), EndReason::NoAnswer, "rang out");
        assert_eq!(classify(Direct, EndFacts { you_left: true, ..declined }), EndReason::Cancelled, "the user hung up first");
        assert_eq!(classify(Group, EndFacts { had_others: true, others_at_end: 1, ..declined }), EndReason::Dropped, "groups unchanged");
        assert_eq!(title(EndReason::Declined), "Call declined");
        assert_eq!(title(EndReason::NoAnswer), "No answer");
        assert_eq!(reason_text(EndReason::Declined, Direct, "Ana", 180), "Ana declined the call.");
        assert_eq!(again_label(Direct, EndReason::Declined), again_label(Direct, EndReason::NoAnswer));
        assert_eq!(lasted(EndReason::Declined, 5_000), None);
        assert_eq!(toast_elsewhere(EndReason::Declined, Direct, "Ana", 180).as_deref(), Some("Ana declined the call."));
    }

    #[test]
    fn the_reason_comes_from_what_was_seen() {
        use CallKind::*;
        assert_eq!(classify(Channel, facts(false, true, true, 0)), EndReason::Alone, "the engine's word wins");
        assert_eq!(classify(Direct, facts(true, false, false, 0)), EndReason::Cancelled);
        assert_eq!(classify(Direct, facts(true, false, true, 0)), EndReason::TheyLeft);
        assert_eq!(classify(Direct, facts(true, false, true, 1)), EndReason::YouLeft);
        assert_eq!(classify(Channel, facts(true, false, false, 0)), EndReason::YouLeft, "alone in a channel is just leaving");
        assert_eq!(classify(Direct, facts(false, false, false, 0)), EndReason::NoAnswer);
        assert_eq!(classify(Group, facts(false, false, true, 2)), EndReason::Dropped);
        assert_eq!(classify(Channel, facts(false, false, false, 0)), EndReason::Dropped);
    }

    #[test]
    fn reasons_read_in_plain_words() {
        assert_eq!(reason_text(EndReason::Alone, CallKind::Channel, "#general", 180), "Nobody else was here for 3 minutes, so Dissent hung up for you.");
        assert_eq!(reason_text(EndReason::TheyLeft, CallKind::Direct, "Ana", 180), "Ana hung up.");
        assert_eq!(reason_text(EndReason::NoAnswer, CallKind::Direct, "Ana", 180), "Ana didn\u{2019}t pick up.");
        assert_eq!(reason_text(EndReason::YouLeft, CallKind::Channel, "#general", 180), "You left #general.");
        assert!(reason_text(EndReason::Dropped, CallKind::Group, "Team", 180).starts_with("The connection was lost"));
        assert_eq!(title(EndReason::Dropped), "Call dropped");
        assert_eq!(reason_text(EndReason::Alone, CallKind::Group, "T", 60), "Nobody else was here for 1 minute, so Dissent hung up for you.");
        assert!(is_problem(EndReason::Dropped) && !is_problem(EndReason::Alone));
    }

    #[test]
    fn the_action_fits_the_call() {
        assert_eq!(again_label(CallKind::Direct, EndReason::TheyLeft), "Call back");
        assert_eq!(again_label(CallKind::Direct, EndReason::NoAnswer), "Call again");
        assert_eq!(again_label(CallKind::Channel, EndReason::Dropped), "Rejoin");
        assert_eq!(again_label(CallKind::Group, EndReason::Alone), "Rejoin");
    }

    #[test]
    fn length_and_company_read_short() {
        assert_eq!(clock(42_000), "0:42");
        assert_eq!(clock(724_000), "12:04");
        assert_eq!(clock(3_723_000), "1:02:03");
        assert_eq!(lasted(EndReason::YouLeft, 61_000).as_deref(), Some("Lasted 1:01"));
        assert_eq!(lasted(EndReason::NoAnswer, 61_000), None);
        assert_eq!(with_line(&[]), None);
        assert_eq!(with_line(&["Ana"]).as_deref(), Some("With Ana"));
        assert_eq!(with_line(&["Ana", "Ben"]).as_deref(), Some("With Ana and Ben"));
        assert_eq!(with_line(&["Ana", "Ben", "Cy"]).as_deref(), Some("With Ana, Ben and Cy"));
        assert_eq!(with_line(&["Ana", "Ben", "Cy", "Di", ""]).as_deref(), Some("With Ana, Ben and 2 others"));
    }

    #[test]
    fn only_unexpected_ends_toast_from_elsewhere() {
        assert_eq!(toast_elsewhere(EndReason::YouLeft, CallKind::Channel, "#a", 180), None);
        assert_eq!(toast_elsewhere(EndReason::TheyLeft, CallKind::Direct, "Ana", 180), None);
        assert!(toast_elsewhere(EndReason::Dropped, CallKind::Direct, "Ana", 180).is_some_and(|t| t.contains("Ana")));
        assert!(toast_elsewhere(EndReason::Alone, CallKind::Channel, "#a", 180).is_some());
    }

    #[test]
    fn alone_counts_down_to_the_automatic_leave() {
        let n = alone_notice(CallKind::Direct, "Ana", true, 19_000, 180_000);
        assert_eq!(n.title, "Ana left the call");
        assert_eq!(n.detail.as_deref(), Some("The call ends in 2:41 unless they come back"));
        let ringing = alone_notice(CallKind::Direct, "Ana", false, 5_000, 180_000);
        assert_eq!(ringing.title, "Calling Ana\u{2026}");
        let channel = alone_notice(CallKind::Channel, "#a", false, 179_500, 180_000);
        assert_eq!(channel.detail.as_deref(), Some("The call ends in 0:01 unless someone joins"));
        assert_eq!(alone_notice(CallKind::Group, "T", true, 200_000, 180_000).detail.as_deref(), Some("Ending the call"));
    }

    #[test]
    fn roster_changes_pick_one_sound() {
        assert_eq!(roster_sound(None, Some(&[])), Some(RosterSound::Join), "this device joined");
        assert_eq!(roster_sound(Some(&["a"]), None), Some(RosterSound::Leave), "the call ended");
        assert_eq!(roster_sound(Some(&["a"]), Some(&["a", "b"])), Some(RosterSound::Join));
        assert_eq!(roster_sound(Some(&["a", "b"]), Some(&["a"])), Some(RosterSound::Leave));
        assert_eq!(roster_sound(Some(&["a"]), Some(&["b"])), Some(RosterSound::Join), "one sound, the arrival");
        assert_eq!(roster_sound(Some(&["a"]), Some(&["a"])), None);
        assert_eq!(roster_sound(None, None), None);
    }
}
