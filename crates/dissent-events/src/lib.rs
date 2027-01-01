//! Signed, hash-linked event DAG with deterministic permission replay, plus direct messages.
//!
//! * [`event`]: signed events. An event's id is the blake3 hash of its body.
//! * [`control`]: control payloads sealed under a community secret, opened by replay.
//! * [`hlc`]: hybrid logical clock stamps used to order concurrent events.
//! * [`dag`]: in-memory store. Holds events whose parents have not arrived yet.
//! * [`state`]: replays the causal order into [`CommunityState`].
//! * [`wire`]: events packaged with the device cert needed to verify them.
//! * [`dm`]: signed 1:1 direct messages.
//!
//! Every peer that holds the same set of events computes the same state,
//! regardless of the order in which it received them.

pub mod control;
pub mod dag;
pub mod dm;
pub mod emoji;
pub mod event;
pub mod hlc;
pub mod names;
pub mod picture;
pub mod relay;
pub mod replayer;
pub mod roles;
pub mod tracker;
pub mod state;
#[cfg(test)]
mod channel_order_tests;
#[cfg(test)]
mod history_support_tests;
#[cfg(test)]
mod file_size_tests;
#[cfg(test)]
mod poll_tests;
#[cfg(test)]
mod private_tests;
#[cfg(test)]
mod relay_host_tests;
#[cfg(test)]
mod roles_tests;
#[cfg(test)]
mod tracker_tests;
#[cfg(test)]
mod wire_order;
#[cfg(test)]
pub(crate) mod testutil;
pub mod wire;

pub use control::{
    carry_mls, carry_private, carry_sealed, is_member_sealable, is_member_sealed, is_sealable, member_parts, member_sealed_payload, open_private_text, private_aad,
    seal_private_text,
    open_event, open_event_keyed, open_member, seal, seal_member, verify_member_tag, EpochKey,
    EpochKeys, OpenError, SealKey, CARRIER_GENERATION, EXPORT_LABEL,
};
pub use dag::{Dag, InsertOutcome};
pub use dm::{DmBody, DmId, DmMessage, SignedDm};
pub use emoji::{normalize_emoji, normalize_trait_emoji, EmojiError};
pub use event::{
    ChannelId, ChannelVisibility, Event, EventBody, EventId, HistorySetting, LayoutCategory, LayoutEntry, Payload, Role, Trait,
    SealedKind,
};
pub use hlc::{Hlc, HlcClock};
pub use names::{confusable, normalize_handle, skeleton, NameError};
pub use picture::{AnimatedIcon, Banner, Decoration, Picture, ProfileTheme, BANNER_PRESETS, MAX_ANIMATED_BANNER_BYTES, MAX_ANIMATED_ICON_BYTES, MAX_BANNER_BYTES, MAX_DECORATION_BYTES, MAX_PICTURE_BYTES};
pub use relay::{loopback_relay_host, public_relay_host, valid_relay_url, valid_relays, MAX_COMMUNITY_RELAYS};
pub use replayer::{ReplayStats, Replayer};
pub use tracker::{
    is_files_payload, AddSpec, CategoryId, CategoryState, Credit, FilesBook, FilesSealed, LevelRule, ListingState, ReaderSpec,
    ReputationRules, NO_RANK,
};
pub use roles::{is_roles_payload, BotEntry, Perms, RoleBook, RoleId, RoleSpec, MAX_CUSTOM_ROLES, MAX_ROLE_NAME_CHARS};
pub use state::{
    replay, replay_keyed, replay_with, ChannelOrderSpec, CommunityState, Member, MessageView, Rejection, DEFAULT_FILE_SIZE_LIMIT,
    MAX_FILE_SIZE_LIMIT, MIN_FILE_SIZE_LIMIT,
};
pub use wire::SignedEvent;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("id does not match its body")]
    IdMismatch,
    #[error("hlc is not strictly after every parent's hlc")]
    HlcNotAfterParents,
    #[error("not in canonical form: {0}")]
    NonCanonical(&'static str),
    #[error("device does not match the certificate")]
    DeviceMismatch,
    #[error("author does not match the certificate root")]
    AuthorMismatch,
    #[error(transparent)]
    Identity(#[from] dissent_identity::IdentityError),
    #[error("encoding: {0}")]
    Encoding(String),
}

pub type Result<T> = std::result::Result<T, Error>;
