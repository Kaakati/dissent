//! Atom: the tooltip.

use std::time::Duration;

use iced::widget::{container, text, tooltip as iced_tooltip};
use iced::Element;

use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_SM, S1, S3};

pub use iced::widget::tooltip::Position as TipPosition;

/// A tooltip with the web UI's look (ink, strong semibold text, 8 px radius), shown at once on hover.
pub fn tip<'a, M: 'a>(content: impl Into<Element<'a, M>>, label: impl text::IntoFragment<'a>, position: TipPosition) -> Element<'a, M> {
    let bubble = container(text(label).size(FS_SM).font(fonts::SEMIBOLD)).padding([6.0, S3]).style(style::container::tooltip);
    iced_tooltip(content, bubble, position).gap(S1).delay(Duration::ZERO).into()
}
