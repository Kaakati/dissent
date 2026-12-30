//! Molecules: small groups of atoms with one job each (a form field, a menu row, a toast card). Like atoms they take
//! plain values only and know no `dissent_core` or `dissent_app` type; they may use atoms, never organisms.
//!
//! See `docs/design/21-atomic-ui.md`.

pub mod avatar_group;
pub mod callout;
pub mod copy_field;
pub mod count_tab;
pub mod empty_state;
pub mod error_strip;
pub mod form_field;
pub mod menu_row;
pub mod search_field;
pub mod section_header;
pub mod split_button;
pub mod toast;

pub use avatar_group::{avatar_group, Face};
pub use callout::{callout, CalloutKind};
pub use copy_field::copy_field;
pub use count_tab::count_tab;
pub use empty_state::empty_state;
pub use error_strip::error_strip;
pub use form_field::{form_field, Help};
pub use menu_row::{menu_header, menu_separator, Mark, MenuRow};
pub use search_field::{search_button, search_field};
pub use section_header::{collapsible_header, section_header};
pub use split_button::{split_button, split_main, split_options};
pub use toast::{toast_card, ToastKind};
