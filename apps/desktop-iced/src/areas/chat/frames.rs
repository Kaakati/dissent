//! Frame-by-frame checks of the message list: one `UserInterface` kept across frames, as the running app keeps it, so
//! every frame diffs the widget tree of the frame before (the headless `Simulator` builds a fresh tree each time and
//! never diffs). No engine: pages land in the timeline as `Msg::Older` and `Msg::Newest` would land them.

use dissent_core::{AttachmentView, ReactionView, ReplyPreview};
use dissent_ui_model::history::MSG_LIMIT;
use iced::advanced::renderer::Headless;
use iced::{mouse, Event, Point, Size};
use iced_runtime::user_interface::{self, UserInterface};

use super::item::Item;
use super::target::Target;
use super::timeline::Timeline;
use super::{Msg, State};
use crate::store::query::Query;
use crate::ui::Kit;

const DAY: u64 = 86_400_000;

fn handle() -> iced::task::Handle {
    iced::Task::<()>::none().abortable().1
}

fn attachment(id: &str, name: &str, mime: &str) -> AttachmentView {
    AttachmentView {
        id: id.into(),
        name: name.into(),
        size: 120_000,
        mime: mime.into(),
        state: "available".into(),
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

/// Message `i` of a long, varied history: three authors in runs, a day break every 37 messages, replies, reactions,
/// edits, deletions, files (one, several, four pictures), code, spoilers and long lines.
fn message(i: usize) -> Item {
    let authors = ["aaaa1111", "bbbb2222", "cccc3333"];
    let author = authors[(i / 3) % 3];
    let base = 1_700_000_000_000u64;
    let ms = base + (i as u64 / 37) * DAY + (i as u64 % 37) * 60_000;
    let text = match i % 9 {
        0 => format!("message {i}"),
        1 => format!("**bold** and _italic_ {i} with a link https://example.org/{i}"),
        2 => format!("```rust\nfn main() {{ println!(\"{i}\"); }}\n```"),
        3 => format!("a spoiler ||hidden {i}|| here"),
        4 => "word ".repeat(80),
        5 => String::new(),
        6 => format!("> quoted {i}\nreply text"),
        7 => format!("مرحبا {i} 👋"),
        _ => format!("line one {i}\nline two\nline three"),
    };
    let mut m = Item::sending(0, author, text, ms, None);
    m.id = format!("m{i:06}");
    m.author_name = format!("Person {}", &author[..4]);
    m.local = None;
    m.pending = false;
    m.delivery.clear();
    if i.is_multiple_of(11) {
        m.reply_to = Some(ReplyPreview { id: format!("m{:06}", i.saturating_sub(3)), author: authors[0].into(), author_name: "Person aaaa".into(), text: Some("earlier".into()), locked: false });
    }
    if i.is_multiple_of(7) {
        m.reactions.push(ReactionView { emoji: "👍".into(), count: 2, me: i.is_multiple_of(14), names: vec!["Person aaaa".into()] });
    }
    m.edited = i.is_multiple_of(13);
    m.deleted = i.is_multiple_of(29);
    match i % 10 {
        5 => m.attachments.push(attachment(&format!("a{i}"), "notes.pdf", "application/pdf")),
        6 => m.attachments = (0..4).map(|k| attachment(&format!("p{i}-{k}"), "pic.png", "image/png")).collect(),
        8 => m.attachments = (0..3).map(|k| attachment(&format!("f{i}-{k}"), "file.zip", "application/zip")).collect(),
        _ => {}
    }
    m
}

fn page(range: std::ops::Range<usize>) -> Vec<Item> {
    range.map(message).collect()
}

fn channel() -> Target {
    Target::Channel { community: "c".into(), channel: "general".into() }
}

/// A state with `channel()` open and its newest page landed.
fn opened(newest: Vec<Item>) -> State {
    let mut s = State { open: Some(channel()), ..State::default() };
    let tl = s.timelines.touch(channel(), Timeline::default);
    let g = tl.newest.begin(handle());
    tl.land_newest(g, newest, true);
    s
}

fn land_older(s: &mut State, p: Vec<Item>) {
    let tl = s.timeline_mut().expect("open");
    let g = tl.older.insert(Query::default()).begin(handle());
    tl.land_older(g, p);
}

fn land_newest(s: &mut State, p: Vec<Item>) {
    let tl = s.timeline_mut().expect("open");
    let g = tl.newest.begin(handle());
    tl.land_newest(g, p, true);
}

/// The list in the app's overlay host, as the app draws it, with a dialog over it when `dialog`.
fn hosted<'a>(state: &'a State, kit: &'a Kit, dialog: bool, pane: bool) -> iced::Element<'a, Msg> {
    let layers = if dialog { vec![crate::ui::organisms::Layer::new(crate::ui::atoms::label("A dialog", crate::ui::atoms::Scale::Body), Some(Msg::Dismiss))] } else { Vec::new() };
    let base = if pane { super::view::pane(state, kit, super::Chrome::default()) } else { super::view::timeline_for_tests(state, kit) };
    crate::ui::templates::host(base, layers)
}

struct Frames {
    renderer: iced::Renderer,
    cache: user_interface::Cache,
    size: Size,
    kit: Kit,
    /// A dialog over the list, as the app's overlay host draws one.
    dialog: bool,
    /// The whole pane (header, list, composer), not the list alone.
    pane: bool,
}

impl Frames {
    fn new() -> Self {
        let renderer = iced::futures::executor::block_on(iced::Renderer::new(crate::ui::fonts::SANS, iced::Pixels(16.0), None)).expect("headless renderer");
        Self { renderer, cache: user_interface::Cache::default(), size: Size::new(1000.0, 800.0), kit: Kit::default(), dialog: false, pane: false }
    }

    /// One frame: build on the last frame's tree, feed `events`, draw. Returns the list's scroll messages.
    fn frame(&mut self, state: &State, events: &[Event]) -> Vec<Msg> {
        let element = hosted(state, &self.kit, self.dialog, self.pane);
        let cache = std::mem::take(&mut self.cache);
        let mut ui = UserInterface::build(element, self.size, cache, &mut self.renderer);
        let cursor = mouse::Cursor::Available(Point::new(500.0, 400.0));
        let mut out = Vec::new();
        let mut all = vec![Event::Mouse(mouse::Event::CursorMoved { position: cursor.position().unwrap_or_default() })];
        all.extend_from_slice(events);
        let _ = ui.update(&all, cursor, &mut self.renderer, &mut iced::advanced::clipboard::Null, &mut out);
        ui.draw(&mut self.renderer, &self.kit.theme, &iced::advanced::renderer::Style::default(), cursor);
        self.cache = ui.into_cache();
        out
    }
}

fn wheel(lines: f32) -> Event {
    Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: 0.0, y: lines } })
}

