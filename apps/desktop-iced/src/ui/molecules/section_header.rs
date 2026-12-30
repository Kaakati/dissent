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

/// A collapsible section heading (a channel category): 32 px, a 12 px chevron (right when `collapsed`) and the title in
/// small caps, muted and the body colour while hovered, 2 px in from the left; pressing sends `on_toggle`. An optional
/// action at the end.
pub fn collapsible_header<'a, M: Clone + 'a>(icons: &crate::ui::icons::Icons, title: &str, collapsed: bool, on_toggle: M, action: Option<Element<'a, M>>) -> Element<'a, M> {
    use crate::ui::icons::Icon;
    use iced::widget::{button, container};
    let chevron = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
    let label = row![icons.themed(chevron, 12.0, |p| p.muted), text(title.to_uppercase()).size(FS_META).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None).width(Length::Fill)]
        .spacing(crate::ui::tokens::S1)
        .align_y(Alignment::Center);
    let toggle = button(container(label).height(HIT).align_y(Alignment::Center).clip(true))
        .width(Length::Fill)
        .height(HIT)
        .padding(Padding { left: 2.0, ..Padding::ZERO })
        .style(|t, s| {
            let p = crate::ui::palette::Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style { text_color: if hovered { p.text } else { p.muted }, ..button::Style::default() }
        })
        .on_press(on_toggle);
    let mut r = row![toggle].align_y(Alignment::Center).height(HIT);
    if let Some(a) = action {
        r = r.push(a);
    }
    r.into()
}
