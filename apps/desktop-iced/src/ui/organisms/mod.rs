//! Organisms: distinct sections built from atoms and molecules: the dialog frame, menus, popovers, the toast stack,
//! the header bar, the right column and the card. This is the lowest level allowed to know app data (the menu's rows
//! take the engine's presence); feature organisms stay in their areas. Organisms never use templates.
//!
//! See `docs/design/21-atomic-ui.md`.

pub mod card;
pub mod dialog;
pub mod header;
pub mod menu;
pub mod popover;
pub mod rail;
pub mod right_column;
pub mod server_card;
pub mod sidebar;
pub mod titlebar;
pub mod toast;

pub use card::{card, titled_card};
pub use dialog::{dialog, Confirm, Dialog, Layer};
pub use header::{header_bar, header_bar_padded};
pub use menu::{Entry, Item, Menu, MenuMsg, Outcome};
pub use popover::popover;
pub use right_column::{right_card, right_column};
pub use server_card::server_card;
pub use sidebar::{floating_panel, sidebar_frame};
pub use titlebar::{titlebar, TitleBar, WindowControls, TITLEBAR_H};
pub use toast::{ToastMsg, Toasts};

use crate::ui::atoms::Presence;

/// The engine's status as the avatar's and the menu row's plain [`Presence`].
impl From<dissent_core::Presence> for Presence {
    fn from(p: dissent_core::Presence) -> Self {
        match p {
            dissent_core::Presence::Online => Presence::Online,
            dissent_core::Presence::Idle => Presence::Idle,
            dissent_core::Presence::Dnd => Presence::Dnd,
            dissent_core::Presence::Offline => Presence::Offline,
        }
    }
}