/// Scrolling up through history pages older messages in above the ones on screen, a live reload lands below, and
/// scrolling back down: every frame diffs the frame before. A list whose rows are keyed lined old widget state up
/// with rows of another kind (a day divider's state under a message row) and panicked.
#[test]
fn scrolling_up_through_paged_history_and_back_renders_every_frame() {
    let total = 1450;
    let mut state = opened(page(total - MSG_LIMIT..total));
    let mut frames = Frames::new();
    frames.frame(&state, &[]);
    let mut oldest = total - MSG_LIMIT;
    let mut rounds = 0u32;
    while oldest > 0 && rounds < 40 {
        rounds += 1;
        let msgs = frames.frame(&state, &[wheel(40.0)]);
        let near_top = msgs.iter().any(|m| matches!(m, Msg::Scrolled(v) if v.absolute_offset_reversed().y < super::OLDER_AT_PX));
        if near_top || rounds.is_multiple_of(3) {
            let from = oldest.saturating_sub(MSG_LIMIT);
            land_older(&mut state, page(from..oldest));
            oldest = from;
            frames.frame(&state, &[]);
        }
        if rounds.is_multiple_of(4) {
            // A live reload of the newest page with one more message.
            let shown = state.timeline().expect("open").items.len();
            let newest = state.timeline().expect("open").items.last().map_or(0, |m| m.id[1..].parse::<usize>().unwrap()) + 1;
            land_newest(&mut state, page(newest + 1 - MSG_LIMIT..newest + 1));
            assert_eq!(state.timeline().expect("open").items.len(), shown + 1);
            frames.frame(&state, &[]);
        }
    }
    assert!(state.timeline().expect("open").history_start, "paged back to the first message");
    for _ in 0..60 {
        frames.frame(&state, &[wheel(-40.0)]);
    }
}

