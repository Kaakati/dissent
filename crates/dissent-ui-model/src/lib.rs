//! The desktop UI's pure logic, without a window: ported from the web UI (`apps/desktop/ui-next/src/lib/*.ts`) so the
//! native app can render it and it can be tested without one. No GUI dependency; every function is deterministic, with
//! the clock, the time zone and the locale passed in.
//!
//! Text positions (carets, selections) are UTF-8 byte offsets on char boundaries, where the web UI used UTF-16 indices.
//!
//! - [`markdown`]: message text into blocks and inline spans; [`mentions`] splits its text runs into mention pills.
//! - [`code_highlight`]: fenced code blocks into coloured tokens.
//! - [`emoticons`], [`emoji`]: `:D` into 😄 while typing; the picker's set and shortcodes.
//! - [`links`]: bare links, invite and message links, deep-link routing, the open-link dialog's parts.
//! - [`format`](mod@format), [`time`]: sizes, rates, file rules and limits; day, clock and stamp labels.
//! - [`unread`], [`mutes`], [`alerts`], [`history`]: unread markers and badge sources, mutes, alert and notification
//!   rules, message paging and list rows.
//! - [`profile_theme`], [`pictures`]: readable profile gradients; sealed picture paths.
//! - [`settings`], [`ui_prefs`], [`disclaimer`], [`crop`]: user settings rules and texts, the UI's own sealed preferences,
//!   the disclaimer's date and blocks, picture crops for avatars and banners.
//! - [`server`], [`roles`], [`moderation`], [`channel_layout`]: server and channel settings rules, the permission matrix
//!   and gate texts, who may moderate whom, and channel layout editing.
//! - [`polls`]: the Create a Poll dialog's rules and the poll card's wording.
//! - [`typing`]: who is typing, in words; [`recovery`]: guardian recovery's codes, progress and links.
//! - [`people`], [`switcher`], [`view_prefs`]: the Friends page, member groups, status and mute choices; the quick
//!   switcher's ranking; the sealed mutes and collapsed categories of the sidebar.

pub mod alerts;
pub mod call_end;
pub mod channel_layout;
pub mod code_highlight;
pub mod crop;
pub mod disclaimer;
pub mod emoji;
pub mod emoticons;
pub mod format;
pub mod history;
pub mod links;
pub mod markdown;
pub mod mentions;
pub mod moderation;
pub mod mutes;
pub mod net_line;
pub mod people;
pub mod pictures;
pub mod polls;
pub mod profile_theme;
pub mod recovery;
pub mod roles;
pub mod server;
pub mod settings;
pub mod switcher;
pub mod text;
pub mod time;
pub mod transfer;
pub mod typing;
pub mod ui_prefs;
pub mod unread;
pub mod view_prefs;
