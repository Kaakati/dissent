//! Popovers (pinned messages, profile cards, pickers) and tooltips.

use std::time::Duration;

use iced::widget::{container, text, tooltip as iced_tooltip};
use iced::Element;

use super::anchored::{Anchored, Placement};
use super::fonts;
use super::style;
use super::tokens::{FS_SM, S3};

pub use iced::widget::tooltip::Position as TipPosition;

/// `anchor` with `panel` open beside it as `placement` says. A press outside the panel or Escape sends
/// `on_dismiss`. Give `panel` already styled (for example in [`card`]).
pub fn popover<'a, M: Clone + 'a>(
    anchor: impl Into<Element<'a, M>>,
    panel: Option<Element<'a, M>>,
    placement: Placement,
    on_dismiss: M,
) -> Element<'a, M> {
    Anchored::new(anchor).panel(panel).placement(placement).on_dismiss(on_dismiss).into()
}

/// The popover surface: a menu panel with 12 px padding.
pub fn card<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(content).padding(S3).style(style::container::menu).into()
}

/// A tooltip with the web UI's look (ink, strong semibold text, 8 px radius), shown at once on hover.
pub fn tip<'a, M: 'a>(content: impl Into<Element<'a, M>>, label: &'a str, position: TipPosition) -> Element<'a, M> {
    let bubble = container(text(label).size(FS_SM).font(fonts::SEMIBOLD)).padding([6.0, 12.0]).style(style::container::tooltip);
    iced_tooltip(content, bubble, position).gap(4.0).delay(Duration::ZERO).into()
}
