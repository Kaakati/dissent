//! Mentions (a port of the web UI's `lib/mentions.ts`): the `@` token under the composer's caret, the members a token
//! matches, the mentions a sent text carries, and a body's text split into plain runs and mention pills. The engine
//! validates every mention on arrival, so the composer only offers what the user may send.
//!
//! The web UI knows two kinds of mention: a person (`@Name`) and `@everyone`. There are no role, `@here` or channel
//! mentions to port.

use crate::text::{is_js_space, is_word_char, locale_compare};

/// A mention the user picked. `Everyone` stands for the whole server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MentionPick {
    User { id: String, name: String },
    Everyone,
}

/// The `@` that starts the word the caret is in: its byte offset, and the text typed after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveMention {
    pub start: usize,
    pub query: String,
}

/// The `@` token the caret (a byte offset) is in, or `None` when it is not in one: `(^|\s)@([^\s@]*)$` on the text
/// before the caret.
pub fn active_mention(text: &str, caret: usize) -> Option<ActiveMention> {
    let before = &text[..caret];
    let query_start = before.rfind(|c: char| is_js_space(c) || c == '@').map_or(0, |k| k + before[k..].chars().next().map_or(0, char::len_utf8));
    let at = query_start.checked_sub(1)?;
    if before.as_bytes()[at] != b'@' {
        return None;
    }
    if before[..at].chars().next_back().is_some_and(|c| !is_js_space(c)) {
        return None;
    }
    Some(ActiveMention { start: at, query: before[query_start..].to_string() })
}

/// A member, as the mention list needs one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MentionMember {
    pub root_id: String,
    pub display_name: String,
    pub handle: Option<String>,
    pub banned: bool,
    pub online: Option<bool>,
    /// The presence (`online`, `idle`, `dnd`, `offline`), when known.
    pub status: Option<String>,
}

/// A row of the mention list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub pick: MentionPick,
    /// What the row shows: the name, or "everyone".
    pub label: String,
    pub handle: Option<String>,
    /// The member's root id (the avatar's seed), or `None` for `@everyone`.
    pub avatar: Option<String>,
    /// Lower sorts first: a prefix of the name ranks above a word start, which ranks above a substring.
    pub rank: u8,
    pub online: bool,
}

/// The most rows the list shows. More matches are counted in its header, and typing narrows them.
pub const MAX_ROWS: usize = 8;

fn rank_of(text: Option<&str>, q: &str) -> Option<u8> {
    let t = text.filter(|t| !t.is_empty())?.to_lowercase();
    if t.starts_with(q) {
        return Some(0);
    }
    let words = t.split(|c: char| is_js_space(c) || matches!(c, '.' | '_' | '-'));
    if words.into_iter().any(|w| w.starts_with(q)) {
        return Some(1);
    }
    t.contains(q).then_some(2)
}

/// The members a query matches, by name or handle, ignoring case, best first: by match rank, then online before
/// offline, then by name. Banned members and the user (`me`) are left out. `@everyone` is offered only when `everyone`
/// is set (the user holds the permission), and only for a query it matches. All matches are returned; the list shows
/// the first [`MAX_ROWS`].
pub fn candidates_for(members: &[MentionMember], query: &str, everyone: bool, me: Option<&str>) -> Vec<Candidate> {
    let q = query.to_lowercase();
    let mut out = Vec::new();
    for m in members {
        if m.banned || Some(m.root_id.as_str()) == me {
            continue;
        }
        let Some(rank) = [rank_of(Some(&m.display_name), &q), rank_of(m.handle.as_deref(), &q)].into_iter().flatten().min()
        else {
            continue;
        };
        out.push(Candidate {
            pick: MentionPick::User { id: m.root_id.clone(), name: m.display_name.clone() },
            label: m.display_name.clone(),
            handle: m.handle.clone(),
            avatar: Some(m.root_id.clone()),
            rank,
            online: m.online == Some(true) || m.status.as_deref().is_some_and(|s| s != "offline"),
        });
    }
    if everyone {
        if let Some(rank) = rank_of(Some("everyone"), &q) {
            out.push(Candidate { pick: MentionPick::Everyone, label: "everyone".into(), handle: None, avatar: None, rank, online: true });
        }
    }
    out.sort_by(|a, b| {
        a.rank.cmp(&b.rank).then_with(|| b.online.cmp(&a.online)).then_with(|| locale_compare(&a.label, &b.label))
    });
    out
}

