//! Deprecated path, kept so areas compile while they move to the atomic layers (`docs/design/21-atomic-ui.md`): use
//! `ui::atoms::{tip, TipPosition}` and `ui::organisms::popover::{popover, card}` instead.

pub use super::atoms::tooltip::{tip, TipPosition};
pub use super::organisms::popover::{card, popover};
