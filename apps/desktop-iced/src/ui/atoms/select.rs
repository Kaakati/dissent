//! Atom: a native select (`pick_list`) on the input fill, with the accent edge while open.

use std::borrow::Borrow;

use iced::widget::{pick_list, PickList};
use iced::{Background, Border, Length, Theme};

use crate::ui::palette::Palette;
use crate::ui::tokens::{FS_UI, R2, S2, S3};

/// A full-width select with 14 px text and 8 by 12 px padding. `options` and `selected` as iced's `pick_list`.
pub fn select<'a, T, L, V, M>(options: L, selected: Option<V>, on_select: impl Fn(T) -> M + 'a) -> PickList<'a, T, L, V, M>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    M: Clone + 'a,
{
    pick_list(options, selected, on_select).text_size(FS_UI).padding([S2, S3]).width(Length::Fill).style(style)
}

/// [`select`] on the rail colour (the call lobby's devices), in `ui/style.rs`'s `select::rail` look.
pub fn select_rail<'a, T, L, V, M>(options: L, selected: Option<V>, on_select: impl Fn(T) -> M + 'a) -> PickList<'a, T, L, V, M>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]> + 'a,
    V: Borrow<T> + 'a,
    M: Clone + 'a,
{
    select(options, selected, on_select).style(crate::ui::style::select::rail)
}

fn style(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let p = Palette::of(theme);
    pick_list::Style {
        text_color: p.text,
        placeholder_color: p.muted,
        handle_color: p.muted,
        background: Background::Color(p.input),
        border: Border { color: if matches!(status, pick_list::Status::Opened { .. }) { p.accent } else { p.input_border }, width: 1.0, radius: R2.into() },
    }
}
