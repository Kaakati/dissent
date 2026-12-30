//! Molecule: the header search (`HeaderSearch`, `.search`): 232 by 40 on the rail colour, the glyph at the right.

use iced::widget::{container, stack, text_input};
use iced::{Element, Length, Padding};

use crate::ui::icons::{Icon, Icons};
use crate::ui::style;
use crate::ui::tokens::{FS_SM, ICON_SM, INPUT_H, S3};

/// The field is 232 px wide; `on_input` gets each edit.
pub fn search_field<'a, M: Clone + 'a>(icons: &Icons, placeholder: &str, value: &str, on_input: impl Fn(String) -> M + 'a) -> Element<'a, M> {
    let input = text_input(placeholder, value)
        .on_input(on_input)
        .size(FS_SM)
        .padding(Padding { top: 11.0, bottom: 11.0, left: S3, right: 36.0 })
        .style(style::input::search);
    let glyph = container(icons.themed(Icon::Search, ICON_SM, |p| p.muted)).align_right(Length::Fill).center_y(INPUT_H).padding(Padding { right: S3, ..Padding::ZERO });
    stack![input, glyph].width(232).height(INPUT_H).into()
}

/// The sidebar's find trigger (`HomeTop`'s "Find or start a conversation"): 40 px, the label centred in 13 px medium,
/// muted and the body colour while hovered, on the rail colour with a 1 px border.
pub fn search_button<'a, M: Clone + 'a>(label: &'a str, on_press: M) -> Element<'a, M> {
    use iced::widget::button;
    button(container(iced::widget::text(label).size(FS_SM).font(crate::ui::fonts::MEDIUM).wrapping(iced::widget::text::Wrapping::None)).center(Length::Fill).clip(true))
        .width(Length::Fill)
        .height(INPUT_H)
        .padding([0.0, crate::ui::tokens::S2])
        .style(|t, s| {
            let p = crate::ui::palette::Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(iced::Background::Color(p.rail)),
                text_color: if hovered { p.text } else { p.muted },
                border: iced::Border { color: p.border, width: 1.0, radius: crate::ui::tokens::R2.into() },
                ..button::Style::default()
            }
        })
        .on_press(on_press)
        .into()
}
