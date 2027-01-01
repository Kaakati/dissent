//! Polls, in server channels, DMs and groups. A poll is a message: its text is the question, and the poll itself
//! travels as an extension of the sealed payload (`attachments::pack_poll`), so an older client shows the question as
//! a plain message. A vote is its own sealed event (`SealedKind::Vote` in a channel, inside a carrier; `Action::Vote`
//! in a conversation). The author ends a poll early by editing it with `ended_ms` set. Each reader tallies the votes
//! itself: per person the latest vote wins, and a vote made after the poll closed does not count.
//! See `docs/design/22-polls.md`.

use std::collections::BTreeMap;

use dissent_events::{carry_mls, ChannelId, EventId, Hlc, SealedKind};
use dissent_identity::{CommunityId, RootId};
use serde::{Deserialize, Serialize};

use crate::engine::{clean_text, now_ms, Engine};
use crate::error::{CoreError, Result};
use crate::groups::{Action, ConvId};
use crate::views::{DmItem, MessageItem, PollAnswerView, PollView};

/// Longest question, in characters.
pub const MAX_POLL_QUESTION_CHARS: usize = 300;
/// Longest answer, in characters.
pub const MAX_POLL_ANSWER_CHARS: usize = 55;
/// Fewest answers a poll has.
pub const MIN_POLL_ANSWERS: usize = 2;
/// Most answers a poll has.
pub const MAX_POLL_ANSWERS: usize = 10;
/// Shortest poll: one hour.
pub const MIN_POLL_DURATION_MS: u64 = 60 * 60 * 1000;
/// Longest poll: two weeks.
pub const MAX_POLL_DURATION_MS: u64 = 14 * 24 * 60 * 60 * 1000;
/// Most voter names an answer lists for its tooltip.
pub const VOTER_NAMES: usize = 10;

/// What an author fills in to ask a poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollDraft {
    pub question: String,
    pub answers: Vec<String>,
    /// True when a voter may choose more than one answer.
    pub multi: bool,
    /// How long voting stays open, from when the poll is sent.
    pub duration_ms: u64,
}

impl PollDraft {
    /// The poll to send at `now_ms`: text trimmed, blank answers dropped, every limit checked.
    pub(crate) fn into_spec(self, now_ms: u64) -> Result<PollSpec> {
        let question = clean_text(&self.question, "poll question")?;
        let answers: Vec<String> = self
            .answers
            .iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
        if !(MIN_POLL_DURATION_MS..=MAX_POLL_DURATION_MS).contains(&self.duration_ms) {
            return Err(CoreError::Invalid("a poll lasts between one hour and two weeks".into()));
        }
        let spec = PollSpec {
            question,
            answers,
            multi: self.multi,
            ends_ms: now_ms.saturating_add(self.duration_ms),
            ended_ms: None,
        };
        if !spec.is_valid() {
            return Err(CoreError::Invalid(format!(
                "a poll asks a question of at most {MAX_POLL_QUESTION_CHARS} characters, with {MIN_POLL_ANSWERS} to \
                 {MAX_POLL_ANSWERS} answers of at most {MAX_POLL_ANSWER_CHARS} characters"
            )));
        }
        Ok(spec)
    }
}

/// A poll as it travels, postcard-encoded in the `EXT_POLL` extension of a message's sealed payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PollSpec {
    pub question: String,
    pub answers: Vec<String>,
    pub multi: bool,
    /// When voting closes, in ms since the Unix epoch.
    pub ends_ms: u64,
    /// Set by the author's edit that ends the poll early: when they ended it.
    pub ended_ms: Option<u64>,
}

impl PollSpec {
    /// True when the poll keeps every limit. A reader drops a poll that does not, and shows the message as text.
    pub(crate) fn is_valid(&self) -> bool {
        let question = self.question.chars().count();
        (1..=MAX_POLL_QUESTION_CHARS).contains(&question)
            && (MIN_POLL_ANSWERS..=MAX_POLL_ANSWERS).contains(&self.answers.len())
            && self
                .answers
                .iter()
                .all(|a| !a.trim().is_empty() && a.chars().count() <= MAX_POLL_ANSWER_CHARS)
    }

    /// When voting closes: at the end the author set, or earlier if they ended it.
    pub(crate) fn closes_ms(&self) -> u64 {
        self.ended_ms.map_or(self.ends_ms, |ended| ended.min(self.ends_ms))
    }

