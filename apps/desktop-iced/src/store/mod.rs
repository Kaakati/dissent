//! The app's one state store, split into slices.
//!
//! Message timelines belong to the chat area (`areas::chat`), which keeps its own bounded map.
//! Engine data lives in `Query` entries (see `query.rs`). Engine events only mark entries stale; one flush per frame
//! then reads every stale entry that a view needs, off the UI thread, with at most one read per key in flight.
//! Per-conversation and per-server entries live in bounded LRU maps, so memory does not grow with what was visited.

pub mod limits;
pub mod lru;
pub mod query;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use dissent_core::{CommunityId, CommunitySummary, CommunityView, ConversationSummary, Engine, EngineEvent, MeView};
use iced::Task;

use self::lru::Lru;
use self::query::Query;

/// Where the main window is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Home,
    Server { community: String, channel: Option<String> },
    /// A 1:1 conversation, by the other party's root id.
    Dm { peer: String },
    Group { id: String },
}

impl Route {
    /// The route for a conversation key as notifications and unread markers spell it (`ch:<community>:<channel>`,
    /// `dm:<peer>`, `group:<id>`).
    pub fn of_conv_key(key: &str) -> Option<Route> {
        if let Some((community, channel)) = key.strip_prefix("ch:").and_then(|r| r.split_once(':')) {
            return Some(Route::Server { community: community.into(), channel: Some(channel.into()) });
        }
        if let Some(peer) = key.strip_prefix("dm:") {
            return Some(Route::Dm { peer: peer.into() });
        }
        key.strip_prefix("group:").map(|id| Route::Group { id: id.into() })
    }
}

/// A finished engine read, tagged with the generation of the query it answers.
#[derive(Clone, Debug)]
pub enum Loaded {
    Me(u64, Arc<MeView>),
    Communities(u64, Arc<Vec<CommunitySummary>>),
    Conversations(u64, Arc<Vec<ConversationSummary>>),
    Community(String, u64, Arc<CommunityView>),
    Failed(ReadKey, u64, String),
}

/// Which query a read was for.
#[derive(Clone, Debug)]
pub enum ReadKey {
    Me,
    Communities,
    Conversations,
    Community(String),
}

#[derive(Clone, Debug)]
pub enum StoreMsg {
    Loaded(Loaded),
    /// The coalescing timer fired: read every stale query a view needs.
    Flush,
}

pub struct Store {
    pub route: Route,
    pub me: Query<Arc<MeView>>,
    pub communities: Query<Arc<Vec<CommunitySummary>>>,
    pub conversations: Query<Arc<Vec<ConversationSummary>>>,
    pub community_views: Lru<String, Query<Arc<CommunityView>>>,
    flush_pending: bool,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            route: Route::Home,
            me: Query::default(),
            communities: Query::default(),
            conversations: Query::default(),
            community_views: Lru::new(limits::COMMUNITY_VIEWS),
            flush_pending: false,
        }
    }
}

fn parse<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad id {s}"))
}

impl Store {
    pub fn open_community(&self) -> Option<&str> {
        match &self.route {
            Route::Server { community, .. } => Some(community),
            Route::Home | Route::Dm { .. } | Route::Group { .. } => None,
        }
    }

    pub fn community(&self) -> Option<&CommunityView> {
        self.community_views.get(&self.open_community()?.to_owned())?.value().map(|v| &**v)
    }

    /// Navigates. New keys enter their LRU maps here, so the next flush reads them.
    pub fn navigate(&mut self, route: Route) -> Task<StoreMsg> {
        self.route = route;
        if let Some(c) = self.open_community().map(str::to_owned) {
            self.community_views.touch(c, Query::default);
        }
        self.schedule_flush()
    }

