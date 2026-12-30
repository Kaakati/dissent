//! Atom: the progress bar.

use iced::widget::progress_bar;
use iced::Element;

use crate::ui::style;

/// `ProgressBar thin`: 6 px, rail track, accent fill, 3 px corners. `value` is 0 to 1 (clamped).
pub fn progress<'a, M: 'a>(value: f32) -> Element<'a, M> {
    progress_bar(0.0..=1.0, value.clamp(0.0, 1.0)).girth(6).style(style::progress::default).into()
}
