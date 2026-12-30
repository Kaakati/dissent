//! Deprecated path, kept so areas compile while they move to the atomic layers (`docs/design/21-atomic-ui.md`): use
//! `ui::atoms::{btn, btn_icon, input}`, `ui::organisms::{dialog, Dialog, Confirm, Layer}` and
//! `ui::templates::host` instead.

pub use super::atoms::{btn, btn_icon, input};
pub use super::organisms::dialog::{dialog, Confirm, Dialog, Layer};
pub use super::templates::host;
