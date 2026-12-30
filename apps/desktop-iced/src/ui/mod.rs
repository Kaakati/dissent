//! The shared UI kit: the web UI's look (`ui-next/src/index.css`, `components/ui/*.tsx`) in Iced.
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
pub mod avatar;
pub mod fonts;
pub mod icons;
pub mod images;
pub mod layer;
pub mod limits;
pub mod menu;
pub mod modal;
pub mod palette;
pub mod popover;
pub mod qr;
pub mod style;
pub mod toast;
pub mod tokens;

#[cfg(test)]
mod gallery;

use iced::widget::{container, rule, scrollable, text, Scrollable};
use iced::{Element, Theme};

pub use anchored::{Align, Placement, Side};
pub use avatar::{Avatar, AvatarSize};
pub use icons::{Icon, Icons};
pub use images::{ImageCache, ImageKind};
pub use menu::{Entry, Item, Menu, MenuMsg, Outcome};
pub use modal::{Confirm, Dialog, Layer};
pub use palette::{Mode, Palette};
pub use qr::Qr;
pub use style::container::Pill;
pub use toast::{ToastKind, ToastMsg, Toasts};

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

/// A 1 px horizontal separator in the border colour.
pub fn separator<'a, M: 'a>() -> Element<'a, M> {
    rule::horizontal(1).style(style::rule::default).into()
}

/// A right column under the header (as `people::members::right_column` draws one): the header's height on the chat's
/// colour, a line, then `card` in a panel-coloured card 8 px in from the top, right and bottom. `width` is the
/// column's. For areas whose right column is not the member list (the call details, the transfers' storage).
pub fn right_column<'a, M: 'a>(card: Element<'a, M>, width: f32) -> Element<'a, M> {
    use iced::widget::Space;
    let top = container(Space::new()).width(iced::Length::Fill).height(tokens::HEADER_H - 1.0);
    let framed = container(container(card).width(iced::Length::Fill).height(iced::Length::Fill).clip(true).style(|t: &iced::Theme| {
        let p = Palette::of(t);
        container::Style { background: Some(iced::Background::Color(p.panel)), border: iced::Border { color: p.border, width: 1.0, radius: tokens::R2.into() }, ..Default::default() }
    }))
    .width(width)
    .height(iced::Length::Fill)
    .padding(iced::Padding { top: tokens::S2, right: tokens::S2, bottom: tokens::S2, left: 0.0 });
    container(iced::widget::column![top, separator(), framed])
        .width(width)
        .height(iced::Length::Fill)
        .style(|t: &iced::Theme| style::container::surface(Palette::of(t), Palette::of(t).chat))
        .into()
}

/// A count or label pill, 16 px high (`h-4 min-w-4 rounded-full px-1 text-tiny font-bold`).
pub fn pill<'a, M: 'a>(label: impl text::IntoFragment<'a>, kind: Pill) -> Element<'a, M> {
    container(text(label).size(tokens::FS_TINY).font(fonts::BOLD).line_height(text::LineHeight::Absolute(16.into())))
        .padding([0.0, 4.0])
        .height(16)
        .center_y(16)
        .style(style::container::pill_of(kind))
        .into()
}

/// A vertical scrollable with the thin rail-coloured bar.
pub fn scroll<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Scrollable<'a, M> {
    scrollable(content).direction(style::scroll::thin()).style(style::scroll::default)
}