    /// Marks the queries an engine event makes stale. Reads happen at the next flush.
    pub fn on_event(&mut self, event: &EngineEvent) -> Task<StoreMsg> {
        match event {
            EngineEvent::CommunitiesChanged | EngineEvent::AvatarChanged { .. } => {
                self.communities.invalidate();
                self.me.invalidate();
                self.community_views.iter_mut().for_each(|(_, q)| q.invalidate());
            }
            EngineEvent::CommunityUpdated { community_id } => {
                self.communities.invalidate();
                if let Some(q) = self.community_views.get_mut(community_id) {
                    q.invalidate();
                }
            }
            EngineEvent::Message { community_id, .. } | EngineEvent::MessagesChanged { community_id, .. } => {
                // Unread and mention counts. The messages themselves are the chat area's.
                self.communities.invalidate();
                if let Some(q) = self.community_views.get_mut(community_id) {
                    q.invalidate();
                }
            }
            EngineEvent::Dm { .. }
            | EngineEvent::DmChanged { .. }
            | EngineEvent::Group { .. }
            | EngineEvent::ConversationChanged { .. }
            | EngineEvent::ContactsChanged
            | EngineEvent::ContactRequest { .. } => self.conversations.invalidate(),
            EngineEvent::PresenceChanged { .. } => {
                self.conversations.invalidate();
                if let Some(c) = self.open_community().map(str::to_owned) {
                    if let Some(q) = self.community_views.get_mut(&c) {
                        q.invalidate();
                    }
                }
            }
            _ => return Task::none(),
        }
        self.schedule_flush()
    }

    /// Unread or mention counts moved (the chat area marked something read): the lists that show badges are read
    /// again.
    pub fn counts_changed(&mut self) -> Task<StoreMsg> {
        self.communities.invalidate();
        self.conversations.invalidate();
        self.schedule_flush()
    }

    /// Our profile changed where no engine event says so (name, banner, theme): `me` is read again.
    pub fn refresh_me(&mut self) -> Task<StoreMsg> {
        self.me.invalidate();
        self.schedule_flush()
    }

    /// The server list changed (created, joined, left, reordered): it is read again.
    pub fn refresh_communities(&mut self) -> Task<StoreMsg> {
        self.communities.invalidate();
        self.schedule_flush()
    }

    /// The conversation list changed (a new group, a removed contact, a pin): it is read again.
    pub fn refresh_conversations(&mut self) -> Task<StoreMsg> {
        self.conversations.invalidate();
        self.schedule_flush()
    }

    /// One server's view changed (a moderation action): it is read again when shown.
    pub fn refresh_community(&mut self, id: &str) -> Task<StoreMsg> {
        if let Some(q) = self.community_views.get_mut(&id.to_owned()) {
            q.invalidate();
        }
        self.schedule_flush()
    }

    /// After a lagged event stream or an engine restart nothing can be trusted: everything is read again.
    pub fn invalidate_all(&mut self) -> Task<StoreMsg> {
        self.me.invalidate();
        self.communities.invalidate();
        self.conversations.invalidate();
        self.community_views.iter_mut().for_each(|(_, q)| q.invalidate());
        self.schedule_flush()
    }

    fn schedule_flush(&mut self) -> Task<StoreMsg> {
        if self.flush_pending {
            return Task::none();
        }
        self.flush_pending = true;
        Task::perform(tokio::time::sleep(std::time::Duration::from_millis(limits::FLUSH_MS)), |_| StoreMsg::Flush)
    }

    pub fn update(&mut self, msg: StoreMsg, engine: Option<&Engine>) -> Task<StoreMsg> {
        match msg {
            StoreMsg::Flush => {
                self.flush_pending = false;
                engine.map_or_else(Task::none, |e| self.flush(e))
            }
            StoreMsg::Loaded(loaded) => {
                self.land(loaded);
                Task::none()
            }
        }
    }

    fn land(&mut self, loaded: Loaded) {
        match loaded {
            Loaded::Me(g, v) => {
                self.me.finish(g, v);
            }
            Loaded::Communities(g, v) => {
                self.communities.finish(g, v);
            }
            Loaded::Conversations(g, v) => {
                self.conversations.finish(g, v);
            }
            Loaded::Community(id, g, v) => {
                if let Some(q) = self.community_views.get_mut(&id) {
                    q.finish(g, v);
                }
            }
            Loaded::Failed(key, g, error) => {
                tracing::warn!(?key, %error, "engine read failed");
                match key {
                    ReadKey::Me => self.me.fail(g),
                    ReadKey::Communities => self.communities.fail(g),
                    ReadKey::Conversations => self.conversations.fail(g),
                    ReadKey::Community(id) => {
                        if let Some(q) = self.community_views.get_mut(&id) {
                            q.fail(g)
                        }
                    }
                }
            }
        }
    }

