//! One conversation's message window (`lib/chat.ts`): the newest page on open, live reloads merged under the
//! scroll-back, older pages above it on scroll, the "New messages" marker, sends shown before the engine lists them,
//! and download progress in place. Pure state: the engine reads happen in `mod.rs` through `store::fetch`.

use dissent_core::{ReactionView, ReplyPreview};
use dissent_ui_model::history::{self, HISTORY_CAP};
use dissent_ui_model::unread::SeenMarkers;

use super::item::{Item, Local};
use crate::store::query::Query;

#[derive(Debug, Default)]
pub struct Timeline {
    /// The engine's messages, oldest first.
    pub items: Vec<Item>,
    /// Our sends the engine has not listed yet, after `items`.
    pub sending: Vec<Item>,
    /// The loaded history reaches the first message.
    pub history_start: bool,
    /// The newest page: read on open and after every change.
    pub newest: Query<()>,
    /// An older page on its way (read when the list is scrolled to its top); `None` when none is.
    pub older: Option<Query<()>>,
    /// The marker read when the conversation opened: the divider goes above the first message after it.
    pub seen_before: Option<u64>,
    pub new_from: Option<String>,
    /// The message a jump or a pin pick asked for, highlighted.
    pub focus: Option<String>,
    /// [`HISTORY_CAP`] messages are loaded: no more older pages.
    pub capped: bool,
    /// The newest message id this device marked read, so a reload marks read once per new message.
    pub read_up_to: Option<String>,
}

impl Timeline {
    pub fn new(seen_before: Option<u64>) -> Self {
        Self { seen_before, ..Default::default() }
    }

    /// Whether the first page has landed.
    pub fn loaded(&self) -> bool {
        self.newest.value().is_some()
    }

    /// Whether an older page should be read now: loaded, not at the start or the cap, none on its way.
    pub fn wants_older(&self) -> bool {
        self.loaded() && !self.history_start && !self.capped && self.older.is_none()
    }

    pub fn oldest_id(&self) -> Option<&str> {
        self.items.first().map(|m| m.id.as_str())
    }

    pub fn newest_id(&self) -> Option<&str> {
        self.items.last().map(|m| m.id.as_str())
    }

    /// Lands the newest page. The first one sets the window and the "New messages" marker; later ones merge under the
    /// scroll-back already shown, so a live message never pulls the history back. Sends the engine now lists stop
    /// showing as ours-on-the-way. Returns whether a message arrived that was not shown before.
    pub fn land_newest(&mut self, generation: u64, page: Vec<Item>, is_channel: bool) -> bool {
        let first = !self.loaded();
        if !self.newest.finish(generation, ()) {
            return false;
        }
        let before = self.newest_id().map(str::to_owned);
        let shown: std::collections::HashSet<String> = self.items.iter().map(|m| m.id.clone()).collect();
        let (items, start) = if self.items.is_empty() {
            history::first_page(page)
        } else {
            history::merge_newest(&self.items, page, self.history_start)
        };
        self.items = items;
        self.history_start = start;
        if first {
            self.new_from = SeenMarkers::new_from_id(self.seen_before, is_channel, self.items.iter().map(|m| (m.id.as_str(), m.ms)))
                .map(str::to_owned);
        }
        let listed = |id: &str| self.items.iter().any(|m| m.id == id);
        self.sending.retain(|m| match &m.local {
            Some(Local::Sent { id, .. }) => !listed(id),
            _ => true,
        });
        self.drop_listed_sends(&shown);
        self.newest_id().map(str::to_owned) != before
    }

    /// A send still on its way can be listed before the engine names it (the engine stores and announces a message
    /// before its network flush returns), so a row new in this page that reads as one of them takes its place: its
    /// own, the same text, sent around the same time. Each new row stands for one send at most.
    fn drop_listed_sends(&mut self, shown: &std::collections::HashSet<String>) {
        let mut fresh: Vec<&Item> = self.items.iter().filter(|m| !shown.contains(&m.id)).collect();
        self.sending.retain(|send| {
            if !matches!(send.local, Some(Local::Sending { .. })) {
                return true;
            }
            match fresh.iter().position(|m| send.is_listed_as(m)) {
                Some(at) => {
                    fresh.remove(at);
                    false
                }
                None => true,
            }
        });
    }

