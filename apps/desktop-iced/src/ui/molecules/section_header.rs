//! Molecule: a section heading (`SectionHead`, "TEXT CHANNELS +"): 32 px; small caps, or title case when `plain`;
//! an optional action at the end (usually an `icon_button`).

use iced::widget::{row, text};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::fonts;
use crate::ui::style;
use crate::ui::tokens::{FS_META, FS_SM, HIT, S2};

pub fn section_header<'a, M: 'a>(title: &str, plain: bool, action: Option<Element<'a, M>>) -> Element<'a, M> {
    let label: Element<'a, M> = if plain {
        text(title.to_string()).size(FS_SM).style(style::text::muted).width(Length::Fill).into()
    } else {
        text(title.to_uppercase()).size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted).width(Length::Fill).into()
    };
    let mut r = row![label].align_y(Alignment::Center).height(HIT).padding(Padding { left: S2, ..Padding::ZERO });
    if let Some(a) = action {
        r = r.push(a);
    }
    r.into()
}