    /// Reads every stale query the current route shows. Queries for places not on screen stay stale until they
    /// are shown again, so background chatter costs nothing.
    fn flush(&mut self, engine: &Engine) -> Task<StoreMsg> {
        let mut tasks = Vec::new();
        if self.me.needs_fetch() {
            tasks.push(start(&mut self.me, engine, ReadKey::Me, |e| Ok(Arc::new(e.me())), Loaded::Me));
        }
        if self.communities.needs_fetch() {
            tasks.push(start(&mut self.communities, engine, ReadKey::Communities, |e| Ok(Arc::new(e.communities())), Loaded::Communities));
        }
        if self.conversations.needs_fetch() {
            tasks.push(start(&mut self.conversations, engine, ReadKey::Conversations, |e| Ok(Arc::new(e.conversations())), Loaded::Conversations));
        }
        if let Some(c) = self.open_community().map(str::to_owned) {
            if let Some(q) = self.community_views.get_mut(&c).filter(|q| q.needs_fetch()) {
                let id = c.clone();
                tasks.push(start(
                    q,
                    engine,
                    ReadKey::Community(c.clone()),
                    move |e| e.community_view(parse::<CommunityId>(&id)?).map(Arc::new).map_err(|e| e.to_string()),
                    move |g, v| Loaded::Community(c, g, v),
                ));
            }
        }
        Task::batch(tasks)
    }
}

/// Starts one abortable engine read for `query`, on the blocking pool so the UI thread never waits on the engine's
/// locks or on decryption, and maps its result to a message. Every area reads the engine through this.
pub fn fetch<V: Send + 'static, M: Send + 'static>(
    query: &mut Query<V>,
    engine: &Engine,
    f: impl FnOnce(Engine) -> Result<V, String> + Send + 'static,
    ok: impl FnOnce(u64, V) -> M + Send + 'static,
    failed: impl FnOnce(u64, String) -> M + Send + 'static,
) -> Task<M> {
    // `begin` needs the abort handle, which exists only once the task does, so the generation reaches the task
    // through a cell filled before the runtime ever polls it.
    let generation = Arc::new(AtomicU64::new(0));
    let g = generation.clone();
    let engine = engine.clone();
    let (task, handle) = Task::perform(
        async move { tokio::task::spawn_blocking(move || f(engine)).await.map_err(|e| e.to_string()).and_then(|r| r) },
        move |r| {
            let g = g.load(Ordering::Acquire);
            match r {
                Ok(v) => ok(g, v),
                Err(e) => failed(g, e),
            }
        },
    )
    .abortable();
    generation.store(query.begin(handle), Ordering::Release);
    task
}

fn start<V: Send + 'static>(
    query: &mut Query<V>,
    engine: &Engine,
    key: ReadKey,
    f: impl FnOnce(Engine) -> Result<V, String> + Send + 'static,
    ok: impl FnOnce(u64, V) -> Loaded + Send + 'static,
) -> Task<StoreMsg> {
    fetch(query, engine, f, move |g, v| StoreMsg::Loaded(ok(g, v)), move |g, e| StoreMsg::Loaded(Loaded::Failed(key, g, e)))
}

#[cfg(test)]
mod tests {
    use super::Route;

    #[test]
    fn conversation_keys_map_to_routes() {
        assert_eq!(Route::of_conv_key("ch:c:x"), Some(Route::Server { community: "c".into(), channel: Some("x".into()) }));
        assert_eq!(Route::of_conv_key("dm:p"), Some(Route::Dm { peer: "p".into() }));
        assert_eq!(Route::of_conv_key("group:g"), Some(Route::Group { id: "g".into() }));
        assert_eq!(Route::of_conv_key("reminder:1"), None);
    }
}