    /// The choices as a vote on this poll keeps them: sorted, without repeats. `None` when an answer does not exist,
    /// or a single-answer poll gets more than one. No choices removes the vote.
    pub(crate) fn clean_choices(&self, choices: &[u8]) -> Option<Vec<u8>> {
        let mut out = choices.to_vec();
        out.sort_unstable();
        out.dedup();
        let known = out.iter().all(|c| usize::from(*c) < self.answers.len());
        (known && (self.multi || out.len() <= 1)).then_some(out)
    }

    /// This poll, ended by its author at `now_ms`. Ending it again keeps the first end.
    pub(crate) fn ended_at(mut self, now_ms: u64) -> Self {
        self.ended_ms = Some(self.ended_ms.unwrap_or(now_ms).min(now_ms));
        self
    }
}

/// One vote as a reader holds it: when, by whom, and the answers chosen (none withdraws the vote).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VoteOp {
    pub hlc: Hlc,
    pub who: RootId,
    pub choices: Vec<u8>,
}

/// The sealed text of a channel vote: the chosen answers' positions, comma separated. Empty withdraws the vote.
pub(crate) fn vote_text(choices: &[u8]) -> String {
    choices.iter().map(u8::to_string).collect::<Vec<_>>().join(",")
}

/// The choices in a channel vote's sealed text, or `None` when it is not one.
pub(crate) fn vote_choices(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split(',').map(|c| c.parse::<u8>().ok()).collect()
}

/// Each person's standing vote: their latest vote made while the poll was open, if it names answers the poll has.
/// A vote from after the poll closed, or an invalid one, is ignored, so the one before it stands. A withdrawn vote
/// leaves the person out.
pub(crate) fn tally(spec: &PollSpec, ops: &[VoteOp]) -> BTreeMap<RootId, Vec<u8>> {
    let closes = spec.closes_ms();
    let mut latest: BTreeMap<RootId, (Hlc, Vec<u8>)> = BTreeMap::new();
    for op in ops {
        if op.hlc.wall_ms > closes {
            continue;
        }
        let Some(choices) = spec.clean_choices(&op.choices) else {
            continue;
        };
        let newer = latest.get(&op.who).is_none_or(|(hlc, _)| op.hlc > *hlc);
        if newer {
            latest.insert(op.who, (op.hlc, choices));
        }
    }
    latest
        .into_iter()
        .filter(|(_, (_, choices))| !choices.is_empty())
        .map(|(who, (_, choices))| (who, choices))
        .collect()
}

/// The poll as `me` sees it, with names from `name_of`.
pub(crate) fn poll_view(me: &RootId, spec: &PollSpec, ops: &[VoteOp], name_of: impl Fn(&RootId) -> String) -> PollView {
    let standing = tally(spec, ops);
    let answers = spec
        .answers
        .iter()
        .enumerate()
        .map(|(at, text)| {
            let who: Vec<&RootId> = standing
                .iter()
                .filter(|(_, choices)| choices.contains(&(at as u8)))
                .map(|(who, _)| who)
                .collect();
            PollAnswerView {
                text: text.clone(),
                votes: who.len(),
                mine: who.contains(&me),
                names: who.iter().take(VOTER_NAMES).map(|r| name_of(r)).collect(),
            }
        })
        .collect();
    PollView {
        question: spec.question.clone(),
        answers,
        multi: spec.multi,
        ends_ms: spec.ends_ms,
        ended_ms: spec.ended_ms,
        voters: standing.len(),
    }
}

impl Engine {
    /// Asks a poll in a channel. The question is the message text, and may mention people like a message.
    pub async fn send_poll(&self, community: CommunityId, channel: ChannelId, draft: PollDraft) -> Result<MessageItem> {
        let spec = draft.into_spec(now_ms())?;
        let plain = crate::attachments::pack_poll(&spec, None)?;
        self.send_channel_plain(community, channel, plain).await
    }

    /// Votes on the poll `poll` in a channel with the answers at `choices` (positions). No choices withdraws our
    /// vote. Refused once the poll has closed, or when a choice does not fit it.
    pub async fn vote_poll(&self, community: CommunityId, channel: ChannelId, poll: EventId, choices: Vec<u8>) -> Result<()> {
        let spec = self.channel_poll(community, channel, poll)?;
        let choices = open_choices(&spec, &choices)?;
        let text = vote_text(&choices);
        let kind = SealedKind::Vote { target: poll };
        let payload = if self.is_private_channel(community, channel) {
            self.private_payload(community, channel, kind, &text).await?
        } else {
            self.wait_until_sealable(community).await;
            let (epoch, ciphertext) = self.seal(community, &text)?;
            carry_mls(kind, epoch, ciphertext)?
        };
        let se = self.author_publish(community, channel, payload).await?;
        self.store_content(community, se.event.id, se.event.body.hlc, text);
        Ok(())
    }

