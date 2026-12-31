//! Atom: the progress bar.

use iced::widget::progress_bar;
use iced::Element;

use crate::ui::style;

/// `ProgressBar thin`: 6 px, rail track, accent fill, 3 px corners. `value` is 0 to 1 (clamped).
pub fn progress<'a, M: 'a>(value: f32) -> Element<'a, M> {
    progress_bar(0.0..=1.0, value.clamp(0.0, 1.0)).girth(6).style(style::progress::default).into()
}

/// The download bar: 8 px, rail track, accent fill, 4 px corners. `value` is 0 to 1 (clamped).
pub fn progress_lg<'a, M: 'a>(value: f32) -> Element<'a, M> {
    progress_bar(0.0..=1.0, value.clamp(0.0, 1.0)).girth(8).style(style::progress::large).into()
}

/// The colour of a transfer's bar, by where the transfer stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarTone {
    /// Moving: the accent.
    #[default]
    Active,
    /// Paused or cancelled: muted.
    Quiet,
    /// Stalled: the warning colour.
    Warn,
    /// Failed: danger.
    Danger,
    /// Done: success.
    Success,
}

/// A file's transfer: 6 px on the strong border colour, filled in `tone`, 3 px corners.
pub fn progress_transfer<'a, M: 'a>(value: f32, tone: BarTone) -> Element<'a, M> {
    progress_bar(0.0..=1.0, value.clamp(0.0, 1.0)).girth(6).style(style::progress::transfer(tone)).into()
}