    /// Lands an older page above the window. A short page reaches the start; [`HISTORY_CAP`] loaded stops paging.
    pub fn land_older(&mut self, generation: u64, page: Vec<Item>) {
        if !self.older.as_mut().is_some_and(|q| q.finish(generation, ())) {
            return;
        }
        self.older = None;
        let (items, start) = history::prepend_older(page, &self.items);
        self.items = items;
        self.history_start = start;
        self.capped = self.items.len() >= HISTORY_CAP;
    }

    /// An older read failed: the next scroll to the top tries again.
    pub fn older_failed(&mut self, generation: u64) {
        if self.older.as_mut().is_some_and(|q| {
            q.fail(generation);
            q.needs_fetch()
        }) {
            self.older = None;
        }
    }

    /// Shows a send at once. `local` is its row id until the engine names it.
    pub fn push_sending(&mut self, local: u64, me: &str, text: String, now_ms: u64, reply_to: Option<ReplyPreview>) {
        self.sending.push(Item::sending(local, me, text, now_ms, reply_to));
    }

    /// The engine took a send: it keeps showing until a read lists `id`.
    pub fn sent(&mut self, local: u64, id: String) {
        if self.items.iter().any(|m| m.id == id) {
            self.sending.retain(|m| m.local != Some(Local::Sending { local }));
            return;
        }
        for m in &mut self.sending {
            if m.local == Some(Local::Sending { local }) {
                m.local = Some(Local::Sent { local, id: id.clone() });
            }
        }
    }

    /// A send failed: its row goes, and its text comes back for the composer.
    pub fn rollback(&mut self, local: u64) -> Option<Item> {
        let at = self.sending.iter().position(|m| m.local == Some(Local::Sending { local }))?;
        Some(self.sending.remove(at))
    }

