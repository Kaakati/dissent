//! Atoms: the indivisible widgets. Each takes plain values and tokens only and composes no other atom; none knows
//! `dissent_core` or `dissent_app` types (the rule test in `ui/atomic_rules.rs` checks the imports).
//!
//! See `docs/design/21-atomic-ui.md`.

pub mod avatar;
pub mod button;
pub mod controls;
pub mod divider;
pub mod input;
pub mod pill;
pub mod progress;
pub mod scroll;
pub mod tooltip;
pub mod typography;

pub use avatar::{presence_dot, Avatar, AvatarSize, Presence};
pub use button::{btn, btn_icon, icon_button, ButtonKind};
pub use controls::{checkbox, field_checkbox, radio, slider, toggle};
pub use divider::separator;
pub use input::{input, text_area};
pub use pill::{pill, Pill};
pub use progress::progress;
pub use scroll::scroll;
pub use tooltip::{tip, TipPosition};
pub use typography::{body, heading, lh, mono, muted, overline, title};
