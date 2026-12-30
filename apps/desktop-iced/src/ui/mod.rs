//! The shared UI kit: the web UI's look (`ui-next/src/index.css`, `components/ui/*.tsx`) in Iced, in Atomic Design's
//! levels (`docs/design/21-atomic-ui.md`):
//!
//! - foundations: [`tokens`] (sizes), [`palette`] (colours), [`fonts`], [`icons`], [`style`] (the style functions);
//! - [`atoms`]: buttons, inputs, controls, pills, avatars, text styles, tooltips; plain values only;
//! - [`molecules`]: atoms with one job (form field, copy field, callout, menu row, toast card, section header);
//! - [`organisms`]: sections (dialog, menu, popover, toast stack, header bar, right column, card);
//! - [`templates`]: layout skeletons (the app shell, the overlay host).
//!
//! The older module paths below ([`modal`], [`menu`], [`popover`], [`toast`], [`avatar`]) are deprecated re-exports
//! kept while areas move over. `atomic_rules` (a test) enforces which level may use which.
//!
//! - [`palette`]: dark and light [`Palette`]s and the iced [`Theme`] built from them; [`tokens`]: sizes.
//! - [`style`]: style functions for buttons, inputs, switches, checkboxes, radios, sliders, tabs, pills, scrollbars,
//!   separators, cards, dialogs, menus, tooltips and toasts.
//! - [`fonts`]: Google Sans Flex. [`icons`]: the lucide set, parsed once into [`Icons`].
//! - [`modal`]: the dialog host and confirm dialog; [`menu`]: context menus and dropdowns with submenus and keys;
//!   [`popover`]: popovers and tooltips; [`toast`]: the toast stack.
//! - [`images`]: the bounded picture and avatar cache; [`avatar`]: the avatar with initials and presence.
//! - [`qr`]: a QR code of a link on a white card, encoded once per text.
//!
//! The kit holds no global state: [`Kit`] (theme and icons) is built at startup and passed to views; the image cache
//! and toasts live in the app's state like any other slice.

pub mod anchored;
pub mod atoms;
pub mod avatar;
pub mod decorations;
pub mod fonts;
pub mod icons;
pub mod images;
pub mod layer;
pub mod limits;
pub mod menu;
pub mod modal;
pub mod molecules;
pub mod organisms;
pub mod palette;
pub mod popover;
pub mod qr;
pub mod style;
pub mod templates;
pub mod toast;
pub mod tokens;

#[cfg(test)]
mod atomic_rules;
#[cfg(test)]
mod gallery;

use iced::Theme;

pub use anchored::{Align, Placement, Side};
pub use atoms::{Avatar, AvatarSize};
pub use icons::{Icon, Icons};
pub use images::{ImageCache, ImageKind};
pub use organisms::{Confirm, Dialog, Entry, Item, Layer, Menu, MenuMsg, Outcome};
pub use palette::{Mode, Palette};
pub use qr::Qr;
pub use molecules::ToastKind;
pub use organisms::{ToastMsg, Toasts};
pub use style::container::Pill;

/// Deprecated paths of moved atoms and organisms (`ui::pill`, `ui::separator`, `ui::scroll`, `ui::right_column`).
pub use atoms::{pill, scroll, separator};
pub use organisms::right_column;

/// `s` cut with "…" to about `max` px at `size` (Iced's text has no ellipsis; about 0.54 em a glyph in the UI font).
pub fn ellipsize(s: &str, size: f32, max: f32) -> String {
    let per = size * 0.54;
    let fits = (max / per).floor() as usize;
    if s.chars().count() <= fits || fits < 2 {
        return s.to_string();
    }
    let mut out: String = s.chars().take(fits.saturating_sub(1)).collect::<String>().trim_end().to_string();
    out.push('…');
    out
}

/// What every view needs from the kit: the theme for the current mode and the parsed icons.
pub struct Kit {
    pub mode: Mode,
    pub theme: Theme,
    pub icons: Icons,
}

impl Kit {
    pub fn new(mode: Mode) -> Self {
        Self { mode, theme: palette::theme(mode), icons: Icons::new() }
    }

    pub fn palette(&self) -> &'static Palette {
        Palette::of_mode(self.mode)
    }

    /// Switches between dark and light; the theme is rebuilt only on a change.
    pub fn set_mode(&mut self, mode: Mode) {
        if mode != self.mode {
            self.mode = mode;
            self.theme = palette::theme(mode);
        }
    }
}

impl Default for Kit {
    fn default() -> Self {
        Self::new(Mode::Dark)
    }
}
