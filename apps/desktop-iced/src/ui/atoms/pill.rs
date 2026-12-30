//! Atom: a count or label pill (`Badge`).

use iced::widget::{container, text};
use iced::Element;

use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::FS_TINY;

/// The pill kinds: count, accent, neutral and the tinted status labels.
pub use crate::ui::style::container::Pill;

/// A pill 16 px high (`h-4 min-w-4 rounded-full px-1 text-tiny font-bold`).
pub fn pill<'a, M: 'a>(label: impl text::IntoFragment<'a>, kind: Pill) -> Element<'a, M> {
    container(text(label).size(FS_TINY).font(fonts::BOLD).line_height(text::LineHeight::Absolute(16.into())))
        .padding([0.0, 4.0])
        .height(16)
        .center_y(16)
        .style(style::container::pill_of(kind))
        .into()
}

/// A pill 18 px high (`ActiveBadge`, "2 active"): 6 px sides, a 10 px semibold label.
pub fn pill_tall<'a, M: 'a>(label: impl text::IntoFragment<'a>, kind: Pill) -> Element<'a, M> {
    container(text(label).size(FS_TINY).font(fonts::SEMIBOLD)).height(18).padding([0.0, 6.0]).align_y(iced::Alignment::Center).style(style::container::pill_of(kind)).into()
}
