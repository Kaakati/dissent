//! Polls: the Create a Poll dialog's rules and the poll card's wording. The limits match the engine's
//! (`dissent_core::polls`), which checks them again; the desktop app pins that they agree.

/// Longest question, in characters.
pub const QUESTION_MAX: usize = 300;
/// Longest answer, in characters.
pub const ANSWER_MAX: usize = 55;
/// Fewest answers a poll has, and how many rows the dialog starts with.
pub const MIN_ANSWERS: usize = 2;
/// Most answers a poll has.
pub const MAX_ANSWERS: usize = 10;

const HOUR_MS: u64 = 60 * 60 * 1000;
const DAY_MS: u64 = 24 * HOUR_MS;

/// How long a poll stays open, as the dialog offers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Duration {
    OneHour,
    FourHours,
    EightHours,
    #[default]
    OneDay,
    ThreeDays,
    OneWeek,
    TwoWeeks,
}

impl Duration {
    /// Every choice, shortest first, as the dropdown lists them.
    pub const ALL: [Duration; 7] = [
        Duration::OneHour,
        Duration::FourHours,
        Duration::EightHours,
        Duration::OneDay,
        Duration::ThreeDays,
        Duration::OneWeek,
        Duration::TwoWeeks,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Duration::OneHour => "1 hour",
            Duration::FourHours => "4 hours",
            Duration::EightHours => "8 hours",
            Duration::OneDay => "24 hours",
            Duration::ThreeDays => "3 days",
            Duration::OneWeek => "1 week",
            Duration::TwoWeeks => "2 weeks",
        }
    }

    pub fn ms(self) -> u64 {
        match self {
            Duration::OneHour => HOUR_MS,
            Duration::FourHours => 4 * HOUR_MS,
            Duration::EightHours => 8 * HOUR_MS,
            Duration::OneDay => DAY_MS,
            Duration::ThreeDays => 3 * DAY_MS,
            Duration::OneWeek => 7 * DAY_MS,
            Duration::TwoWeeks => 14 * DAY_MS,
        }
    }
}

impl std::fmt::Display for Duration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// `text` cut to at most `max` characters, as a field keeps what is typed into it.
pub fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The counter under the question: "12 / 300".
pub fn counter(text: &str, max: usize) -> String {
    format!("{} / {max}", text.chars().count())
}

/// The answers that will be sent: trimmed, blank ones left out.
pub fn filled_answers(answers: &[String]) -> Vec<String> {
    answers.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()
}

/// True when Post is enabled: a question, and at least two answers, all within their limits.
pub fn can_post(question: &str, answers: &[String]) -> bool {
    let q = question.trim().chars().count();
    let filled = filled_answers(answers);
    (1..=QUESTION_MAX).contains(&q)
        && (MIN_ANSWERS..=MAX_ANSWERS).contains(&filled.len())
        && filled.iter().all(|a| a.chars().count() <= ANSWER_MAX)
}

/// True while "Add another answer" may add a row.
pub fn can_add_answer(rows: usize) -> bool {
    rows < MAX_ANSWERS
}

/// True when a row's trash button removes it: the dialog keeps at least `MIN_ANSWERS` rows.
pub fn can_remove_answer(rows: usize) -> bool {
    rows > MIN_ANSWERS
}

/// The line under the question: what kind of choice the poll asks for.
pub fn prompt(multi: bool) -> &'static str {
    if multi {
        "Select one or more answers"
    } else {
        "Select one answer"
    }
}

/// The share of voters who chose an answer, in whole percent. A multi-answer poll's shares can add past 100.
pub fn percent(votes: usize, voters: usize) -> u32 {
    if voters == 0 {
        return 0;
    }
    ((votes as f64 * 100.0) / voters as f64).round() as u32
}

/// How long is left until `closes_ms`: "2d left", "23h left", "5m left", or "Poll closed".
pub fn time_left(closes_ms: u64, now_ms: u64) -> String {
    if now_ms >= closes_ms {
        return "Poll closed".into();
    }
    let left = closes_ms - now_ms;
    let minute = 60 * 1000;
    if left >= DAY_MS {
        format!("{}d left", left / DAY_MS)
    } else if left >= HOUR_MS {
        format!("{}h left", left / HOUR_MS)
    } else {
        format!("{}m left", left.div_ceil(minute).max(1))
    }
}

