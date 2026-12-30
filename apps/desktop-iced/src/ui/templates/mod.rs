//! Templates: layout skeletons with no content of their own: the app shell and the overlay host that stacks dialog
//! layers over it. Templates may use organisms, molecules and atoms; pages (the areas' and views' top-level `view`
//! functions) fill them with real data.
//!
//! See `docs/design/21-atomic-ui.md`.

pub mod overlays;
pub mod settings_layout;
pub mod shell;

pub use overlays::host;
pub use settings_layout::{section_settings, settings_window};
pub use shell::{app_shell, Pane, HEADER_ID, RIGHT_ID};
