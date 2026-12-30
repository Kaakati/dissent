//! The window's title bar (`components/shell/titlebar.tsx`): in-app Back and Forward over the places visited, the open
//! place's name, the network line, and the window controls. The window has no system decorations on Windows and
//! Linux, so this bar moves, maximizes, minimizes and closes it, and [`resize_edges`] resize it. On macOS the system
//! keeps its traffic lights (and resizing) and the bar leaves room for them.
//!
//! The network line reads `Engine::net_status` every 15 seconds while the engine runs and takes the newest latencies
//! from `EngineEvent::NetLatency` between reads.

use std::time::Duration;

use dissent_core::{EngineEvent, NetStatusView};
use dissent_ui_model::net_line::{format_net, DhtReading, NetInput, NetView};
use dissent_ui_model::settings::{format_dials, NET_REFRESH_MS};
use iced::widget::{column, container, mouse_area, row, stack, Space};
use iced::window::{self, Direction};
use iced::keyboard::{self, key::Named, Key};
use iced::{mouse, Element, Length, Subscription, Task};

use crate::areas::Cx;
use crate::store::Route;
use crate::ui::atoms::{owl, ServerAvatar};
use crate::ui::icons::Icon;
use crate::ui::organisms::{titlebar, TitleBar, WindowControls};
use crate::ui::Kit;

/// How many places Back remembers.
const HISTORY: usize = 50;
/// The invisible band along the window's edges that resizes it.
const EDGE: f32 = 5.0;
/// The room the macOS traffic lights take on the left.
const TRAFFIC_LIGHTS: f32 = 64.0;

/// Whether this platform draws the window controls itself (macOS) or the bar does.
pub const SYSTEM_CONTROLS: bool = cfg!(target_os = "macos");

#[derive(Default)]
pub struct State {
    back: Vec<Route>,
    forward: Vec<Route>,
    maximized: bool,
    net: Option<NetStatusView>,
    /// The newest DHT lookup median and relay round trip, which win over the last read's.
    latency: Option<(Option<u64>, Option<u64>)>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Back,
    Forward,
    Drag,
    ToggleMaximize,
    Minimize,
    Close,
    Resize(Direction),
    Maximized(bool),
    Resized,
    Refresh,
    Net(NetStatusView),
    Out(Out),
}

/// What the bar asks of the app.
#[derive(Clone, Debug)]
pub enum Out {
    /// Go to a place from the history, without adding to it.
    Revisit(Route),
    /// The Close button: the same as the system's close request (hide to the tray or quit).
    Close,
}

