//! Feature areas. Each area is one self-contained module with this shape, so areas can be built in parallel and
//! wired into the app in one place (`app.rs`):
//!
//! ```ignore
//! pub struct State { .. }                 // the area's slice of the store; engine data in `store::query::Query`s,
//!                                         // anything per-item in a bounded `store::lru::Lru`, budgets in `limits`
//! #[derive(Clone, Debug)] pub enum Msg { .. }
//! impl State {
//!     /// Marks what an engine event makes stale. Returns true when the area wants a flush.
//!     pub fn on_event(&mut self, event: &EngineEvent) -> bool;
//!     /// Reads stale queries that are on screen, through `store::fetch` (off the UI thread, abortable,
//!     /// generation-checked). Called once per coalesced flush.
//!     pub fn flush(&mut self, cx: &Cx) -> Task<Msg>;
//!     pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg>;   // engine writes go through `cx.engine`
//!     pub fn view<'a>(&'a self, cx: &Cx<'a>) -> Element<'a, Msg>;
//!     /// Optional: timers or streams, only while the area is on screen.
//!     pub fn subscription(&self) -> Subscription<Msg>;
//! }
//! ```
//!
//! Rules every area follows (docs/design/20-native-ui-iced.md, "CPU and memory rules"):
//! - No `static` or global state, no `Box::leak`, no `Arc` back-references to UI state.
//! - Engine reads never run on the UI thread; writes are `Task`s whose result comes back as a `Msg`.
//! - Every cache is bounded; state for a place that is closed is dropped or kept in an LRU.
//! - Subscriptions exist only while needed; no polling where an engine event exists.
//! - Optimistic updates roll back on error and show the error.
//! - Text the user wrote is never formatted as markup outside `dissent-ui-model`'s parser.

pub mod alerts;
pub mod calls;
pub mod chat;
pub mod dialogs;
pub mod files;
pub mod onboarding;
pub mod people;
pub mod recovery;
pub mod settings;
pub mod titlebar;
pub mod updates;
pub mod server;

use std::sync::Arc;

use dissent_app::Services;
use dissent_core::Engine;

use crate::store::Route;

/// What an area may use besides its own state.
pub struct Cx<'a> {
    pub engine: &'a Engine,
    /// `None` only in tests that start engines directly.
    pub services: Option<&'a Arc<Services>>,
    pub route: &'a Route,
}
