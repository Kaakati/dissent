//! Molecule: text to read or copy but not edit, in a box (`rounded-md bg-panel` for a short value such as a link's
//! address, `rounded-md border bg-sidebar` for a long text such as the disclaimer).

use iced::widget::{container, Container};
use iced::{Element, Length};

use crate::ui::style;
use crate::ui::tokens::{R3, S2, S3};

/// The looks of a [`read_only_box`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    /// A short value: panel fill, 6 px corners, 12 by 8 px padding.
    Value,
    /// A long text: sidebar fill, 1 px border, 6 px corners; the content (usually a scroll) brings its own padding.
    Pane,
}

/// `content` (text or rich text, styled by the caller) across the column in the `look`'s box. Returns the container
/// so a pane can be given its height.
pub fn read_only_box<'a, M: 'a>(content: impl Into<Element<'a, M>>, look: ReadOnly) -> Container<'a, M> {
    let c = container(content).width(Length::Fill);
    match look {
        ReadOnly::Value => c.padding([S2, S3]).style(style::container::patch(|p| p.panel, R3)),
        ReadOnly::Pane => c.style(style::container::sunken),
    }
}