impl Frames {
    /// Runs the widget operations in `task` on a tree built from `state`, as the runtime runs them right after the
    /// update that returned the task.
    fn run(&mut self, state: &State, task: iced::Task<Msg>) {
        use iced::futures::StreamExt;
        use iced::advanced::widget::operation::Outcome;
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { return };
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        while let std::task::Poll::Ready(Some(action)) = stream.poll_next_unpin(&mut cx) {
            let iced_runtime::Action::Widget(mut op) = action else { continue };
            loop {
                self.operate(state, op.as_mut());
                match op.finish() {
                    Outcome::Chain(next) => op = next,
                    _ => break,
                }
            }
        }
    }

    fn operate(&mut self, state: &State, op: &mut dyn iced::advanced::widget::Operation) {
        let element = hosted(state, &self.kit, self.dialog, self.pane);
        let cache = std::mem::take(&mut self.cache);
        let mut ui = UserInterface::build(element, self.size, cache, &mut self.renderer);
        ui.operate(&self.renderer, op);
        self.cache = ui.into_cache();
    }

    /// How far the drawn list is from the bottom of its rows, in pixels; `None` while no list is drawn.
    fn above_newest(&mut self, state: &State) -> Option<f32> {
        self.list(state).map(|l| (l.content.height - l.bounds.height).max(0.0) - l.translation.y)
    }

    /// The drawn list: its bounds, its rows' bounds and how far they are scrolled.
    fn list(&mut self, state: &State) -> Option<ListLayout> {
        use iced::advanced::widget::{operation::Scrollable, Id, Operation};
        use iced::{Rectangle, Vector};
        struct Probe(Id, Option<ListLayout>);
        impl Operation for Probe {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn scrollable(&mut self, id: Option<&Id>, bounds: Rectangle, content: Rectangle, translation: Vector, _: &mut dyn Scrollable) {
                if id == Some(&self.0) {
                    self.1 = Some(ListLayout { bounds, content, translation });
                }
            }
        }
        let mut probe = Probe(state.list.clone(), None);
        self.operate(state, &mut probe);
        probe.1
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ListLayout {
    bounds: iced::Rectangle,
    content: iced::Rectangle,
    translation: iced::Vector,
}

fn dm() -> Target {
    Target::Dm { peer: "peer".into() }
}

/// `target` opened as `switch` opens it, without the engine: its timeline is touched and the list told to go to the
/// newest message. Its pages land later, as the engine's reads finish.
fn switch_to(state: &mut State, frames: &mut Frames, target: Target) {
    state.open = Some(target.clone());
    state.at_bottom = true;
    state.timelines.touch(target, Timeline::default);
    let task = state.to_newest();
    frames.run(state, task);
}

fn at_newest(frames: &mut Frames, state: &State, what: &str) {
    let off = frames.above_newest(state).unwrap_or_else(|| panic!("{what}: the list is drawn"));
    assert!(off.abs() < 1.0, "{what}: the list shows its newest message, but is {off} px above it");
}

fn scroll_up(frames: &mut Frames, state: &State) -> f32 {
    for _ in 0..8 {
        frames.frame(state, &[wheel(10.0)]);
    }
    frames.above_newest(state).expect("the list is drawn")
}

/// The first chat opens on its newest message, a page landing above it in a later frame or not, and with an unread
/// divider: the list is anchored at the bottom. Setting the scrollbar's look after the anchor dropped the anchor, and
/// every chat opened on its oldest loaded message.
#[test]
fn a_chat_opens_on_its_newest_message() {
    let mut state = opened(page(1000..1000 + MSG_LIMIT));
    state.timeline_mut().expect("open").new_from = Some(format!("m{:06}", 1000 + MSG_LIMIT - 20));
    let mut frames = Frames::new();
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "first frame");
    land_older(&mut state, page(1000 - MSG_LIMIT..1000));
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "an older page landed");
}

