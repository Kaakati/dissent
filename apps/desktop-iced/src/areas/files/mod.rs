//! Files: the server's file tracker, the Transfers page, Saved messages and reminders, the native file picker, and
//! opening or revealing files. A port of `components/files/files-page.tsx`, `components/transfers/*` and
//! `components/saved/saved-page.tsx` on the area contract in `areas/mod.rs`. Wiring: `WIRING.md`.
//!
//! The area shows one page at a time ([`Page`], from [`Msg::Show`]); data for a page that is not shown stays stale
//! and is read again when it is shown. What the area cannot do itself (go to a message, hand picked files to the
//! composer, show a toast) leaves it as [`Msg::Out`].

pub mod adding;
pub mod os;
pub mod saved;
pub mod tracker;
pub mod transfers;
mod view;

#[cfg(test)]
mod shots;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use dissent_core::tracker::catalog::FilesView;
use dissent_core::{CommunityId, Engine, EngineEvent, EventId, StoreStats, TransferSettings, TransferView};
use dissent_ui_model::links::MessageLink;
use iced::{Element, Subscription, Task};

use self::os::{Open, Opener, Pick, PickFn};
use self::saved::Saved;
use super::Cx;
use crate::store::lru::Lru;
use crate::store::query::Query;
use crate::store::fetch;
use crate::ui::Confirm;

/// Servers whose file catalog stays in memory besides the open one.
pub const CATALOGS: usize = 3;

/// The page the area shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Transfers,
    Saved,
    /// The file tracker of a server, by its id.
    Tracker { community: String },
}

/// What the area asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// Go to the message's conversation and show it (`chat::Msg::JumpTo` after navigating).
    JumpTo(MessageLink),
    /// Files the user picked to attach: hand them to the composer (`chat::Msg::Picked`).
    Picked(Vec<PathBuf>),
    /// A short line for the toaster.
    Toast(String),
}

/// A question asked before acting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    RemoveListing { community: String, listing: String },
    DownloadAnyway { community: String, listing: String, folder: bool },
}

/// A read finished, for the page it was for.
#[derive(Clone, Debug)]
pub enum Loaded {
    Transfers(u64, Result<Arc<Vec<TransferView>>, String>),
    /// The settings and this device's download limit.
    Settings(u64, Result<Arc<(TransferSettings, u64)>, String>),
    Stats(u64, Result<StoreStats, String>),
    Saved(u64, Result<Arc<Saved>, String>),
    Catalog(String, u64, Result<Arc<FilesView>, String>),
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// The app shows a page of this area, or none.
    Show(Option<Page>),
    Loaded(Loaded),

    TransferTab(transfers::Tab),
    Transfer(String, transfers::Action),
    AutoAccept(Option<u64>),
    ChangeDownloadDir,
    DownloadDirPicked(Option<Vec<PathBuf>>),
    ResetDownloadDir,
    DownloadDirSet(Result<(), String>),

    Jump(MessageLink),
    Unsave(String),
    CancelReminder(String),

    Filter(tracker::Change),
    Download { community: String, listing: String, folder: bool, anyway: bool },
    AskRemoveListing { community: String, listing: String },
    /// A listing is over this device's download limit: ask before fetching it anyway.
    AskAnyway { community: String, listing: String, folder: bool, note: String },

    /// Pick files to attach to a message; they leave as [`Out::Picked`].
    PickAttachments,
    AttachmentsPicked(Option<Vec<PathBuf>>),
    /// Open or reveal a path that is not checked yet: it is checked against what Dissent saved first.
    OpenFile(PathBuf),
    RevealFile(PathBuf),
    /// Hand a path or URL that was already checked (`chat::Out::OpenFile`, `RevealFile`) to the OS.
    OpenChecked(Open),
    Opened(Result<(), String>),

    Confirm,
    Dismiss,
    DismissError,
    /// An engine write finished: its error shows; the page is read again either way.
    Done(Result<(), String>),
    /// Once a second while the Transfers page shows a running transfer, for its rate.
    Tick,
    /// The Files page's adds: a new category, Add files, Add folder.
    Add(adding::Msg),
    Out(Out),
}

