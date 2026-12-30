//! Opening a conversation lands on its newest message: the real app on a loopback engine, drawn frame after frame in
//! one `UserInterface` as the window keeps it, with every task run the way the runtime runs it (widget operations on
//! the tree built after the update, futures later). Networked: run only through
//! `scripts/fwtest.sh dissent-desktop-iced lib --ignored chat::opening`.

use std::collections::VecDeque;
use std::time::Duration;

use dissent_core::{Engine, EngineEvent};
use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::{Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation};
use iced::futures::stream::{BoxStream, SelectAll};
use iced::futures::StreamExt;
use iced::{mouse, Event, Point, Rectangle, Size, Vector};
use iced_runtime::user_interface::{self, UserInterface};
use iced_runtime::Action;
use tokio::sync::broadcast;

use crate::app::{App, Message};
use crate::bridge::Bridge;
use crate::store::Route;
use crate::testing;

/// The main window, headless: the widget tree of the last frame, and the tasks still running.
struct Window {
    renderer: iced::Renderer,
    cache: user_interface::Cache,
    size: Size,
    running: SelectAll<BoxStream<'static, Action<Message>>>,
    /// Messages the last frame or task produced, for the next update.
    queue: VecDeque<Message>,
}

impl Window {
    fn new() -> Self {
        let renderer = iced::futures::executor::block_on(iced::Renderer::new(crate::ui::fonts::SANS, iced::Pixels(16.0), None)).expect("headless renderer");
        Self { renderer, cache: user_interface::Cache::default(), size: Size::new(1280.0, 800.0), running: SelectAll::new(), queue: VecDeque::new() }
    }

