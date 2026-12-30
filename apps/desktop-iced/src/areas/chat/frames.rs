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

struct Frames {
    renderer: iced::Renderer,
    cache: user_interface::Cache,
    size: Size,
    kit: Kit,
}

impl Frames {
    fn new() -> Self {
        let renderer = iced::futures::executor::block_on(iced::Renderer::new(crate::ui::fonts::SANS, iced::Pixels(16.0), None)).expect("headless renderer");
        Self { renderer, cache: user_interface::Cache::default(), size: Size::new(1000.0, 800.0), kit: Kit::default() }
    }

    /// One frame: build on the last frame's tree, feed `events`, draw. Returns the list's scroll messages.
    fn frame(&mut self, state: &State, events: &[Event]) -> Vec<Msg> {
        let element = super::view::timeline_for_tests(state, &self.kit);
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
