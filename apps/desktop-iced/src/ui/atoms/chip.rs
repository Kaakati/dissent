//! Atom: a tag (`server-card.tsx` traits): a 12 px medium label on the elevated fill, fully rounded.

use iced::widget::{container, text};
use iced::Element;

use crate::ui::atoms::lh;
use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_CAPTION, S1};

/// A tag 24 px high: 4 by 10 px padding around a 12 px label on 16.
pub fn chip<'a, M: 'a>(label: impl text::IntoFragment<'a>) -> Element<'a, M> {
    container(text(label).size(FS_CAPTION).line_height(lh(16.0)).font(fonts::MEDIUM).style(style::text::strong)).padding([S1, 10.0]).style(style::container::pill_of(style::container::Pill::Neutral)).into()
}