pub struct State {
    page: Option<Page>,
    transfers: Query<Arc<Vec<TransferView>>>,
    settings: Query<Arc<(TransferSettings, u64)>>,
    stats: Query<StoreStats>,
    saved: Query<Arc<Saved>>,
    catalogs: Lru<String, Query<Arc<FilesView>>>,
    pub(crate) transfer_tab: transfers::Tab,
    pub(crate) filters: tracker::Filters,
    ask: Option<Confirm<Ask>>,
    /// Progress of running transfers since the last read, from `AttachmentProgress`. Cleared by every read.
    progress: std::collections::HashMap<String, f64>,
    /// The speed and stall clock of each running transfer, by id. Kept across reads, unlike `progress`.
    meters: dissent_ui_model::transfer::Meters,
    /// When the meters were last read.
    meter_now: u64,
    /// The IP is hidden through Tor, so every link is relayed and the route hint says so.
    relayed: bool,
    /// Bookmarks removed here whose removal is still being written. Cleared by every read.
    unsaved: std::collections::HashSet<String>,
    error: Option<String>,
    /// Why the chosen download folder was refused.
    dir_error: Option<String>,
    opener: Opener,
    picker: PickFn,
    /// The icons the pages draw (the row actions), parsed once.
    icons: crate::ui::Icons,
    /// The open add dialog (new category, Add files, Add folder).
    adding: Option<adding::Adding>,
    /// The newest file check, so a stale one's results are dropped.
    add_check: u64,
}

impl Default for State {
    fn default() -> Self {
        Self::with_os(Opener::system(), os::system_pick)
    }
}

/// Starts one abortable async engine read for `query`; the generation reaches the result as in `store::fetch`.
fn fetch_async<V, M, F>(query: &mut Query<V>, fut: F, done: impl FnOnce(u64, Result<V, String>) -> M + Send + 'static) -> Task<M>
where
    V: Send + 'static,
    M: Send + 'static,
    F: Future<Output = Result<V, String>> + Send + 'static,
{
    let generation = Arc::new(AtomicU64::new(0));
    let g = generation.clone();
    let (task, handle) = Task::perform(fut, move |r| done(g.load(Ordering::Acquire), r)).abortable();
    generation.store(query.begin(handle), Ordering::Release);
    task
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn parse<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("bad id {s}"))
}

impl State {
    /// An area with these OS hooks. Tests pass fakes that open nothing.
    pub fn with_os(opener: Opener, picker: PickFn) -> Self {
        Self {
            page: None,
            transfers: Query::default(),
            settings: Query::default(),
            stats: Query::default(),
            saved: Query::default(),
            catalogs: Lru::new(CATALOGS),
            transfer_tab: transfers::Tab::default(),
            filters: tracker::Filters::default(),
            ask: None,
            progress: std::collections::HashMap::new(),
            meters: Default::default(),
            meter_now: 0,
            relayed: false,
            unsaved: std::collections::HashSet::new(),
            error: None,
            dir_error: None,
            opener,
            picker,
            icons: crate::ui::Icons::new(),
            adding: None,
            add_check: 0,
        }
    }

    pub fn page(&self) -> Option<&Page> {
        self.page.as_ref()
    }

    pub fn transfers(&self) -> &[TransferView] {
        self.transfers.value().map_or(&[], |v| v.as_slice())
    }

    /// A transfer's progress, 0 to 1: the latest progress event, else the last read.
    pub fn progress_of(&self, t: &TransferView) -> f64 {
        self.progress.get(&t.id).copied().unwrap_or(t.progress)
    }

    /// Sets whether every link goes through a relay (hide-IP through Tor), as the app's network settings say.
    pub fn set_relayed(&mut self, relayed: bool) {
        self.relayed = relayed;
    }

    /// The route a transfer's hint names: relayed with the IP hidden, else unknown (the engine does not say).
    pub fn route(&self) -> dissent_ui_model::transfer::Route {
        if self.relayed {
            dissent_ui_model::transfer::Route::Relayed
        } else {
            dissent_ui_model::transfer::Route::Unknown
        }
    }

    /// The speed and stall of a transfer, as of the last report or read.
    pub fn live_of(&self, t: &TransferView) -> dissent_ui_model::transfer::Live {
        self.meters.live(&t.id, self.meter_now)
    }

    /// After a read: every running transfer has a meter (so one that never reports still shows as stalled), and
    /// transfers no longer running lose theirs.
    fn tick_meters(&mut self, now: u64) {
        let running: Vec<(String, u64)> =
            self.transfers().iter().filter(|t| t.state == "active").map(|t| (t.id.clone(), (self.progress_of(t).clamp(0.0, 1.0) * t.size as f64) as u64)).collect();
        for (id, bytes) in &running {
            self.meters.ensure(id, now, *bytes);
        }
        self.meters.retain(|id| running.iter().any(|(r, _)| r == id));
        self.meter_now = now;
    }