/// The text a pick inserts: "@Name" for a person, "@everyone" for the server.
pub fn mention_text(pick: &MentionPick) -> String {
    match pick {
        MentionPick::Everyone => "@everyone".into(),
        MentionPick::User { name, .. } => format!("@{name}"),
    }
}

/// Puts a picked mention in place of the typed token, with a space after it. Returns the new text and the caret (byte
/// offsets) after the space.
pub fn insert_pick(text: &str, mention: &ActiveMention, pick: &MentionPick) -> (String, usize) {
    let end = mention.start + 1 + mention.query.len();
    let insert = format!("{} ", mention_text(pick));
    let next = format!("{}{insert}{}", &text[..mention.start], &text[end..]);
    (next, mention.start + insert.len())
}

/// A resolved mention in a message: the person's id and the name the token shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionRef {
    pub id: String,
    pub display_name: String,
}

/// What a run of a message's text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MentionKind {
    Person(MentionRef),
    Everyone,
}

/// A run of a message's text: plain (`mention` is `None`) or a mention pill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionSegment {
    pub text: String,
    pub mention: Option<MentionKind>,
}

/// The text split into plain runs and mentions. A mention is "@Name" for a resolved person, or "@everyone" when
/// `everyone` is set. The token must start a word and end one, so "@Maya" does not match "@Mayan". People are tried in
/// the order given, before `@everyone`.
pub fn split_mentions(text: &str, refs: &[MentionRef], everyone: bool) -> Vec<MentionSegment> {
    let mut tokens: Vec<(Vec<char>, MentionKind)> =
        refs.iter().map(|r| (format!("@{}", r.display_name).chars().collect(), MentionKind::Person(r.clone()))).collect();
    if everyone {
        tokens.push(("@everyone".chars().collect(), MentionKind::Everyone));
    }
    let s: Vec<char> = text.chars().collect();
    let word_at = |k: Option<usize>| k.and_then(|k| s.get(k)).is_some_and(|&c| is_word_char(c));
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    while i < s.len() {
        let hit = tokens.iter().find(|(token, _)| {
            crate::text::starts_at(&s, i, token) && !word_at(i.checked_sub(1)) && !word_at(Some(i + token.len()))
        });
        if let Some((token, kind)) = hit {
            if !plain.is_empty() {
                out.push(MentionSegment { text: std::mem::take(&mut plain), mention: None });
            }
            out.push(MentionSegment { text: token.iter().collect(), mention: Some(kind.clone()) });
            i += token.len();
        } else {
            plain.push(s[i]);
            i += 1;
        }
    }
    if !plain.is_empty() {
        out.push(MentionSegment { text: plain, mention: None });
    }
    out
}

/// The mentions argument of a send: the member ids and whether `@everyone` is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionArg {
    pub users: Vec<String>,
    pub everyone: bool,
}

/// The mentions argument of a send, or `None` when the text carries none, so an ordinary send keeps its arguments.
pub fn mention_arg(picks: &[MentionPick]) -> Option<MentionArg> {
    if picks.is_empty() {
        return None;
    }
    Some(MentionArg {
        users: picks.iter().filter_map(|p| if let MentionPick::User { id, .. } = p { Some(id.clone()) } else { None }).collect(),
        everyone: picks.iter().any(|p| matches!(p, MentionPick::Everyone)),
    })
}