    /// Ends our own poll `poll` in a channel now, before its set end. Votes made after this do not count.
    pub async fn end_poll(&self, community: CommunityId, channel: ChannelId, poll: EventId) -> Result<()> {
        let spec = self.channel_poll(community, channel, poll)?;
        let author = {
            let w = self.read();
            w.communities
                .get(&community)
                .and_then(|c| c.state().messages.get(&channel)?.iter().find(|m| m.id == poll).map(|m| m.author))
        };
        if author != Some(self.inner.me) {
            return Err(CoreError::Invalid("only the poll's author can end it".into()));
        }
        let plain = crate::attachments::pack_poll(&spec.ended_at(now_ms()), None)?;
        self.edit_message_plain(community, channel, poll, plain).await
    }

    /// The poll `poll` in a channel, as this device reads it now.
    fn channel_poll(&self, community: CommunityId, channel: ChannelId, poll: EventId) -> Result<PollSpec> {
        let w = self.read();
        let c = w
            .communities
            .get(&community)
            .ok_or_else(|| crate::engine::not_found(&community))?;
        let live = c
            .state()
            .messages
            .get(&channel)
            .is_some_and(|ms| ms.iter().any(|m| m.id == poll && !m.deleted));
        let spec = c.content.get(&poll).and_then(|(_, text)| crate::attachments::poll_of(text));
        match spec {
            Some(spec) if live => Ok(spec),
            _ => Err(CoreError::NotFound(format!("poll {poll}"))),
        }
    }

    /// Asks a poll in a conversation (a DM or a group).
    pub async fn conv_send_poll(&self, conv: ConvId, draft: PollDraft) -> Result<DmItem> {
        let spec = draft.into_spec(now_ms())?;
        let plain = crate::attachments::pack_poll(&spec, None)?;
        self.send_conversation_plain(conv, plain).await
    }

    /// Votes on the poll `target` in a conversation. No choices withdraws our vote. See `vote_poll`.
    pub async fn conv_vote_poll(&self, conv: ConvId, target: &str, choices: Vec<u8>) -> Result<()> {
        let target = crate::conv_actions::parse_message_id(target)?;
        let spec = self.conv_poll(conv, target)?;
        let choices = open_choices(&spec, &choices)?;
        self.require_ready(conv)?;
        self.post_action(conv, Action::Vote { target, choices }).await?;
        Ok(())
    }

    /// Ends our own poll `target` in a conversation now. See `end_poll`.
    pub async fn conv_end_poll(&self, conv: ConvId, target: &str) -> Result<()> {
        let id = crate::conv_actions::parse_message_id(target)?;
        let spec = self.conv_poll(conv, id)?;
        self.own_live_message(conv, id)?;
        self.require_ready(conv)?;
        let text = crate::attachments::pack_poll(&spec.ended_at(now_ms()), None)?;
        self.post_action(conv, Action::Edit { target: id, text }).await?;
        Ok(())
    }

    /// Asks a poll in the 1:1 conversation with `peer`.
    pub async fn dm_send_poll(&self, peer: RootId, draft: PollDraft) -> Result<DmItem> {
        let conv = self.ensure_dm(peer)?;
        self.conv_send_poll(conv, draft).await
    }

    /// Votes on the poll `target` in the 1:1 conversation with `peer`.
    pub async fn dm_vote_poll(&self, peer: RootId, target: &str, choices: Vec<u8>) -> Result<()> {
        let conv = self.ensure_dm(peer)?;
        self.conv_vote_poll(conv, target, choices).await
    }

    /// Ends our own poll `target` in the 1:1 conversation with `peer`.
    pub async fn dm_end_poll(&self, peer: RootId, target: &str) -> Result<()> {
        let conv = self.ensure_dm(peer)?;
        self.conv_end_poll(conv, target).await
    }
}

