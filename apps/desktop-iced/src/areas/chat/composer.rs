//! The composer (`chat/composer.tsx`): a multi-line `text_editor` with Enter to send and Shift+Enter for a new line,
//! the `@` list under the caret, emoticons turning into emoji as a space is typed, Ctrl+B/I/U and Ctrl+Shift+X
//! wrapping the selection, the reply bar, files staged as chips, and a draft kept per conversation.
//!
//! Iced's `text_editor` gives the caret as (line, byte column) and takes one back through `move_to`; the helpers here
//! turn that into the byte offsets `dissent-ui-model` works in. Its text is re-set whole after a conversion, which is
//! cheap at composer sizes and keeps the undo-free editor's caret where the web UI puts it.

use dissent_ui_model::emoticons;
use dissent_ui_model::markdown::wrap_selection;
use dissent_ui_model::mentions::{self, ActiveMention, Candidate, MentionMember, MentionPick};
use iced::keyboard::{key, Key};
use iced::widget::text_editor::{self, Binding, Content, Cursor, KeyPress, Position};

use super::target::{Staged, Target};
use crate::store::lru::Lru;

/// Conversations whose unsent draft is kept.
pub const DRAFTS: usize = 200;
/// A pasted file is read into memory; past this it is not, and the attach button or a drop is the way.
pub const MAX_PASTE_BYTES: u64 = 256 * 1024 * 1024;

/// A reply in progress: the message and its author, for the bar above the composer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub id: String,
    pub author_name: String,
}

/// What a conversation's composer held when the user left it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub caret: usize,
    pub picks: Vec<MentionPick>,
    pub reply: Option<Reply>,
    pub staged: Vec<Staged>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.reply.is_none() && self.staged.is_empty()
    }
}

/// Drafts by conversation, the most recent [`DRAFTS`] kept.
pub struct Drafts(Lru<Target, Draft>);

impl Default for Drafts {
    fn default() -> Self {
        Self(Lru::new(DRAFTS))
    }
}

impl Drafts {
    pub fn put(&mut self, target: Target, draft: Draft) {
        if draft.is_empty() && self.0.get(&target).is_none() {
            return;
        }
        *self.0.touch(target, Draft::default) = draft;
    }

