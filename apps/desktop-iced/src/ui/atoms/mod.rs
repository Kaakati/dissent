//! Atoms: the indivisible widgets. Each takes plain values and tokens only and composes no other atom; none knows
//! `dissent_core` or `dissent_app` types (the rule test in `ui/atomic_rules.rs` checks the imports).
//!
//! See `docs/design/21-atomic-ui.md`.

pub mod avatar;
pub mod brand;
pub mod button;
pub mod chip;
pub mod controls;
pub mod divider;
pub mod dropdown;
pub mod dot;
pub mod input;
pub mod mark;
pub mod pill;
pub mod progress;
pub mod scroll;
pub mod segment;
pub mod select;
pub mod server_avatar;
pub mod surface;
pub mod swatch;
pub mod tag;
pub mod tile;
pub mod tooltip;
pub mod typography;

pub use avatar::{decoration_art, presence_dot, Avatar, AvatarSize, Presence};
pub use brand::{owl, wordmark};
pub use button::{btn, btn_choice, btn_icon, btn_lg, btn_sm, button_with, chip_button, icon_button, key_bind_button, option_card, overlay_button, round_button, ButtonKind, Compact, IconButton, Round};
pub use chip::{chip, Chip};
pub use controls::{checkbox, field_checkbox, radio, slider, slider_over_meter, toggle, LabelScale, Native};
pub use divider::separator;
pub use dropdown::dropdown_box;
pub use dot::dot;
pub use input::{input, input_code, input_inline, input_lg, input_mono, input_read_only, input_settings_search, input_themed, text_area, text_area_bare};
pub use mark::unread_mark;
pub use pill::{badge, live_badge, pill, pill_tall, tag, Badge, Pill, TagSize};
pub use progress::{progress, progress_lg, progress_transfer, BarTone};
pub use scroll::{scroll, scroll_x};
pub use segment::segment;
pub use select::{select, select_rail};
pub use server_avatar::ServerAvatar;
pub use surface::{surface, Surface};
pub use swatch::{gradient, swatch, swatch_box, SwatchEdge};
pub use tag::{file_type_tile, route_tag, TileSize};
pub use tile::tile;
pub use tooltip::{tip, TipPosition};
pub use typography::{emoji, italic, address_mono, body, body_lg, code_display, column_title, display, heading, headline, hero, label, lead, lh, marked, mono, muted, muted_compact, muted_lg, overline, overline_compact, panel_name, prose, rich, rich_at, run, run_in, span, title, Marked, Scale, Tone, Typeset, Weight};
