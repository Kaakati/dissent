//! Atom: a dropdown's box (a settings select): the chosen label and a chevron on the field fill, at least 32 px high.
//! Pressing it opens a kit menu, which the caller anchors to it (`organisms::menu::dropdown`).

use iced::widget::{button, container, row, text, Button};
use iced::{Alignment, Length};

use crate::ui::icons::{Icon, Icons};
use crate::ui::style;
use crate::ui::tokens::{FS_UI, ICON_SM, S2, S3};

/// The box's height.
const H: f32 = 32.0;

/// `width` is `Length::Fill` (the label takes the room, the chevron at the end) or `Length::Shrink`.
pub fn dropdown_box<'a, M: Clone + 'a>(icons: &Icons, shown: impl text::IntoFragment<'a>, press: M, width: Length) -> Button<'a, M> {
    let words = text(shown).size(FS_UI).style(style::text::strong);
    let inner = row![if width == Length::Fill { words.width(Length::Fill) } else { words }, icons.themed(Icon::ChevronDown, ICON_SM, |p| p.text_strong)]
        .spacing(S3)
        .align_y(Alignment::Center);
    button(container(inner).height(Length::Fill).align_y(Alignment::Center)).padding([0.0, S2 + 4.0]).height(H).width(width).style(style::button::dropdown).on_press(press)
}