/// The picks a sent text still carries: a person whose "@Name" is in the text, and `@everyone` when its token is. A
/// pick removed from the text (the user deleted it) is not sent. Only the first occurrence of a token is looked at,
/// and only its end must be a word boundary, as in the web UI.
pub fn picks_in_text(text: &str, picks: &[MentionPick]) -> Vec<MentionPick> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for p in picks {
        let key = match p {
            MentionPick::Everyone => "everyone",
            MentionPick::User { id, .. } => id.as_str(),
        };
        if seen.contains(&key) {
            continue;
        }
        let token = mention_text(p);
        let bounded = text.find(&token).is_some_and(|at| text[at + token.len()..].chars().next().is_none_or(|c| !is_word_char(c)));
        if bounded {
            seen.push(key);
            out.push(p.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, name: &str, handle: Option<&str>, online: bool) -> MentionMember {
        MentionMember {
            root_id: id.into(),
            display_name: name.into(),
            handle: handle.map(Into::into),
            online: Some(online),
            ..Default::default()
        }
    }

    #[test]
    fn the_active_token_is_the_at_word_under_the_caret() {
        assert_eq!(active_mention("hi @ma", 6), Some(ActiveMention { start: 3, query: "ma".into() }));
        assert_eq!(active_mention("@", 1), Some(ActiveMention { start: 0, query: "".into() }));
        assert_eq!(active_mention("mail@ma", 7), None, "an @ inside a word");
        assert_eq!(active_mention("@ma x", 5), None, "the caret left the word");
        assert_eq!(active_mention("a@@b", 4), None);
        assert_eq!(active_mention("é @é", "é @é".len()), Some(ActiveMention { start: 3, query: "é".into() }));
        assert_eq!(active_mention("no at", 5), None);
    }

    #[test]
    fn candidates_rank_prefix_then_word_start_then_substring_then_online_then_name() {
        let members = vec![
            member("1", "Samuel", None, false),
            member("2", "Ada Sam", None, false),
            member("3", "Basam", None, false),
            member("4", "sammy", None, true),
            member("5", "Zed", Some("sam_z"), false),
            member("6", "Other", None, true),
        ];
        let names: Vec<String> = candidates_for(&members, "Sam", false, None).into_iter().map(|c| c.label).collect();
        assert_eq!(names, ["sammy", "Samuel", "Zed", "Ada Sam", "Basam"]);
    }

    #[test]
    fn candidates_leave_out_banned_and_me_and_offer_everyone_with_permission() {
        let mut banned = member("b", "Eve", None, true);
        banned.banned = true;
        let members = vec![banned, member("me", "Evan", None, true), member("x", "Everett", None, false)];
        let rows = candidates_for(&members, "ev", true, Some("me"));
        assert_eq!(rows.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["everyone", "Everett"]);
        assert_eq!(rows[0].pick, MentionPick::Everyone);
        assert!(candidates_for(&members, "ev", false, Some("me")).iter().all(|c| c.pick != MentionPick::Everyone));
        assert!(candidates_for(&[], "zz", true, None).is_empty());
    }

    #[test]
    fn a_presence_other_than_offline_is_online() {
        let mut m = member("1", "A", None, false);
        m.online = None;
        m.status = Some("idle".into());
        assert!(candidates_for(&[m.clone()], "", false, None)[0].online);
        m.status = Some("offline".into());
        assert!(!candidates_for(&[m], "", false, None)[0].online);
    }

    #[test]
    fn a_pick_replaces_the_token_and_puts_the_caret_after_a_space() {
        let text = "hi @ma there";
        let active = active_mention(text, 6).unwrap();
        let pick = MentionPick::User { id: "1".into(), name: "Maya".into() };
        assert_eq!(insert_pick(text, &active, &pick), ("hi @Maya  there".into(), 9));
    }

    #[test]
    fn split_mentions_needs_word_boundaries() {
        let maya = MentionRef { id: "1".into(), display_name: "Maya".into() };
        let segs = split_mentions("hi @Maya and @Mayan, @everyone!", std::slice::from_ref(&maya), true);
        assert_eq!(
            segs,
            vec![
                MentionSegment { text: "hi ".into(), mention: None },
                MentionSegment { text: "@Maya".into(), mention: Some(MentionKind::Person(maya.clone())) },
                MentionSegment { text: " and @Mayan, ".into(), mention: None },
                MentionSegment { text: "@everyone".into(), mention: Some(MentionKind::Everyone) },
                MentionSegment { text: "!".into(), mention: None },
            ]
        );
        assert_eq!(split_mentions("x@Maya", std::slice::from_ref(&maya), false).len(), 1);
        assert_eq!(split_mentions("@everyone", &[], false), vec![MentionSegment { text: "@everyone".into(), mention: None }]);
    }

    #[test]
    fn mention_arg_and_picks_in_text() {
        let maya = MentionPick::User { id: "1".into(), name: "Maya".into() };
        assert_eq!(mention_arg(&[]), None);
        assert_eq!(
            mention_arg(&[maya.clone(), MentionPick::Everyone]),
            Some(MentionArg { users: vec!["1".into()], everyone: true })
        );
        let picks = [maya.clone(), maya.clone(), MentionPick::Everyone];
        assert_eq!(picks_in_text("hi @Maya", &picks), vec![maya.clone()]);
        assert_eq!(picks_in_text("hi @Mayan", &picks), vec![]);
        assert_eq!(picks_in_text("@everyone @Maya.", &picks), vec![maya, MentionPick::Everyone]);
    }
}