/// Scrolled up in one chat, then another opens: its pages land after the switch (the newest, then a newer one with a
/// message that came in) and it shows its newest message throughout. Back in the first chat, still loaded, the list
/// goes to its newest message too.
#[test]
fn switching_chats_after_scrolling_up_lands_on_the_newest_message() {
    let mut state = opened(page(1000..1000 + MSG_LIMIT));
    let mut frames = Frames::new();
    frames.frame(&state, &[]);
    land_older(&mut state, page(1000 - MSG_LIMIT..1000));
    frames.frame(&state, &[]);
    let up = scroll_up(&mut frames, &state);
    assert!(up > 1000.0, "scrolled well up: {up} px");

    switch_to(&mut state, &mut frames, dm());
    frames.frame(&state, &[]);
    assert_eq!(frames.above_newest(&state), None, "the DM's list waits for its first page");
    land_newest(&mut state, page(0..MSG_LIMIT));
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "the DM's first page");
    land_newest(&mut state, page(1..MSG_LIMIT + 1));
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "a message came in while at the bottom");

    scroll_up(&mut frames, &state);
    switch_to(&mut state, &mut frames, channel());
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "back in the channel");
}

/// Scrolled up, a message that comes in leaves the view where it was; only at the bottom does the list follow it.
#[test]
fn a_new_message_moves_the_view_only_from_the_bottom() {
    let mut state = opened(page(1000..1000 + MSG_LIMIT));
    let mut frames = Frames::new();
    frames.frame(&state, &[]);
    let up = scroll_up(&mut frames, &state);
    land_newest(&mut state, page(1001..1001 + MSG_LIMIT));
    frames.frame(&state, &[]);
    let after = frames.above_newest(&state).expect("drawn");
    assert!(after > up, "the new message lands below the view, which keeps its place: {up} then {after} px");
}

/// Rows that grow after the list opened (the last ones especially, as pictures, previews and edits land) and a first
/// open while the window has no height yet: the list still ends on its newest message.
#[test]
fn late_growing_rows_and_an_unsized_window_keep_the_newest_message_in_view() {
    let mut state = opened(page(1000..1000 + MSG_LIMIT));
    let mut frames = Frames::new();
    let full = frames.size;
    frames.size = Size::new(full.width, 0.0);
    let task = state.to_newest();
    frames.run(&state, task);
    frames.frame(&state, &[]);
    frames.size = full;
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "the window got its size");

    for round in 1..=3 {
        let mut grown = page(1000..1000 + MSG_LIMIT);
        for m in grown.iter_mut().rev().take(5) {
            m.text = format!("{}\n{}", m.text, "a taller row\n".repeat(6 * round));
        }
        land_newest(&mut state, grown);
        assert!(state.timeline().expect("open").items.last().is_some_and(|m| m.text.matches("taller").count() == 6 * round), "the grown rows landed");
        let msgs = frames.frame(&state, &[]);
        for m in msgs {
            if let Msg::Scrolled(v) = m {
                assert!(v.absolute_offset().y < 8.0, "round {round}: the scroll report still reads as at the bottom");
            }
        }
        at_newest(&mut frames, &state, &format!("round {round}: the last rows grew"));
    }
}

