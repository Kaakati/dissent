//! Organism: popovers (pinned messages, profile cards, pickers): a panel anchored beside a widget.

use iced::widget::container;
use iced::Element;

use crate::ui::anchored::{Anchored, Placement};
use crate::ui::style;
use crate::ui::tokens::S3;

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