    pub fn find(&self, id: &str) -> Option<&Item> {
        self.items.iter().chain(&self.sending).find(|m| m.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Item> {
        self.items.iter_mut().find(|m| m.id == id)
    }

    /// Download progress, in place until the next read brings the final state. A file already here stays as it is.
    pub fn progress(&mut self, message: &str, attachment: &str, progress: f64) -> bool {
        let Some(a) = self.find_mut(message).and_then(|m| m.attachments.iter_mut().find(|a| a.id == attachment)) else {
            return false;
        };
        if a.state == "downloaded" {
            return false;
        }
        a.state = "downloading".into();
        a.progress = progress.clamp(0.0, 1.0);
        true
    }

    /// The files of the send `local` on its way, shown preparing until the engine lists its message.
    pub fn stage_sending_files(&mut self, local: u64, files: Vec<dissent_core::AttachmentView>) {
        if let Some(m) = self.sending.iter_mut().find(|m| m.local == Some(Local::Sending { local })) {
            m.attachments = files;
        }
    }

    /// How far the engine encrypted a file of a send on its way, by the path it was picked from. Returns whether a
    /// shown file moved.
    pub fn preparing(&mut self, path: &str, progress: f64) -> bool {
        let mut moved = false;
        let files = self.sending.iter_mut().flat_map(|m| m.attachments.iter_mut());
        for a in files.filter(|a| a.state == "preparing" && a.local_path.as_deref() == Some(path)) {
            a.progress = progress.clamp(0.0, 1.0).max(a.progress);
            moved = true;
        }
        moved
    }

    /// How a file this device sent is moving, by attachment id, wherever it shows. Returns whether a shown file changed.
    pub fn upload(&mut self, attachment: &str, upload: &dissent_core::UploadView) -> bool {
        let mut changed = false;
        for a in self.items.iter_mut().flat_map(|m| m.attachments.iter_mut()).filter(|a| a.id == attachment) {
            a.upload = Some(upload.clone());
            changed = true;
        }
        changed
    }

    /// A file's size, by message and attachment id.
    pub fn attachment_size(&self, message: &str, attachment: &str) -> Option<u64> {
        self.items.iter().find(|m| m.id == message)?.attachments.iter().find(|a| a.id == attachment).map(|a| a.size)
    }

    /// The shown files being downloaded now (not paused, failed or waiting).
    pub fn moving_files(&self) -> impl Iterator<Item = &dissent_core::AttachmentView> {
        self.items.iter().flat_map(|m| m.attachments.iter()).filter(|a| a.state == "downloading")
    }

    /// Whether any shown file is moving, so a transfer change can be about this conversation.
    pub fn shows_moving_file(&self) -> bool {
        self.items.iter().any(|m| m.attachments.iter().any(|a| a.state == "downloading" || a.state == "waiting"))
    }

    /// Toggles our reaction at once. Returns the reactions before, to put back if the engine refuses.
    pub fn toggle_reaction(&mut self, id: &str, emoji: &str, me_name: &str) -> Option<Vec<ReactionView>> {
        let m = self.find_mut(id)?;
        let before = m.reactions.clone();
        match m.reactions.iter().position(|r| r.emoji == emoji) {
            Some(i) if m.reactions[i].me => {
                let r = &mut m.reactions[i];
                r.me = false;
                r.count = r.count.saturating_sub(1);
                r.names.retain(|n| n != me_name);
                if r.count == 0 {
                    m.reactions.remove(i);
                }
            }
            Some(i) => {
                let r = &mut m.reactions[i];
                r.me = true;
                r.count += 1;
                if r.names.len() < 3 {
                    r.names.push(me_name.to_string());
                }
            }
            None => m.reactions.push(ReactionView { emoji: emoji.to_string(), count: 1, me: true, names: vec![me_name.to_string()] }),
        }
        Some(before)
    }

    pub fn restore_reactions(&mut self, id: &str, reactions: Vec<ReactionView>) {
        if let Some(m) = self.find_mut(id) {
            m.reactions = reactions;
        }
    }

    /// Shows an edit at once. Returns the text before, to put back if the engine refuses.
    pub fn apply_edit(&mut self, id: &str, text: &str) -> Option<(String, bool)> {
        let m = self.find_mut(id)?;
        let before = (std::mem::replace(&mut m.text, text.to_string()), m.edited);
        m.edited = true;
        Some(before)
    }

    pub fn restore_edit(&mut self, id: &str, (text, edited): (String, bool)) {
        if let Some(m) = self.find_mut(id) {
            m.text = text;
            m.edited = edited;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use dissent_ui_model::history::MSG_LIMIT;

    fn item(id: &str, ms: u64) -> Item {
        let mut m = Item::sending(0, "a", format!("text {id}"), ms, None);
        m.id = id.to_string();
        m.local = None;
        m.pending = false;
        m.delivery.clear();
        m
    }

    fn page(range: std::ops::Range<usize>) -> Vec<Item> {
        range.map(|i| item(&format!("m{i:05}"), i as u64 * 1000)).collect()
    }

    fn handle() -> iced::task::Handle {
        iced::Task::<()>::none().abortable().1
    }

    fn land(t: &mut Timeline, p: Vec<Item>) -> bool {
        let g = t.newest.begin(handle());
        t.land_newest(g, p, true)
    }

    fn older(t: &mut Timeline, p: Vec<Item>) {
        let g = t.older.insert(Query::default()).begin(handle());
        t.land_older(g, p);
    }

    #[test]
    fn an_older_page_goes_above_and_keeps_the_messages_on_screen_in_order() {
        let mut t = Timeline::new(None);
        land(&mut t, page(300..500));
        assert!(!t.history_start && t.wants_older());
        let anchor = t.oldest_id().unwrap().to_string();
        older(&mut t, page(100..300));
        // The message that was at the top is still there, just below the new page: the view keeps it in place
        // because the list is anchored to its bottom and nothing below it moved.
        assert_eq!(t.items[200].id, anchor);
        assert_eq!(t.items.len(), 400);
        older(&mut t, page(0..100));
        assert!(t.history_start, "a short page reaches the start");
        assert!(!t.wants_older());
        assert_eq!(t.items.first().unwrap().id, "m00000");
    }

    #[test]
    fn a_live_reload_keeps_the_scroll_back() {
        let mut t = Timeline::new(None);
        land(&mut t, page(300..500));
        older(&mut t, page(100..300));
        let arrived = land(&mut t, page(301..501));
        assert!(arrived, "a new message arrived");
        assert_eq!(t.items.len(), 401, "the history above the newest page is kept");
        assert_eq!(t.items.last().unwrap().id, "m00500");
        assert!(!land(&mut t, page(301..501)), "the same page again brings nothing new");
    }

    #[test]
    fn paging_stops_at_the_history_cap() {
        let mut t = Timeline::new(None);
        land(&mut t, page(10_000..10_000 + MSG_LIMIT));
        let mut end = 10_000;
        while t.wants_older() {
            older(&mut t, page(end - MSG_LIMIT..end));
            end -= MSG_LIMIT;
        }
        assert!(t.capped && t.items.len() <= HISTORY_CAP + MSG_LIMIT);
        assert!(t.items.len() >= HISTORY_CAP);
    }

    #[test]
    fn an_overtaken_page_does_not_land() {
        let mut t = Timeline::new(None);
        let g1 = t.newest.begin(handle());
        let g2 = t.newest.begin(handle());
        assert!(!t.land_newest(g1, page(0..5), true));
        assert!(t.items.is_empty());
        assert!(t.land_newest(g2, page(0..3), true));
        assert_eq!(t.items.len(), 3);
    }

    #[test]
    fn the_new_messages_line_goes_above_the_first_unseen_channel_message() {
        let mut t = Timeline::new(Some(2_500));
        land(&mut t, page(0..5));
        assert_eq!(t.new_from.as_deref(), Some("m00003"));
        let mut dm = Timeline::new(Some(2_500));
        let g = dm.newest.begin(handle());
        dm.land_newest(g, page(0..5), false);
        assert_eq!(dm.new_from, None, "conversations carry no divider");
    }

    #[test]
    fn a_failed_send_rolls_back_and_a_listed_one_stops_showing_as_ours() {
        let mut t = Timeline::new(None);
        land(&mut t, page(0..2));
        t.push_sending(1, "me", "hello".into(), 9_000, None);
        t.push_sending(2, "me", "oops".into(), 9_001, None);
        assert_eq!(t.sending.len(), 2);
        let back = t.rollback(2).expect("the failed send comes back");
        assert_eq!(back.text, "oops");
        assert_eq!(t.sending.len(), 1);
        assert!(t.rollback(2).is_none(), "rolled back once");
        t.sent(1, "m00002".into());
        assert_eq!(t.sending.len(), 1, "still shown until a read lists it");
        land(&mut t, page(0..3));
        assert!(t.sending.is_empty(), "the engine lists it now");
    }

    fn mine(id: &str, text: &str, ms: u64) -> Item {
        let mut m = item(id, ms);
        m.author = "me".into();
        m.text = text.into();
        m
    }

    #[test]
    fn a_send_listed_before_the_engine_names_it_shows_once() {
        let mut t = Timeline::new(None);
        land(&mut t, page(0..2));
        t.push_sending(1, "me", "tamem".into(), 9_000, None);
        t.push_sending(2, "me", "tamem".into(), 9_100, None);
        // The engine lists the first while its send is still on its way.
        let mut p = page(0..2);
        p.push(mine("m00002", "tamem", 9_010));
        land(&mut t, p.clone());
        let rows: Vec<&str> = t.items.iter().chain(&t.sending).map(|m| m.text.as_str()).filter(|x| *x == "tamem").collect();
        assert_eq!(rows.len(), 2, "one listed row and the second send, not three");
        assert_eq!(t.sending.len(), 1, "the second send still shows as on its way");
        // The name the engine then gives the first changes nothing; the second lands the same way.
        t.sent(1, "m00002".into());
        p.push(mine("m00003", "tamem", 9_120));
        land(&mut t, p);
        assert!(t.sending.is_empty(), "each send matched one listed row");
        assert_eq!(t.items.iter().filter(|m| m.text == "tamem").count(), 2);
    }

    #[test]
    fn an_older_message_with_the_same_text_does_not_take_a_sends_place() {
        let mut t = Timeline::new(None);
        let mut p = page(0..2);
        p.push(mine("m00002", "ok", 1_000));
        land(&mut t, p.clone());
        t.push_sending(1, "me", "ok".into(), 9_000, None);
        land(&mut t, p.clone());
        assert_eq!(t.sending.len(), 1, "already listed before the send: not its row");
        p.push(mine("m00003", "ok", 600_000));
        p.push(item("m00004", 9_001));
        land(&mut t, p);
        assert_eq!(t.sending.len(), 1, "too late to be it, or someone else's");
    }

    #[test]
    fn a_reaction_toggles_at_once_and_rolls_back() {
        let mut t = Timeline::new(None);
        land(&mut t, page(0..1));
        let before = t.toggle_reaction("m00000", "👍", "Me").unwrap();
        assert_eq!((t.items[0].reactions[0].count, t.items[0].reactions[0].me), (1, true));
        t.restore_reactions("m00000", before);
        assert!(t.items[0].reactions.is_empty());
        t.toggle_reaction("m00000", "👍", "Me");
        t.toggle_reaction("m00000", "👍", "Me");
        assert!(t.items[0].reactions.is_empty(), "the same reaction twice takes it back");
    }

    #[test]
    fn a_send_on_its_way_shows_its_files_preparing_and_a_sent_file_its_upload() {
        let mut t = Timeline::new(None);
        t.push_sending(1, "me", "Sending 1 files…".into(), 9_000, None);
        let mut file = attachment("local-1-0", "preparing");
        file.local_path = Some("C:/pics/a.png".into());
        t.stage_sending_files(1, vec![file]);
        assert!(t.preparing("C:/pics/a.png", 0.4));
        assert!(!t.preparing("C:/pics/other.png", 0.9), "another file's report moves nothing");
        assert!(t.preparing("C:/pics/a.png", 0.2), "a late report never moves it back");
        assert_eq!(t.sending[0].attachments[0].progress, 0.4);
        let mut m = item("m", 0);
        m.attachments.push(attachment("a", "downloaded"));
        land(&mut t, vec![m]);
        let up = dissent_core::UploadView { sending_to: 1, progress: 0.5, rate_bps: 1000, delivered: 0 };
        assert!(t.upload("a", &up));
        assert_eq!(t.items[0].attachments[0].upload.as_ref(), Some(&up));
        assert!(!t.upload("nope", &up));
    }

    #[test]
    fn progress_moves_in_place_but_never_undoes_a_finished_file() {
        let mut t = Timeline::new(None);
        let mut m = item("m", 0);
        m.attachments.push(attachment("a", "available"));
        m.attachments.push(attachment("b", "downloaded"));
        land(&mut t, vec![m]);
        assert!(t.progress("m", "a", 0.5));
        assert_eq!((t.items[0].attachments[0].state.as_str(), t.items[0].attachments[0].progress), ("downloading", 0.5));
        assert!(t.shows_moving_file());
        assert!(!t.progress("m", "b", 0.1));
        assert_eq!(t.items[0].attachments[1].state, "downloaded");
    }

    pub(crate) fn attachment(id: &str, state: &str) -> dissent_core::AttachmentView {
        dissent_core::AttachmentView {
            id: id.into(),
            name: format!("{id}.png"),
            size: 1000,
            mime: "image/png".into(),
            state: state.into(),
            progress: 0.0,
            local_path: None,
            error: None,
            needed: true,
            seed: false,
            danger: None,
            over_limit: None,
            thumb: None,
            transfer_id: None,
            sources: Vec::new(),
            pieces: None,
            upload: None,
        }
    }
}