    /// Whether a bookmark shows: not removed here while its removal is written.
    pub fn shows_bookmark(&self, key: &str) -> bool {
        !self.unsaved.contains(key)
    }

    pub fn settings(&self) -> Option<&TransferSettings> {
        self.settings.value().map(|v| &v.0)
    }

    pub fn max_download(&self) -> Option<u64> {
        self.settings.value().map(|v| v.1)
    }

    pub fn stats(&self) -> Option<&StoreStats> {
        self.stats.value()
    }

    pub fn saved(&self) -> Option<&Saved> {
        self.saved.value().map(|v| &**v)
    }

    /// Avatar files the Saved page shows, for the shell's image cache to load.
    pub fn wanted_avatars(&self) -> Vec<String> {
        self.saved().into_iter().flat_map(Saved::avatars).map(str::to_string).collect()
    }

    pub fn catalog(&self) -> Option<&FilesView> {
        let Some(Page::Tracker { community }) = &self.page else { return None };
        self.catalogs.get(community)?.value().map(|v| &**v)
    }

    pub fn catalogs_len(&self) -> usize {
        self.catalogs.len()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn dir_error(&self) -> Option<&str> {
        self.dir_error.as_deref()
    }

    pub fn asking(&self) -> Option<&Ask> {
        self.ask.as_ref().map(|c| &c.action)
    }

    /// The number of transfers the sidebar's Transfers badge counts: those running, paused or waiting.
    pub fn active_count(&self) -> usize {
        transfers::of_tab(self.transfers(), transfers::Tab::Active).len()
    }

    fn open_catalog(&mut self) -> Option<&mut Query<Arc<FilesView>>> {
        let Some(Page::Tracker { community }) = &self.page else { return None };
        let c = community.clone();
        self.catalogs.get_mut(&c)
    }

    /// Marks what an engine event makes stale. Returns true when the area wants a flush.
    /// A running transfer's bar moves without a read; the next change of state reads the list again.
    fn note_progress(&mut self, id: &str, progress: f64) {
        if let Some(size) = self.transfers().iter().find(|t| t.id == id && t.state == "active").map(|t| t.size) {
            self.progress.insert(id.to_owned(), progress);
            let now = now_ms();
            self.meters.note(id, now, (progress.clamp(0.0, 1.0) * size as f64) as u64);
            self.meter_now = now;
        }
    }

    pub fn on_event(&mut self, event: &EngineEvent) -> bool {
        match event {
            EngineEvent::TransfersChanged => {
                self.transfers.invalidate();
                self.settings.invalidate();
                self.stats.invalidate();
                // A tracker download's state shows on its listing.
                if let Some(q) = self.open_catalog() {
                    q.invalidate();
                }
                // The sidebar's Transfers badge counts them on every page.
                true
            }
            EngineEvent::AttachmentChanged { .. } => {
                self.transfers.invalidate();
                true
            }
            EngineEvent::AttachmentProgress { attachment_id, progress, .. } => {
                self.note_progress(attachment_id, *progress);
                false
            }
            // A file this device is sending to others moves the same way as a download.
            EngineEvent::UploadProgress { attachment_id, upload } => {
                self.note_progress(attachment_id, upload.progress);
                false
            }
            EngineEvent::ReminderDue { .. } => {
                self.saved.invalidate();
                self.page == Some(Page::Saved)
            }
            EngineEvent::CommunitiesChanged | EngineEvent::ConversationChanged { .. } => {
                self.saved.invalidate();
                self.catalogs.iter_mut().for_each(|(_, q)| q.invalidate());
                self.page.is_some()
            }
            EngineEvent::CommunityUpdated { community_id } => {
                if let Some(q) = self.catalogs.get_mut(community_id) {
                    q.invalidate();
                }
                matches!(&self.page, Some(Page::Tracker { community }) if community == community_id)
            }
            _ => false,
        }
    }

    /// After a lagged stream or an engine restart: everything is read again.
    pub fn resync(&mut self, cx: &Cx) -> Task<Msg> {
        self.transfers.invalidate();
        self.settings.invalidate();
        self.stats.invalidate();
        self.saved.invalidate();
        self.catalogs.iter_mut().for_each(|(_, q)| q.invalidate());
        self.flush(cx)
    }

    /// Reads what the shown page needs and is stale.
    pub fn flush(&mut self, cx: &Cx) -> Task<Msg> {
        let engine = cx.engine;
        // The transfer list is read on every page: the sidebar's badge counts the active ones.
        let mut tasks = vec![self.read_transfers(engine)];
        match self.page.clone() {
            None => {}
            Some(Page::Transfers) => {
                if self.settings.needs_fetch() {
                    tasks.push(fetch(
                        &mut self.settings,
                        engine,
                        |e| Ok(Arc::new((e.transfer_settings(), e.size_limits().max_download))),
                        |g, v| Msg::Loaded(Loaded::Settings(g, Ok(v))),
                        |g, e| Msg::Loaded(Loaded::Settings(g, Err(e))),
                    ));
                }
                if self.stats.needs_fetch() {
                    let e = engine.clone();
                    tasks.push(fetch_async(&mut self.stats, async move { e.store_stats().await.map_err(|e| e.to_string()) }, |g, r| {
                        Msg::Loaded(Loaded::Stats(g, r))
                    }));
                }
            }
            Some(Page::Saved) => {
                if self.saved.needs_fetch() {
                    tasks.push(fetch(
                        &mut self.saved,
                        engine,
                        |e| Ok(Arc::new(Saved::read(&e))),
                        |g, v| Msg::Loaded(Loaded::Saved(g, Ok(v))),
                        |g, e| Msg::Loaded(Loaded::Saved(g, Err(e))),
                    ));
                }
            }
            Some(Page::Tracker { community }) => {
                // The listing's own download shows its progress from the transfers list.
                tasks.push(self.read_transfers(engine));
                let q = self.catalogs.touch(community.clone(), Query::default);
                if q.needs_fetch() {
                    let id = community.clone();
                    tasks.push(fetch(
                        q,
                        engine,
                        move |e| e.files_view(parse::<CommunityId>(&id)?).map(Arc::new).map_err(|e| e.to_string()),
                        {
                            let c = community.clone();
                            move |g, v| Msg::Loaded(Loaded::Catalog(c, g, Ok(v)))
                        },
                        move |g, e| Msg::Loaded(Loaded::Catalog(community, g, Err(e))),
                    ));
                }
            }
        }
        Task::batch(tasks)
    }

    fn read_transfers(&mut self, engine: &Engine) -> Task<Msg> {
        if !self.transfers.needs_fetch() {
            return Task::none();
        }
        fetch(
            &mut self.transfers,
            engine,
            |e| Ok(Arc::new(e.transfers())),
            |g, v| Msg::Loaded(Loaded::Transfers(g, Ok(v))),
            |g, e| Msg::Loaded(Loaded::Transfers(g, Err(e))),
        )
    }

    fn land(&mut self, loaded: Loaded) {
        fn put<V>(q: &mut Query<V>, g: u64, r: Result<V, String>) -> Option<String> {
            match r {
                Ok(v) => {
                    q.finish(g, v);
                    None
                }
                Err(e) => {
                    q.fail(g);
                    Some(e)
                }
            }
        }
        let failed = match loaded {
            Loaded::Transfers(g, r) => {
                self.progress.clear();
                let failed = put(&mut self.transfers, g, r);
                self.tick_meters(now_ms());
                failed
            }
            Loaded::Settings(g, r) => put(&mut self.settings, g, r),
            Loaded::Stats(g, r) => put(&mut self.stats, g, r),
            Loaded::Saved(g, r) => {
                self.unsaved.clear();
                put(&mut self.saved, g, r)
            }
            Loaded::Catalog(c, g, r) => {
                let failed = match self.catalogs.get_mut(&c) {
                    Some(q) => put(q, g, r),
                    None => None,
                };
                // A list that shrank past this page moves to its last page.
                if let Some(view) = self.catalog() {
                    let rows = self.filters.rows(view).len();
                    self.filters.clamp_page(rows);
                }
                failed
            }
        };
        if let Some(e) = failed {
            tracing::warn!(error = %e, "files: engine read failed");
        }
    }

    /// Runs an engine write off the UI thread; its result comes back as [`Msg::Done`].
    fn write(engine: &Engine, f: impl FnOnce(Engine) -> Result<(), String> + Send + 'static) -> Task<Msg> {
        let engine = engine.clone();
        Task::perform(async move { tokio::task::spawn_blocking(move || f(engine)).await.map_err(|e| e.to_string()).and_then(|r| r) }, Msg::Done)
    }

    fn os(&self, what: Open) -> Task<Msg> {
        Task::perform(self.opener.run(what), Msg::Opened)
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        let engine = cx.engine;
        match msg {
            Msg::Show(page) => {
                if page != self.page {
                    self.ask = None;
                    self.adding = None;
                    self.error = None;
                    if let Some(Page::Tracker { community }) = &page {
                        if !matches!(&self.page, Some(Page::Tracker { community: c }) if c == community) {
                            self.filters.page = 1;
                            self.filters.open = None;
                        }
                    }
                }
                self.page = page;
                // Shown again: read what it shows, so a page never shows a stale list.
                match &self.page {
                    Some(Page::Transfers) => {
                        self.transfers.invalidate();
                        self.settings.invalidate();
                        self.stats.invalidate();
                    }
                    Some(Page::Saved) => self.saved.invalidate(),
                    _ => {}
                }
                self.flush(cx)
            }
            Msg::Loaded(loaded) => {
                self.land(loaded);
                Task::none()
            }
            Msg::TransferTab(tab) => {
                self.transfer_tab = tab;
                Task::none()
            }
            Msg::Transfer(id, action) => {
                use transfers::Action as A;
                if action == A::Reveal {
                    let path = self.transfers().iter().find(|t| t.id == id).and_then(|t| t.local_path.clone());
                    return path.map_or_else(Task::none, |p| self.update(Msg::RevealFile(PathBuf::from(p)), cx));
                }
                Self::write(engine, move |e| {
                    match action {
                        A::Pause => e.pause_transfer(&id),
                        A::Resume => e.resume_transfer(&id),
                        A::Retry => e.retry_transfer(&id),
                        A::Cancel => e.cancel_transfer(&id),
                        A::Remove => e.remove_transfer(&id),
                        A::Reveal => Ok(()),
                    }
                    .map_err(|e| e.to_string())
                })
            }
            Msg::AutoAccept(bytes) => Self::write(engine, move |e| e.set_transfer_settings(bytes).map(drop).map_err(|e| e.to_string())),
            Msg::ChangeDownloadDir => {
                Task::perform((self.picker)(Pick::Folder { title: "Save downloads to".into() }), Msg::DownloadDirPicked)
            }
            Msg::DownloadDirPicked(None) => Task::none(),
            Msg::DownloadDirPicked(Some(mut dirs)) => {
                let Some(dir) = dirs.pop() else { return Task::none() };
                set_dir(engine, Some(dir))
            }
            Msg::ResetDownloadDir => set_dir(engine, None),
            Msg::DownloadDirSet(Ok(())) => {
                self.dir_error = None;
                self.settings.invalidate();
                self.flush(cx)
            }
            Msg::DownloadDirSet(Err(e)) => {
                self.dir_error = Some(e);
                Task::none()
            }
            Msg::Jump(link) => Task::done(Msg::Out(Out::JumpTo(link))),
            Msg::Unsave(key) => {
                // Optimistic: the row goes at once, and comes back with the next read if the write fails.
                self.unsaved.insert(key.clone());
                Self::write(engine, move |e| e.remove_bookmark(&key).map_err(|e| e.to_string()))
            }
            Msg::CancelReminder(id) => Self::write(engine, move |e| e.remove_reminder(&id).map_err(|e| e.to_string())),
            Msg::Filter(change) => {
                self.filters.apply(change);
                Task::none()
            }
            Msg::Download { community, listing, folder, anyway } => {
                let e = engine.clone();
                Task::perform(
                    async move {
                        let (c, l) = (parse::<CommunityId>(&community)?, parse::<EventId>(&listing)?);
                        let r = if folder { e.download_folder_with(c, l, anyway).await } else { e.download_listing_with(c, l, anyway).await };
                        match r {
                            Ok(_) => Ok(None),
                            Err(err) => {
                                let text = err.to_string();
                                match text.split_once(&format!("{}:", dissent_core::OVER_DOWNLOAD_LIMIT)) {
                                    Some((_, note)) if !anyway => Ok(Some((community, listing, folder, note.trim().to_string()))),
                                    _ => Err(text),
                                }
                            }
                        }
                    },
                    |r| match r {
                        Ok(None) => Msg::Done(Ok(())),
                        Ok(Some((community, listing, folder, note))) => Msg::AskAnyway { community, listing, folder, note },
                        Err(e) => Msg::Done(Err(e)),
                    },
                )
            }
            Msg::AskRemoveListing { community, listing } => {
                let name = self.catalog().and_then(|v| v.listings.iter().find(|l| l.id == listing)).map_or_else(String::new, |l| l.name.clone());
                self.ask = Some(
                    Confirm::new(
                        format!("Remove {name}?"),
                        "The listing goes away for everyone. Members who have the file keep it.",
                        "Remove",
                        Ask::RemoveListing { community, listing },
                    )
                    .danger(),
                );
                Task::none()
            }
            Msg::AskAnyway { community, listing, folder, note } => {
                self.ask = Some(Confirm::new(
                    "Download anyway?",
                    format!("{note}. You can change it in Settings › Downloads."),
                    "Download anyway",
                    Ask::DownloadAnyway { community, listing, folder },
                ));
                Task::none()
            }
            Msg::Confirm => match self.ask.take().map(|c| c.action) {
                Some(Ask::RemoveListing { community, listing }) => {
                    self.filters.open = None;
                    let e = engine.clone();
                    Task::perform(
                        async move { e.remove_listing(parse(&community)?, parse(&listing)?).await.map_err(|e| e.to_string()) },
                        Msg::Done,
                    )
                }
                Some(Ask::DownloadAnyway { community, listing, folder }) => {
                    self.update(Msg::Download { community, listing, folder, anyway: true }, cx)
                }
                None => Task::none(),
            },
            Msg::Dismiss => {
                self.ask = None;
                Task::none()
            }
            Msg::DismissError => {
                self.error = None;
                Task::none()
            }
            Msg::PickAttachments => Task::perform((self.picker)(Pick::Files { title: "Attach files".into() }), Msg::AttachmentsPicked),
            Msg::AttachmentsPicked(Some(paths)) if !paths.is_empty() => Task::done(Msg::Out(Out::Picked(paths))),
            Msg::AttachmentsPicked(_) => Task::none(),
            Msg::OpenFile(path) => {
                let (e, opener) = (engine.clone(), self.opener);
                Task::perform(
                    async move {
                        let real = tokio::task::spawn_blocking(move || dissent_app::attachments::openable(&e, &path))
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())?;
                        opener.run(Open::Path(real)).await
                    },
                    Msg::Opened,
                )
            }
            Msg::RevealFile(path) => {
                let (e, opener) = (engine.clone(), self.opener);
                Task::perform(
                    async move {
                        let real = tokio::task::spawn_blocking(move || dissent_app::attachments::revealable(&e, &path))
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())?;
                        opener.run(Open::Reveal(real)).await
                    },
                    Msg::Opened,
                )
            }
            Msg::OpenChecked(what) => self.os(what),
            Msg::Opened(Ok(())) => Task::none(),
            Msg::Opened(Err(e)) => {
                self.error = Some(e.clone());
                Task::done(Msg::Out(Out::Toast(e)))
            }
            Msg::Done(r) => {
                if let Err(e) = r {
                    self.error = Some(e);
                    // A failed optimistic change comes back with the next read.
                    self.saved.invalidate();
                }
                self.transfers.invalidate();
                self.settings.invalidate();
                self.stats.invalidate();
                self.saved.invalidate();
                if let Some(q) = self.open_catalog() {
                    q.invalidate();
                }
                self.flush(cx)
            }
            Msg::Tick => {
                self.transfers.invalidate();
                self.flush(cx)
            }
            Msg::Add(m) => self.update_add(m, engine),
            Msg::Out(_) => Task::none(),
        }
    }

    /// The shown page. `kit` and `images` draw the Saved page's messages as the chat draws them.
    pub fn view<'a>(&'a self, _cx: &Cx<'a>, kit: &'a crate::ui::Kit, images: Option<&'a crate::ui::images::ImageCache>) -> Element<'a, Msg> {
        view::view(self, kit, images)
    }

    /// A one-second tick while the Transfers page or a file page shows a running transfer, for its rate.
    pub fn subscription(&self) -> Subscription<Msg> {
        let shows_rates = matches!(self.page, Some(Page::Transfers | Page::Tracker { .. }));
        if shows_rates && self.transfers().iter().any(|t| t.state == "active") {
            iced::time::every(std::time::Duration::from_secs(1)).map(|_| Msg::Tick)
        } else {
            Subscription::none()
        }
    }
}

fn set_dir(engine: &Engine, dir: Option<PathBuf>) -> Task<Msg> {
    let e = engine.clone();
    Task::perform(
        async move { tokio::task::spawn_blocking(move || e.set_download_dir(dir)).await.map_err(|e| e.to_string())?.map(drop).map_err(|e| e.to_string()) },
        Msg::DownloadDirSet,
    )
}