/// The place the bar names, as the app sees it.
pub enum Place<'a> {
    Settings,
    Friends,
    Transfers,
    Saved,
    Files { server: &'a str },
    Server { id: &'a str, name: &'a str, picture: Option<&'a iced::widget::image::Handle> },
    UnknownServer,
    Direct,
}

impl State {
    pub fn maximized(&self) -> bool {
        self.maximized
    }

    /// Remembers `from` before the app leaves it for `to`. Going somewhere new clears Forward.
    pub fn visited(&mut self, from: &Route, to: &Route) {
        if from == to {
            return;
        }
        self.back.push(from.clone());
        if self.back.len() > HISTORY {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    pub fn on_event(&mut self, event: &EngineEvent) {
        if let EngineEvent::NetLatency { dht_ms, relay_ms } = event {
            self.latency = Some((*dht_ms, *relay_ms));
        }
    }

    pub fn update(&mut self, msg: Msg, cx: Option<&Cx>, main: window::Id, here: &Route) -> Task<Msg> {
        match msg {
            Msg::Back => match self.back.pop() {
                Some(r) => {
                    self.forward.push(here.clone());
                    Task::done(Msg::Out(Out::Revisit(r)))
                }
                None => Task::none(),
            },
            Msg::Forward => match self.forward.pop() {
                Some(r) => {
                    self.back.push(here.clone());
                    Task::done(Msg::Out(Out::Revisit(r)))
                }
                None => Task::none(),
            },
            Msg::Drag => window::drag(main),
            Msg::ToggleMaximize => {
                self.maximized = !self.maximized;
                Task::batch([window::toggle_maximize(main), window::is_maximized(main).map(Msg::Maximized)])
            }
            Msg::Minimize => window::minimize(main, true),
            Msg::Close => Task::done(Msg::Out(Out::Close)),
            Msg::Resize(d) => window::drag_resize(main, d),
            Msg::Resized => window::is_maximized(main).map(Msg::Maximized),
            Msg::Maximized(m) => {
                self.maximized = m;
                Task::none()
            }
            Msg::Refresh => match cx {
                Some(cx) => {
                    let engine = cx.engine.clone();
                    Task::perform(async move { engine.net_status().await }, Msg::Net)
                }
                None => Task::none(),
            },
            Msg::Net(n) => {
                // A fresh read carries the latest latencies too.
                self.latency = None;
                self.net = Some(n);
                Task::none()
            }
            Msg::Out(_) => Task::none(),
        }
    }

    /// The network reads, while the engine runs; and the main window's resizes, after which the bar asks whether it
    /// is maximized (Maximize or Restore).
    pub fn subscription(&self, running: bool, main: window::Id) -> Subscription<Msg> {
        let mut subs = vec![window::resize_events().with(main).filter_map(|(main, (id, _))| (id == main).then_some(Msg::Resized)), keyboard::listen().filter_map(history_key)];
        if running {
            subs.push(iced::time::every(Duration::from_millis(NET_REFRESH_MS)).map(|_| Msg::Refresh));
        }
        Subscription::batch(subs)
    }

    /// The line, from the last read and the newest latencies.
    pub fn net_view(&self) -> Option<NetView> {
        let n = self.net.as_ref()?;
        let (dht_ms, relay_ms) = self.latency.unwrap_or((n.dht.as_ref().and_then(|d| d.latency_ms), n.relay_ms));
        let d = &n.dials;
        let input = NetInput {
            dht: n.dht.as_ref().map(|d| DhtReading { size_estimate: d.size_estimate as f64, confidence: d.confidence, firewalled: d.firewalled, latency_ms: dht_ms }),
            peers: n.peers,
            relay: n.relay.as_deref(),
            relay_ms,
            dials: format_dials(&d.by_source, d.failed, d.last_via.as_deref(), d.last_connect_ms),
        };
        Some(format_net(&input))
    }

    pub fn view<'a>(&'a self, kit: &'a Kit, place: Place<'a>) -> Element<'a, Msg> {
        let (mark, title): (Element<'a, Msg>, String) = match place {
            Place::Settings => (kit.icons.themed(Icon::Settings, 16.0, |p| p.text).into(), "Settings".into()),
            Place::Friends => (kit.icons.themed(Icon::Users, 16.0, |p| p.text).into(), "Friends".into()),
            Place::Transfers => (kit.icons.themed(Icon::ArrowUpDown, 16.0, |p| p.text).into(), "Transfers".into()),
            Place::Saved => (kit.icons.themed(Icon::Bookmark, 16.0, |p| p.text).into(), "Saved Messages".into()),
            Place::Files { server } => (kit.icons.themed(Icon::FolderOpen, 16.0, |p| p.text).into(), format!("{server} \u{b7} Files")),
            Place::Server { id, name, picture } => (ServerAvatar::new(id, name).picture(picture).size(16.0, 5.0, 7.0).into(), name.to_string()),
            Place::UnknownServer => (kit.icons.themed(Icon::Server, 16.0, |p| p.text).into(), String::new()),
            Place::Direct => (owl(16.0, |p| p.brand).into(), "Direct Messages".into()),
        };
        let controls = (!SYSTEM_CONTROLS).then_some(WindowControls { minimize: Msg::Minimize, maximize: Msg::ToggleMaximize, close: Msg::Close, maximized: self.maximized });
        titlebar(
            &kit.icons,
            TitleBar {
                back: (!self.back.is_empty()).then_some(Msg::Back),
                forward: (!self.forward.is_empty()).then_some(Msg::Forward),
                mark,
                title,
                badge: cfg!(debug_assertions).then_some("Dev build"),
                net: self.net_view(),
                controls,
                inset: if SYSTEM_CONTROLS { TRAFFIC_LIGHTS } else { 0.0 },
                on_drag: Msg::Drag,
                on_double_click: Msg::ToggleMaximize,
            },
        )
    }
}

/// Alt+Left and Alt+Right walk the history, as in the old UI.
fn history_key(event: keyboard::Event) -> Option<Msg> {
    let keyboard::Event::KeyPressed { key: Key::Named(key), modifiers, .. } = event else { return None };
    if !modifiers.alt() || modifiers.control() || modifiers.logo() || modifiers.shift() {
        return None;
    }
    match key {
        Named::ArrowLeft => Some(Msg::Back),
        Named::ArrowRight => Some(Msg::Forward),
        _ => None,
    }
}

/// `content` with invisible bands along the window's edges and corners that resize it (the window has no system
/// frame), except where the system keeps its own (macOS) or while maximized.
pub fn resize_edges<'a, M: Clone + 'a>(content: Element<'a, M>, maximized: bool, wrap: fn(Msg) -> M) -> Element<'a, M> {
    if SYSTEM_CONTROLS || maximized {
        return content;
    }
    let band = |w: Length, h: Length, d: Direction, cursor: mouse::Interaction| -> Element<'a, M> {
        mouse_area(Space::new().width(w).height(h)).interaction(cursor).on_press(wrap(Msg::Resize(d))).into()
    };
    use mouse::Interaction::{ResizingDiagonallyDown as Nwse, ResizingDiagonallyUp as Nesw, ResizingHorizontally as Ew, ResizingVertically as Ns};
    let (e, f) = (Length::Fixed(EDGE), Length::Fill);
    let top = row![band(e, e, Direction::NorthWest, Nwse), band(f, e, Direction::North, Ns), band(e, e, Direction::NorthEast, Nesw)];
    let middle = row![band(e, f, Direction::West, Ew), Space::new().width(f).height(f), band(e, f, Direction::East, Ew)].height(f);
    let bottom = row![band(e, e, Direction::SouthWest, Nesw), band(f, e, Direction::South, Ns), band(e, e, Direction::SouthEast, Nwse)];
    stack![content, container(column![top, middle, bottom]).width(f).height(f)].into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dm(p: &str) -> Route {
        Route::Dm { peer: p.into() }
    }

    #[test]
    fn back_and_forward_walk_the_places_visited() {
        let main = window::Id::unique();
        let mut s = State::default();
        s.visited(&Route::Home, &dm("a"));
        s.visited(&dm("a"), &dm("b"));
        s.visited(&dm("b"), &dm("b"));
        assert_eq!(s.back, [Route::Home, dm("a")], "staying put adds nothing");
        let _ = s.update(Msg::Back, None, main, &dm("b"));
        assert_eq!((s.back.len(), s.forward.clone()), (1, vec![dm("b")]));
        let _ = s.update(Msg::Forward, None, main, &dm("a"));
        assert_eq!((s.back.len(), s.forward.len()), (2, 0));
        let _ = s.update(Msg::Back, None, main, &dm("b"));
        s.visited(&dm("a"), &dm("c"));
        assert!(s.forward.is_empty(), "going somewhere new clears Forward");
    }

    #[test]
    fn history_is_bounded() {
        let mut s = State::default();
        for i in 0..HISTORY + 10 {
            s.visited(&dm(&i.to_string()), &dm(&(i + 1).to_string()));
        }
        assert_eq!(s.back.len(), HISTORY);
    }
}