/// The card's footer: "3 votes · 23h left", or "1 vote · Poll closed".
pub fn footer(voters: usize, closes_ms: u64, now_ms: u64) -> String {
    let votes = if voters == 1 { "1 vote".to_string() } else { format!("{voters} votes") };
    format!("{votes} \u{b7} {}", time_left(closes_ms, now_ms))
}

/// The tooltip of a result row: who chose it, with "and N more" past the names given.
pub fn voters_line(names: &[String], votes: usize) -> String {
    if names.is_empty() {
        return "No votes".into();
    }
    let more = votes.saturating_sub(names.len());
    if more == 0 {
        names.join(", ")
    } else {
        format!("{} and {more} more", names.join(", "))
    }
}

/// Toggles answer `at` in `chosen`: a single-answer poll keeps only the newest pick.
pub fn toggle(chosen: &[u8], at: u8, multi: bool) -> Vec<u8> {
    if chosen.contains(&at) {
        return chosen.iter().copied().filter(|c| *c != at).collect();
    }
    if !multi {
        return vec![at];
    }
    let mut out = chosen.to_vec();
    out.push(at);
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn post_needs_a_question_and_two_filled_answers() {
        assert!(!can_post("", &strings(&["a", "b"])));
        assert!(!can_post("  ", &strings(&["a", "b"])));
        assert!(!can_post("Lunch?", &strings(&["a", " "])));
        assert!(can_post("Lunch?", &strings(&["a", "", "b"])));
        assert!(!can_post("Lunch?", &strings(&["a", &"x".repeat(ANSWER_MAX + 1)])));
        assert!(!can_post(&"q".repeat(QUESTION_MAX + 1), &strings(&["a", "b"])));
    }

    #[test]
    fn rows_stay_between_two_and_ten() {
        assert!(can_add_answer(9) && !can_add_answer(10));
        assert!(!can_remove_answer(2) && can_remove_answer(3));
    }

    #[test]
    fn counter_and_clip_count_characters() {
        assert_eq!(counter("", QUESTION_MAX), "0 / 300");
        assert_eq!(counter("héllo", QUESTION_MAX), "5 / 300");
        assert_eq!(clip("héllo", 2), "hé");
    }

    #[test]
    fn durations_default_to_a_day_and_read_like_discord() {
        assert_eq!(Duration::default(), Duration::OneDay);
        assert_eq!(Duration::OneDay.label(), "24 hours");
        assert_eq!(Duration::TwoWeeks.ms(), 14 * DAY_MS);
        assert!(Duration::ALL.windows(2).all(|w| w[0].ms() < w[1].ms()));
    }

    #[test]
    fn percentages_are_of_voters_and_round() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(2, 3), 67);
        assert_eq!(percent(3, 3), 100);
    }

    #[test]
    fn time_left_reads_in_the_largest_unit() {
        let now = 1_000_000;
        assert_eq!(time_left(now + 3 * DAY_MS, now), "3d left");
        assert_eq!(time_left(now + 23 * HOUR_MS + 59 * 60_000, now), "23h left");
        assert_eq!(time_left(now + 90_000, now), "2m left");
        assert_eq!(time_left(now + 1, now), "1m left");
        assert_eq!(time_left(now, now), "Poll closed");
        assert_eq!(footer(1, now, now), "1 vote \u{b7} Poll closed");
        assert_eq!(footer(3, now + 2 * HOUR_MS, now), "3 votes \u{b7} 2h left");
    }

    #[test]
    fn voter_lines_name_people_and_count_the_rest() {
        assert_eq!(voters_line(&[], 0), "No votes");
        assert_eq!(voters_line(&strings(&["Ann", "Bo"]), 2), "Ann, Bo");
        assert_eq!(voters_line(&strings(&["Ann"]), 4), "Ann and 3 more");
    }

    #[test]
    fn toggling_keeps_one_pick_unless_multi() {
        assert_eq!(toggle(&[], 1, false), vec![1]);
        assert_eq!(toggle(&[1], 2, false), vec![2]);
        assert_eq!(toggle(&[2], 2, false), Vec::<u8>::new());
        assert_eq!(toggle(&[2], 0, true), vec![0, 2]);
        assert_eq!(toggle(&[0, 2], 0, true), vec![2]);
    }
}