/// A dialog opening and closing over a scrolled-up chat leaves the list where it was, and the list goes to its newest
/// message when told to under a dialog: the app stays in the same place of the widget tree, and the dialog's inert
/// backdrop turns away focus, not scrolling.
#[test]
fn a_dialog_over_the_chat_keeps_its_scroll_and_lets_it_scroll() {
    let mut state = opened(page(1000..1000 + MSG_LIMIT));
    let mut frames = Frames::new();
    frames.frame(&state, &[]);
    land_older(&mut state, page(1000 - MSG_LIMIT..1000));
    frames.frame(&state, &[]);
    let up = scroll_up(&mut frames, &state);
    assert!(up > 1000.0, "scrolled well up: {up} px");

    frames.dialog = true;
    frames.frame(&state, &[]);
    assert_eq!(frames.above_newest(&state), Some(up), "a dialog opening keeps the list's place");
    frames.frame(&state, &[wheel(10.0)]);
    assert_eq!(frames.above_newest(&state), Some(up), "the wheel does not reach the list under a dialog");
    frames.dialog = false;
    frames.frame(&state, &[]);
    assert_eq!(frames.above_newest(&state), Some(up), "the dialog closing keeps it too");

    frames.dialog = true;
    frames.frame(&state, &[]);
    let task = state.to_newest();
    frames.run(&state, task);
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "told to go to the newest message under a dialog");
    frames.dialog = false;
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "after the dialog closed");
}


/// A send the engine lists before it names it turns from on-its-way into the listed message in place: one row
/// throughout, gray until it is sent and then in the normal ink, with no "sending" line, the list as tall as before
/// and still on its newest message.
#[test]
fn a_send_turns_into_its_listed_message_in_place() {
    let total = 1000 + MSG_LIMIT;
    let mut state = opened(page(1000..total));
    let mut frames = Frames::new();
    frames.frame(&state, &[]);
    let last = state.timeline().expect("open").items.last().cloned().expect("a message");
    let ms = last.ms + 1_000;
    state.timeline_mut().expect("open").push_sending(1, &last.author, "tamem".into(), ms, None);
    assert!(state.timeline().expect("open").sending.iter().all(super::view::faint), "on its way: gray");
    frames.frame(&state, &[]);
    let pending = frames.list(&state).expect("drawn");
    at_newest(&mut frames, &state, "the send shows");

    let mut listed = Item::sending(0, &last.author, "tamem".into(), ms + 5, None);
    listed.id = format!("m{total:06}");
    listed.local = None;
    listed.author_name = last.author_name.clone();
    let mut p = page(1001..total);
    p.push(listed);
    land_newest(&mut state, p);
    let tl = state.timeline().expect("open");
    assert_eq!(tl.items.iter().chain(&tl.sending).filter(|m| m.text == "tamem").count(), 1, "one row for the send");
    assert!(tl.items.last().is_some_and(super::view::faint), "listed while still on its way: still gray");
    frames.frame(&state, &[]);
    let after = frames.list(&state).expect("drawn");
    assert_eq!(after.content.height, pending.content.height, "the listed message takes the send's place, no taller");
    at_newest(&mut frames, &state, "the send was listed");

    // Sent: the next read lists it delivered, and its text turns to the normal ink in the same row.
    let mut sent = state.timeline().expect("open").items.last().cloned().expect("listed");
    sent.pending = false;
    sent.delivery = "sent".into();
    let mut p = page(1001..total);
    p.push(sent);
    land_newest(&mut state, p);
    assert!(state.timeline().expect("open").items.last().is_some_and(|m| m.text == "tamem" && !super::view::faint(m)), "sent: normal ink");
    frames.frame(&state, &[]);
    assert_eq!(frames.list(&state).expect("drawn").content.height, pending.content.height, "the same row, no taller");
    at_newest(&mut frames, &state, "the send was sent");
}