/// The choices of a vote we make now on `spec`: refused once the poll has closed or when they do not fit it.
fn open_choices(spec: &PollSpec, choices: &[u8]) -> Result<Vec<u8>> {
    if now_ms() >= spec.closes_ms() {
        return Err(CoreError::Invalid("the poll has closed".into()));
    }
    spec.clean_choices(choices)
        .ok_or_else(|| CoreError::Invalid("the vote names answers the poll does not have".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(multi: bool) -> PollSpec {
        PollSpec {
            question: "Lunch?".into(),
            answers: vec!["Pizza".into(), "Sushi".into(), "Tacos".into()],
            multi,
            ends_ms: 1_000,
            ended_ms: None,
        }
    }

    fn op(wall_ms: u64, who: u8, choices: &[u8]) -> VoteOp {
        VoteOp {
            hlc: Hlc { wall_ms, counter: 0 },
            who: RootId([who; 32]),
            choices: choices.to_vec(),
        }
    }

    #[test]
    fn the_latest_vote_of_each_person_counts() {
        let ops = [op(20, 1, &[0]), op(10, 1, &[1]), op(30, 2, &[1]), op(40, 1, &[2])];
        let t = tally(&spec(false), &ops);
        assert_eq!(t[&RootId([1; 32])], vec![2]);
        assert_eq!(t[&RootId([2; 32])], vec![1]);
    }

    #[test]
    fn a_withdrawn_vote_leaves_the_person_out() {
        let t = tally(&spec(false), &[op(10, 1, &[0]), op(20, 1, &[])]);
        assert!(t.is_empty());
    }

    #[test]
    fn a_vote_after_the_close_is_ignored_and_the_one_before_stands() {
        let t = tally(&spec(false), &[op(500, 1, &[0]), op(1_001, 1, &[1]), op(1_002, 2, &[2])]);
        assert_eq!(t.len(), 1);
        assert_eq!(t[&RootId([1; 32])], vec![0]);
        let ended = spec(false).ended_at(300);
        assert!(tally(&ended, &[op(400, 1, &[0])]).is_empty());
        assert_eq!(ended.clone().ended_at(900).ended_ms, Some(300), "a second end keeps the first");
    }

    #[test]
    fn several_answers_only_count_on_a_multi_answer_poll() {
        let ops = [op(10, 1, &[2, 0, 2])];
        assert!(tally(&spec(false), &ops).is_empty());
        assert_eq!(tally(&spec(true), &ops)[&RootId([1; 32])], vec![0, 2]);
        assert!(tally(&spec(true), &[op(10, 1, &[3])]).is_empty(), "no fourth answer");
    }

    #[test]
    fn the_view_counts_votes_and_marks_mine() {
        let ops = [op(10, 1, &[0, 1]), op(11, 2, &[1])];
        let v = poll_view(&RootId([1; 32]), &spec(true), &ops, |r| format!("u{}", r.0[0]));
        assert_eq!(v.voters, 2);
        assert_eq!(v.answers.iter().map(|a| a.votes).collect::<Vec<_>>(), vec![1, 2, 0]);
        assert!(v.answers[0].mine && v.answers[1].mine && !v.answers[2].mine);
        assert_eq!(v.answers[1].names, vec!["u1", "u2"]);
    }

    #[test]
    fn vote_text_round_trips() {
        assert_eq!(vote_choices(&vote_text(&[0, 3])), Some(vec![0, 3]));
        assert_eq!(vote_choices(""), Some(vec![]));
        assert_eq!(vote_choices("x"), None);
    }

    #[test]
    fn a_draft_is_trimmed_and_checked() {
        let draft = |answers: &[&str], duration_ms| PollDraft {
            question: " Lunch? ".into(),
            answers: answers.iter().map(|a| a.to_string()).collect(),
            multi: false,
            duration_ms,
        };
        let s = draft(&[" Pizza ", "", "Sushi"], MIN_POLL_DURATION_MS).into_spec(5).unwrap();
        assert_eq!((s.question.as_str(), s.answers.len(), s.ends_ms), ("Lunch?", 2, 5 + MIN_POLL_DURATION_MS));
        assert!(draft(&["Pizza", " "], MIN_POLL_DURATION_MS).into_spec(0).is_err(), "one answer");
        assert!(draft(&["Pizza", "Sushi"], MAX_POLL_DURATION_MS + 1).into_spec(0).is_err());
        let long = "x".repeat(MAX_POLL_ANSWER_CHARS + 1);
        assert!(draft(&["Pizza", &long], MIN_POLL_DURATION_MS).into_spec(0).is_err());
        let many: Vec<String> = (0..=MAX_POLL_ANSWERS).map(|i| i.to_string()).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(draft(&many, MIN_POLL_DURATION_MS).into_spec(0).is_err());
    }

    #[test]
    fn a_poll_survives_packing_and_plain_text_has_none() {
        let s = spec(true);
        let packed = crate::attachments::pack_poll(&s, None).unwrap();
        assert_eq!(crate::attachments::poll_of(&packed), Some(s));
        assert_eq!(crate::attachments::text_of(&packed), "Lunch?");
        assert_eq!(crate::attachments::poll_of("Lunch?"), None);
    }
}