    fn build<'a>(&mut self, app: &'a App) -> UserInterface<'a, Message, iced::Theme, iced::Renderer> {
        let cache = std::mem::take(&mut self.cache);
        UserInterface::build(app.view(app.main_window), self.size, cache, &mut self.renderer)
    }

    /// One frame: the pointer at `at`, `events`, a redraw. Its messages wait in the queue.
    fn frame(&mut self, app: &App, at: Point, events: &[Event]) {
        let mut ui = self.build(app);
        let cursor = mouse::Cursor::Available(at);
        let mut all = vec![Event::Mouse(mouse::Event::CursorMoved { position: at })];
        all.extend_from_slice(events);
        all.push(Event::Window(iced::window::Event::RedrawRequested(std::time::Instant::now())));
        let mut out = Vec::new();
        let _ = ui.update(&all, cursor, &mut self.renderer, &mut iced::advanced::clipboard::Null, &mut out);
        ui.draw(&mut self.renderer, &app.theme(app.main_window), &iced::advanced::renderer::Style::default(), cursor);
        self.cache = ui.into_cache();
        self.queue.extend(out);
    }

    fn operate(&mut self, app: &App, mut op: Box<dyn Operation>) {
        loop {
            let mut ui = self.build(app);
            ui.operate(&self.renderer, op.as_mut());
            self.cache = ui.into_cache();
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => return,
            }
        }
    }

    fn action(&mut self, app: &App, action: Action<Message>) {
        match action {
            Action::Output(m) => self.queue.push_back(m),
            Action::Widget(op) => self.operate(app, op),
            _ => {}
        }
    }

    /// `app.update(m)`, then what the runtime does with the task: the actions ready now run on the new tree, the
    /// rest runs on.
    fn update(&mut self, app: &mut App, m: Message) {
        let task = app.update(m);
        let Some(mut stream) = iced_runtime::task::into_stream(task) else { return };
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            match stream.poll_next_unpin(&mut cx) {
                std::task::Poll::Ready(Some(a)) => self.action(app, a),
                std::task::Poll::Ready(None) => return,
                std::task::Poll::Pending => {
                    self.running.push(stream);
                    return;
                }
            }
        }
    }

    /// Runs the app until it goes quiet: queued messages, a frame after each round, engine events, finished tasks.
    async fn settle(&mut self, app: &mut App, rx: &mut broadcast::Receiver<EngineEvent>, at: Point) {
        let mut quiet = 0;
        while quiet < 3 {
            let mut busy = false;
            while let Some(m) = self.queue.pop_front() {
                busy = true;
                self.update(app, m);
            }
            loop {
                match rx.try_recv() {
                    Ok(event) => {
                        busy = true;
                        self.update(app, Message::Bridge(Bridge::Event(Box::new(event))));
                    }
                    Err(broadcast::error::TryRecvError::Lagged(_)) => {
                        busy = true;
                        self.update(app, Message::Bridge(Bridge::Lagged));
                    }
                    Err(_) => break,
                }
            }
            self.frame(app, at, &[]);
            busy |= !self.queue.is_empty();
            if !self.running.is_empty() {
                if let Ok(Some(a)) = tokio::time::timeout(Duration::from_millis(150), self.running.next()).await {
                    busy = true;
                    self.action(app, a);
                }
            } else if !busy {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            quiet = if busy { 0 } else { quiet + 1 };
        }
    }

    /// Clicks the first text that reads `label`, the pointer moving there first, as a user's click would.
    async fn click(&mut self, app: &mut App, rx: &mut broadcast::Receiver<EngineEvent>, label: &str) {
        struct Find<'l>(&'l str, Option<Rectangle>);
        impl Operation for Find<'_> {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
                if self.1.is_none() && text == self.0 {
                    self.1 = Some(bounds);
                }
            }
        }
        let mut find = Find(label, None);
        let mut ui = self.build(app);
        ui.operate(&self.renderer, &mut find);
        self.cache = ui.into_cache();
        let at = find.1.unwrap_or_else(|| panic!("no {label:?} on screen")).center();
        self.frame(app, at, &[]);
        self.frame(app, at, &[Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
        self.frame(app, at, &[Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
        self.settle(app, rx, at).await;
    }

    /// The chat's message list as drawn: how far its view is from the bottom of its content, in pixels.
    fn list_from_bottom(&mut self, app: &App) -> Option<f32> {
        struct Probe(Id, Option<f32>);
        impl Operation for Probe {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn scrollable(&mut self, id: Option<&Id>, bounds: Rectangle, content: Rectangle, t: Vector, _s: &mut dyn Scrollable) {
                if id == Some(&self.0) {
                    self.1 = Some((content.height - bounds.height).max(0.0) - t.y);
                }
            }
        }
        let mut probe = Probe(app.chat.list.clone(), None);
        let mut ui = self.build(app);
        ui.operate(&self.renderer, &mut probe);
        self.cache = ui.into_cache();
        probe.1
    }
}

fn wheel(lines: f32) -> Event {
    Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: 0.0, y: lines } })
}

/// Over the message list.
const OVER_LIST: Point = Point::new(700.0, 400.0);

async fn post(engine: &Engine, community: &str, channel: &str, n: usize, tag: &str) {
    for i in 0..n {
        let text = if i % 5 == 0 { format!("{tag} {i}\nsecond line\nthird line") } else { format!("{tag} {i}") };
        engine.send_message(community.parse().expect("id"), channel.parse().expect("id"), text).await.expect("send");
    }
}

fn route(community: &str, channel: &str) -> Route {
    Route::Server { community: community.into(), channel: Some(channel.into()) }
}