/// Sending while the "New messages" divider shows (issue #1): the divider goes and the send's row comes in the same
/// frame. 0.1.43's keyed list lined the divider's stateless tree up with a message row here and aborted on macOS.
#[test]
fn a_send_under_the_unread_divider_renders_every_frame() {
    let total = 1000 + MSG_LIMIT;
    let mut state = opened(page(1000..total));
    state.timeline_mut().expect("open").new_from = Some(format!("m{:06}", total - 3));
    let mut frames = Frames::new();
    frames.frame(&state, &[]);
    assert!(shows(&mut frames, &state, "New messages"), "the unread divider shows");

    let last = state.timeline().expect("open").items.last().cloned().expect("a message");
    let tl = state.timeline_mut().expect("open");
    tl.new_from = None;
    tl.push_sending(1, &last.author, "hi".into(), last.ms + 1_000, None);
    frames.frame(&state, &[]);
    assert!(!shows(&mut frames, &state, "New messages"), "the divider went with the send");
    at_newest(&mut frames, &state, "the send shows");

    let mut listed = Item::sending(0, &last.author, "hi".into(), last.ms + 1_005, None);
    listed.id = format!("m{total:06}");
    listed.local = None;
    let mut p = page(1001..total);
    p.push(listed);
    land_newest(&mut state, p);
    frames.frame(&state, &[]);
    at_newest(&mut frames, &state, "the send was listed");
}

/// Whether `text` is drawn anywhere, overlays included.
fn shows(frames: &mut Frames, state: &State, text: &str) -> bool {
    use iced::advanced::widget::{Id, Operation};
    struct Find<'t>(&'t str, bool);
    impl Operation for Find<'_> {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&Id>, _: iced::Rectangle, text: &str) {
            self.1 |= text == self.0;
        }
    }
    let mut find = Find(text, false);
    frames.operate(state, &mut find);
    find.1
}

/// The emoji pickers float over the messages: opening the composer's or a message's leaves the list's rows exactly
/// where they were (no row pushed down, the list no shorter), and the picker shows.
#[test]
fn the_emoji_pickers_open_over_the_list_without_moving_it() {
    // An emoji of the picker's that no message here shows (they react with 👍 and wave with 👋).
    let first_emoji = dissent_ui_model::emoji::EMOJI.iter().map(|(e, _)| *e).find(|e| !matches!(*e, "👍" | "👋")).expect("an emoji");
    let mut state = opened(page(1000..1000 + MSG_LIMIT));
    let mut frames = Frames::new();
    frames.pane = true;
    frames.frame(&state, &[]);
    frames.frame(&state, &[]);
    let before = frames.list(&state).expect("drawn");
    assert!(!shows(&mut frames, &state, first_emoji), "no picker yet");

    state.composer_picker = true;
    frames.frame(&state, &[]);
    assert!(shows(&mut frames, &state, first_emoji), "the composer's picker shows");
    assert_eq!(frames.list(&state), Some(before), "the composer's picker leaves the list as it was");
    state.composer_picker = false;
    frames.frame(&state, &[]);

    // A message's picker, opened from its toolbar: the newest row, so a picker in the list would push nothing below
    // it but grow the rows; and one further up, which would push the rows under it down.
    let ids: Vec<String> = state.timeline().expect("open").items.iter().rev().take(5).map(|m| m.id.clone()).collect();
    for id in [&ids[0], &ids[4]] {
        state.hovered = Some(id.clone());
        frames.frame(&state, &[]);
        let hovered = frames.list(&state).expect("drawn");
        state.picker = Some(id.clone());
        frames.frame(&state, &[]);
        assert!(shows(&mut frames, &state, first_emoji), "{id}: the reaction picker shows");
        assert_eq!(frames.list(&state), Some(hovered), "{id}: the reaction picker leaves the rows where they were");
        // The pointer moving on keeps the picker and its toolbar.
        state.hovered = None;
        frames.frame(&state, &[]);
        assert!(shows(&mut frames, &state, first_emoji), "{id}: the picker stays while open");
        state.picker = None;
        frames.frame(&state, &[]);
    }
}