    pub fn take(&mut self, target: &Target) -> Draft {
        match self.0.get_mut(target) {
            Some(d) => std::mem::take(d),
            None => Draft::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// The open `@` list: the token under the caret, its rows, and the highlighted one.
#[derive(Clone, Debug)]
pub struct MentionList {
    pub active: ActiveMention,
    pub rows: Vec<Candidate>,
    pub selected: usize,
}

pub struct Composer {
    pub content: Content,
    pub picks: Vec<MentionPick>,
    pub mention: Option<MentionList>,
    pub reply: Option<Reply>,
    pub staged: Vec<Staged>,
    /// The id of our message being edited here (Up in an empty composer); Enter saves it instead of sending.
    pub editing: Option<String>,
}

impl Default for Composer {
    fn default() -> Self {
        Self { content: Content::new(), picks: Vec::new(), mention: None, reply: None, staged: Vec::new(), editing: None }
    }
}

/// The editor's text and caret as byte offsets: the text with `\n` between lines, the caret, and the selection as a
/// `[start, end)` range when there is one.
pub struct Snapshot {
    pub text: String,
    pub caret: usize,
    pub selection: Option<(usize, usize)>,
}

fn offset_of(lines: &[usize], p: Position) -> usize {
    lines.iter().take(p.line).map(|len| len + 1).sum::<usize>() + p.column
}

/// The editor's text and caret.
pub fn snapshot(content: &Content) -> Snapshot {
    let mut text = String::new();
    let mut lens = Vec::new();
    for (i, line) in content.lines().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        text.push_str(&line.text);
        lens.push(line.text.len());
    }
    let cursor = content.cursor();
    let clamp = |o: usize| o.min(text.len());
    let caret = clamp(offset_of(&lens, cursor.position));
    let selection = cursor.selection.map(|s| clamp(offset_of(&lens, s))).filter(|&s| s != caret).map(|s| (s.min(caret), s.max(caret)));
    Snapshot { text, caret, selection }
}

fn position_of(text: &str, offset: usize) -> Position {
    let offset = offset.min(text.len());
    let before = &text[..offset];
    let line = before.matches('\n').count();
    let column = before.rfind('\n').map_or(offset, |k| offset - k - 1);
    Position { line, column }
}

/// Replaces the editor's text, with the caret at `caret` and, with `anchor`, the text between them selected.
pub fn set_text(content: &mut Content, text: &str, caret: usize, anchor: Option<usize>) {
    let text = text.replace("\r\n", "\n");
    *content = Content::with_text(&text);
    content.move_to(Cursor { position: position_of(&text, caret), selection: anchor.map(|a| position_of(&text, a)) });
}

impl Composer {
    pub fn text(&self) -> String {
        snapshot(&self.content).text
    }

    pub fn is_empty(&self) -> bool {
        self.text().trim().is_empty() && self.staged.is_empty()
    }

    pub fn from_draft(draft: Draft) -> Self {
        let mut c = Self { picks: draft.picks, reply: draft.reply, staged: draft.staged, ..Self::default() };
        set_text(&mut c.content, &draft.text, draft.caret, None);
        c
    }

    /// An edit in progress is dropped on leaving, not kept as a draft.
    pub fn to_draft(&self) -> Draft {
        if self.editing.is_some() {
            return Draft::default();
        }
        let s = snapshot(&self.content);
        Draft { text: s.text, caret: s.caret, picks: self.picks.clone(), reply: self.reply.clone(), staged: self.staged.clone() }
    }

    /// Applies an editor action. Returns whether the text changed. After an insertion of whitespace, the emoticons
    /// before the caret become emoji (when `convert` is on), as `convertWhileTyping` does.
    pub fn perform(&mut self, action: text_editor::Action, convert: bool) -> bool {
        let inserted = matches!(
            action,
            text_editor::Action::Edit(text_editor::Edit::Insert(_) | text_editor::Edit::Paste(_) | text_editor::Edit::Enter)
        );
        let edit = action.is_edit();
        self.content.perform(action);
        if !edit {
            return false;
        }
        if convert && inserted {
            let s = snapshot(&self.content);
            if let Some((text, caret)) = emoticons::convert_while_typing(&s.text, s.caret, true) {
                set_text(&mut self.content, &text, caret, None);
            }
        }
        true
    }

    /// Reads the `@` token under the caret and fills the list from `members`. Closes the list when there is none.
    pub fn refresh_mentions(&mut self, members: &[MentionMember], everyone: bool, me: Option<&str>) {
        let s = snapshot(&self.content);
        let Some(active) = (s.selection.is_none()).then(|| mentions::active_mention(&s.text, s.caret)).flatten() else {
            self.mention = None;
            return;
        };
        let mut rows = mentions::candidates_for(members, &active.query, everyone, me);
        rows.truncate(mentions::MAX_ROWS);
        if rows.is_empty() {
            self.mention = None;
            return;
        }
        let selected = self.mention.as_ref().filter(|m| m.active.start == active.start).map_or(0, |m| m.selected.min(rows.len() - 1));
        self.mention = Some(MentionList { active, rows, selected });
    }

    pub fn move_mention(&mut self, by: isize) {
        if let Some(m) = &mut self.mention {
            let n = m.rows.len() as isize;
            m.selected = (m.selected as isize + by).rem_euclid(n) as usize;
        }
    }

    /// Puts the picked row in place of the typed token, with a space after it.
    pub fn pick_mention(&mut self, index: Option<usize>) {
        let Some(list) = self.mention.take() else { return };
        let Some(row) = list.rows.get(index.unwrap_or(list.selected)) else { return };
        let text = snapshot(&self.content).text;
        let (next, caret) = mentions::insert_pick(&text, &list.active, &row.pick);
        set_text(&mut self.content, &next, caret, None);
        self.picks.push(row.pick.clone());
    }

    /// Wraps the selection in `marker` (an empty pair at the caret), keeping the same words selected.
    pub fn wrap(&mut self, marker: &str) {
        let s = snapshot(&self.content);
        let (start, end) = s.selection.unwrap_or((s.caret, s.caret));
        let w = wrap_selection(&s.text, start, end, marker);
        let anchor = (w.start != w.end).then_some(w.start);
        set_text(&mut self.content, &w.text, w.end, anchor);
    }

    /// Stages files, each once.
    pub fn stage(&mut self, files: Vec<Staged>) {
        for f in files {
            if !self.staged.iter().any(|s| s.path == f.path) {
                self.staged.push(f);
            }
        }
    }

    /// Empties the composer after a send.
    pub fn clear(&mut self) {
        self.content = Content::new();
        self.picks.clear();
        self.mention = None;
        self.reply = None;
        self.staged.clear();
    }
}

/// Keys the composer handles itself, before the editor's own bindings.
#[derive(Clone, Debug)]
pub enum Key2 {
    Send,
    /// Enter: sends, or inside an unclosed ``` block adds a line, as Discord does.
    Enter,
    Wrap(&'static str),
    MentionMove(isize),
    MentionPick,
    Escape,
    /// Ctrl+V: a picture on the clipboard is staged; text pastes as usual.
    PasteFiles,
    /// Up in an empty composer: edit our last message here.
    EditLast,
}

/// The composer's key bindings. `list_open` routes the arrows, Enter, Tab and Esc to the `@` list; `escape_used` says
/// Esc has something to close (the list, the reply bar, an edit); `up_edits` makes Up edit our last message (an
/// empty composer, as in Discord).
pub fn bindings<M: Clone + 'static>(
    list_open: bool,
    escape_used: bool,
    up_edits: bool,
    to: impl Fn(Key2) -> M + 'static,
) -> impl Fn(KeyPress) -> Option<Binding<M>> + 'static {
    move |press: KeyPress| {
        if !matches!(press.status, text_editor::Status::Focused { .. }) {
            return None;
        }
        let m = press.modifiers;
        let latin = press.key.to_latin(press.physical_key);
        if m.command() {
            match latin {
                Some('b') => return Some(Binding::Custom(to(Key2::Wrap("**")))),
                Some('i') => return Some(Binding::Custom(to(Key2::Wrap("*")))),
                Some('u') => return Some(Binding::Custom(to(Key2::Wrap("__")))),
                Some('x') if m.shift() => return Some(Binding::Custom(to(Key2::Wrap("~~")))),
                Some('v') if !m.alt() => return Some(Binding::Sequence(vec![Binding::Custom(to(Key2::PasteFiles)), Binding::Paste])),
                _ => {}
            }
        }
        match press.key.as_ref() {
            Key::Named(key::Named::Enter) if list_open && !m.shift() => Some(Binding::Custom(to(Key2::MentionPick))),
            Key::Named(key::Named::Tab) if list_open => Some(Binding::Custom(to(Key2::MentionPick))),
            Key::Named(key::Named::ArrowUp) if list_open => Some(Binding::Custom(to(Key2::MentionMove(-1)))),
            Key::Named(key::Named::ArrowDown) if list_open => Some(Binding::Custom(to(Key2::MentionMove(1)))),
            Key::Named(key::Named::ArrowUp) if up_edits && !m.shift() && !m.command() && !m.alt() => Some(Binding::Custom(to(Key2::EditLast))),
            Key::Named(key::Named::Enter) if m.shift() => Some(Binding::Enter),
            Key::Named(key::Named::Enter) => Some(Binding::Custom(to(Key2::Enter))),
            Key::Named(key::Named::Escape) if escape_used => Some(Binding::Custom(to(Key2::Escape))),
            _ => Binding::from_key_press(press),
        }
    }
}

/// The name a pasted picture is saved under, in local time: `pasted-image-20261029-142233.png`.
pub fn pasted_name(at: chrono::DateTime<chrono::Local>) -> String {
    format!("pasted-image-{}.png", at.format("%Y%m%d-%H%M%S"))
}

/// Whether a staged file is over the upload limit, so the chip turns red and the send waits.
pub fn over_limit(file: &Staged, limit: u64) -> bool {
    file.size.is_some_and(|s| s > limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str, caret: usize) -> Composer {
        let mut c = Composer::default();
        set_text(&mut c.content, text, caret, None);
        c
    }

    #[test]
    fn caret_offsets_round_trip_across_lines() {
        let c = editor("héllo\nwörld", 10);
        let s = snapshot(&c.content);
        assert_eq!(s.text, "héllo\nwörld");
        assert_eq!(s.caret, 10);
        assert_eq!(&s.text[..s.caret], "héllo\nwö");
    }

    #[test]
    fn a_space_after_an_emoticon_turns_it_into_emoji_at_once() {
        let mut c = editor("hi :P", 5);
        assert!(c.perform(text_editor::Action::Edit(text_editor::Edit::Insert(' ')), true));
        let s = snapshot(&c.content);
        assert_eq!(s.text, "hi 😛 ");
        assert_eq!(s.caret, s.text.len(), "the caret stays after the space");
        let mut off = editor("hi :P", 5);
        off.perform(text_editor::Action::Edit(text_editor::Edit::Insert(' ')), false);
        assert_eq!(off.text(), "hi :P ", "with the setting off the emoticon stays as typed");
    }

    #[test]
    fn formatting_wraps_the_selection_and_keeps_it_selected() {
        let mut c = Composer::default();
        set_text(&mut c.content, "say hello", 9, Some(4));
        c.wrap("**");
        let s = snapshot(&c.content);
        assert_eq!(s.text, "say **hello**");
        assert_eq!(s.selection, Some((6, 11)));
        let mut empty = editor("x", 1);
        empty.wrap("~~");
        assert_eq!(empty.text(), "x~~~~");
    }

    #[test]
    fn a_mention_pick_replaces_the_token_and_is_remembered() {
        let members = vec![
            MentionMember { root_id: "m1".into(), display_name: "Maya".into(), ..Default::default() },
            MentionMember { root_id: "j1".into(), display_name: "Jonas".into(), ..Default::default() },
        ];
        let mut c = editor("hey @ma", 7);
        c.refresh_mentions(&members, false, None);
        let list = c.mention.as_ref().expect("the list opens");
        assert_eq!(list.rows[0].label, "Maya");
        c.pick_mention(None);
        assert_eq!(c.text(), "hey @Maya ");
        assert_eq!(c.picks, vec![MentionPick::User { id: "m1".into(), name: "Maya".into() }]);
        assert!(c.mention.is_none());
        c.refresh_mentions(&members, false, None);
        assert!(c.mention.is_none(), "no token after the space");
    }

    #[test]
    fn drafts_are_kept_per_conversation_and_bounded() {
        let mut drafts = Drafts::default();
        for i in 0..(DRAFTS * 3) {
            drafts.put(Target::Dm { peer: format!("p{i}") }, Draft { text: format!("draft {i}"), ..Default::default() });
        }
        assert_eq!(drafts.len(), DRAFTS);
        let last = Target::Dm { peer: format!("p{}", DRAFTS * 3 - 1) };
        assert_eq!(drafts.take(&last).text, format!("draft {}", DRAFTS * 3 - 1));
        assert!(drafts.take(&Target::Dm { peer: "p0".into() }).is_empty(), "the oldest went");
        // An empty composer adds no entry.
        drafts.put(Target::Dm { peer: "new".into() }, Draft::default());
        assert_eq!(drafts.len(), DRAFTS);
    }

    #[test]
    fn a_draft_round_trips_through_the_composer() {
        let draft = Draft {
            text: "half a thought".into(),
            caret: 4,
            picks: vec![MentionPick::Everyone],
            reply: Some(Reply { id: "m".into(), author_name: "Ada".into() }),
            staged: Vec::new(),
        };
        let c = Composer::from_draft(draft.clone());
        assert_eq!(c.to_draft(), draft);
    }

    #[test]
    fn pasted_pictures_are_named_by_local_time() {
        use chrono::TimeZone;
        let at = chrono::Local.with_ymd_and_hms(2026, 10, 29, 14, 22, 33).unwrap();
        assert_eq!(pasted_name(at), "pasted-image-20261029-142233.png");
    }
}
