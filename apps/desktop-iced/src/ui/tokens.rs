//! Sizes from `index.css`: the 4 px spacing grid, the type scale, fixed heights and radii. Logical pixels.

// Spacing (`--s-*`).
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S5: f32 = 20.0;
pub const S6: f32 = 24.0;
pub const S8: f32 = 32.0;
pub const S10: f32 = 40.0;
pub const S12: f32 = 48.0;

// Type scale (`--fs-*`; line heights are the matching `--lh-*`).
pub const FS_BODY: f32 = 16.0;
pub const FS_UI: f32 = 14.0;
pub const FS_SM: f32 = 13.0;
pub const FS_CAPTION: f32 = 12.0;
pub const FS_META: f32 = 11.0;
pub const FS_TINY: f32 = 10.0;
pub const FS_HEAD: f32 = 19.0;
pub const FS_TITLE: f32 = 23.0;

// Fixed heights and widths.
pub const TITLEBAR_H: f32 = 30.0;
pub const HEADER_H: f32 = 56.0;
pub const HIT: f32 = 32.0;
pub const BTN_H: f32 = 40.0;
pub const BTN_SM_H: f32 = 36.0;
pub const INPUT_H: f32 = 40.0;
pub const ROW_CHANNEL: f32 = 36.0;
pub const ROW_DM: f32 = 42.0;
pub const ROW_MEMBER: f32 = 44.0;
pub const ROW_MENU: f32 = 32.0;
pub const RAIL_W: f32 = 72.0;
pub const RAIL_ITEM: f32 = 48.0;
pub const SIDEBAR_W: f32 = 250.0;
pub const RIGHT_W: f32 = 300.0;
pub const RIGHT_WIDE_W: f32 = 340.0;
/// A context menu and its submenus (`.menu.context`), with 6 px inner padding.
pub const MENU_W: f32 = 264.0;
pub const MENU_PAD: f32 = 6.0;
/// A dialog: `min(520px, 92vw)`, wide ones 600.
pub const DIALOG_W: f32 = 520.0;
pub const DIALOG_WIDE_W: f32 = 600.0;
pub const TOAST_W: f32 = 360.0;

// Icons.
pub const ICON_SM: f32 = 16.0;
pub const ICON: f32 = 20.0;
pub const ICON_LG: f32 = 24.0;
/// An empty state's mark.
pub const ICON_XL: f32 = 40.0;

// Radii (`--r-*`): 4, 8 (the default `--radius`), 6, pill.
pub const R1: f32 = 4.0;
pub const R2: f32 = 8.0;
pub const R3: f32 = 6.0;
pub const PILL: f32 = 999.0;
