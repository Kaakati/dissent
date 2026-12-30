//! Molecule: a header tab (`TransfersTabs`, the Files tabs): the label and its count on an elevated pill.

use iced::widget::{container, row, text};
use iced::{Alignment, Element};

use crate::ui::fonts;
use crate::ui::tokens::{FS_UI, S2, S3};

/// A header tab (`TransfersTabs`, the Files tabs): 32 px, 12 px sides, a 14 px semibold label (strong when selected)
/// and its count on an elevated pill; the selected tab has the selected fill.
pub fn count_tab<'a, M: Clone + 'a>(label: &'a str, count: usize, selected: bool, msg: M) -> Element<'a, M> {
    let pill = iced::widget::container(text(count.to_string()).size(crate::ui::tokens::FS_META).font(fonts::SEMIBOLD).line_height(text::LineHeight::Absolute(18.into())))
        .padding([0.0, 6.0])
        .style(|t: &iced::Theme| {
            let p = crate::ui::Palette::of(t);
            iced::widget::container::Style { background: Some(iced::Background::Color(p.elevated)), text_color: Some(p.text), border: iced::border::rounded(crate::ui::tokens::PILL), ..Default::default() }
        });
    let label = text(label).size(FS_UI).font(fonts::SEMIBOLD).style(move |t: &iced::Theme| {
        let p = crate::ui::Palette::of(t);
        text::Style { color: Some(if selected { p.text_strong } else { p.muted }) }
    });
    iced::widget::button(container(row![label, pill].spacing(S2).align_y(Alignment::Center)).center_y(iced::Length::Fill))
        .on_press(msg)
        .height(32)
        .padding([0.0, S3])
        .style(move |t: &iced::Theme, status| {
            let p = crate::ui::Palette::of(t);
            let hovered = matches!(status, iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed);
            iced::widget::button::Style {
                background: if selected { Some(iced::Background::Color(p.selected)) } else { hovered.then_some(iced::Background::Color(p.hover)) },
                text_color: p.text,
                border: iced::border::rounded(6.0),
                ..Default::default()
            }
        })
        .into()
}