fn newest_shown(app: &App, tag: &str, n: usize) -> bool {
    app.chat.timeline().is_some_and(|t| t.items.last().is_some_and(|m| m.text == format!("{tag} {}", n - 1)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "networked: run with scripts/fwtest.sh"]
async fn opening_a_chat_after_scrolling_up_in_another_lands_on_its_newest_message() {
    let (engine, mut rx, _dir) = testing::engine("opening").await;
    engine.complete_first_run().expect("first run done");
    let server = engine.create_community("Scroll".into()).await.expect("community");
    let a = engine.create_channel(server.id.parse().expect("id"), "alpha".into()).await.expect("channel");
    let b = engine.create_channel(server.id.parse().expect("id"), "beta".into()).await.expect("channel");
    post(&engine, &server.id, &a.id, 150, "alpha").await;
    post(&engine, &server.id, &b.id, 150, "beta").await;
    let peer = dissent_identity::Identity::create(77).root_id();
    for i in 0..150 {
        engine.send_dm(peer, format!("dm {i}")).await.expect("dm");
    }

    let mut app = testing::app_on(&engine).await;
    let mut win = Window::new();
    win.settle(&mut app, &mut rx, OVER_LIST).await;

    // First open, no chat before it.
    win.update(&mut app, Message::Navigate(route(&server.id, &a.id)));
    win.settle(&mut app, &mut rx, OVER_LIST).await;
    assert!(newest_shown(&app, "alpha", 150), "alpha's newest page is read");
    let first = win.list_from_bottom(&app).expect("alpha's list is drawn");
    assert!(first < 2.0, "the first chat opens on its newest message: {first} px from the bottom");

    // Scroll well up into alpha's history.
    for _ in 0..12 {
        win.frame(&app, OVER_LIST, &[wheel(10.0)]);
        win.settle(&mut app, &mut rx, OVER_LIST).await;
    }
    let up = win.list_from_bottom(&app).expect("alpha's list");
    assert!(up > 1000.0, "scrolled up: {up} px from the bottom");

    // Beta, never opened, clicked in the channel list: its pages land after the switch.
    win.click(&mut app, &mut rx, "beta").await;
    assert!(newest_shown(&app, "beta", 150), "beta's newest page is read");
    let beta = win.list_from_bottom(&app).expect("beta's list is drawn");
    assert!(beta < 2.0, "beta opens on its newest message: {beta} px from the bottom");

    // Scroll up in beta, then back to alpha, whose timeline is kept.
    for _ in 0..12 {
        win.frame(&app, OVER_LIST, &[wheel(10.0)]);
        win.settle(&mut app, &mut rx, OVER_LIST).await;
    }
    win.update(&mut app, Message::Navigate(route(&server.id, &a.id)));
    win.settle(&mut app, &mut rx, OVER_LIST).await;
    let again = win.list_from_bottom(&app).expect("alpha's list");
    assert!(again < 2.0, "alpha opens again on its newest message: {again} px from the bottom");

    // Scrolled up again, then Home and a direct conversation from there.
    for _ in 0..12 {
        win.frame(&app, OVER_LIST, &[wheel(10.0)]);
        win.settle(&mut app, &mut rx, OVER_LIST).await;
    }
    win.update(&mut app, Message::Navigate(Route::Home));
    win.settle(&mut app, &mut rx, OVER_LIST).await;
    win.update(&mut app, Message::Navigate(Route::Dm { peer: peer.to_string() }));
    win.settle(&mut app, &mut rx, OVER_LIST).await;
    assert!(app.chat.timeline().is_some_and(|t| t.items.last().is_some_and(|m| m.text == "dm 149")), "the DM's newest page is read");
    let dm = win.list_from_bottom(&app).expect("the DM's list");
    assert!(dm < 2.0, "the DM opens on its newest message: {dm} px from the bottom");

    // Scrolled up, a dialog opens over the app and closes: the list keeps its place.
    for _ in 0..12 {
        win.frame(&app, OVER_LIST, &[wheel(10.0)]);
        win.settle(&mut app, &mut rx, OVER_LIST).await;
    }
    let before = win.list_from_bottom(&app).expect("the DM's list");
    assert!(before > 1000.0, "scrolled up: {before} px");
    let id = app.chat.timeline().and_then(|t| t.items.last()).map(|m| m.id.clone()).expect("a message");
    win.update(&mut app, Message::Chat(super::Msg::AskDelete(id)));
    win.settle(&mut app, &mut rx, OVER_LIST).await;
    assert!(app.chat.dialog().is_some(), "the delete confirm is open");
    assert_eq!(win.list_from_bottom(&app), Some(before), "the list keeps its place under the dialog");
    win.update(&mut app, Message::Chat(super::Msg::Dismiss));
    win.settle(&mut app, &mut rx, OVER_LIST).await;
    assert_eq!(win.list_from_bottom(&app), Some(before), "and after the dialog closed");

    engine.shutdown().await.expect("shutdown");
}

