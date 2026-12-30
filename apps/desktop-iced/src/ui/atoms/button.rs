//! Atom: buttons (`components/ui/button.tsx`). Every kind of [`ButtonKind`] (primary, secondary, outline, ghost,
//! danger, icon, link) at the default size, with or without a leading icon, and the 32 px square icon button.

use iced::widget::text::LineHeight;
use iced::widget::{button, container, row, svg, text};
use iced::{Alignment, Length};

use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::style;
use crate::ui::tokens::{FS_SM, HIT, ICON_SM, S2, S5};

/// The button kinds (`variant` in `button.tsx`).
pub use crate::ui::style::button::Button as ButtonKind;

/// A button (size default): 40 px high, 20 px sides, a 13 px label, semibold for the filled kinds and medium for
/// outline and ghost. `None` draws it disabled.
pub fn btn<'a, M: Clone + 'a>(label: impl text::IntoFragment<'a>, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    button(label_text(label, kind)).on_press_maybe(msg).padding([11.0, S5]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// [`btn`] with a 16 px icon before the label (`<Copy /> Copy link`), the icon in the label's colour.
pub fn btn_icon<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, label: impl text::IntoFragment<'a>, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    let glyph = icons.handle(icon);
    let content = row![
        svg(glyph).width(ICON_SM).height(ICON_SM).style(move |t, s| {
            let b = style::button::style(Palette::of(t), kind, if s == svg::Status::Hovered { button::Status::Hovered } else { button::Status::Active });
            svg::Style { color: Some(b.text_color) }
        }),
        label_text(label, kind),
    ]
    .spacing(S2)
    .align_y(Alignment::Center);
    button(content).on_press_maybe(msg).padding([11.0, S5]).style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

/// A 32 px square button holding a muted 16 px icon (`size="icon"`): [`ButtonKind::Icon`] (4 px corners) or
/// [`ButtonKind::Ghost`] (8 px).
pub fn icon_button<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, msg: Option<M>, kind: ButtonKind) -> button::Button<'a, M> {
    button(container(icons.themed(icon, ICON_SM, |p| p.muted)).center(Length::Fill))
        .on_press_maybe(msg)
        .width(HIT)
        .height(HIT)
        .padding(0)
        .style(move |t, s| style::button::style(Palette::of(t), kind, s))
}

fn label_text<'a>(label: impl text::IntoFragment<'a>, kind: ButtonKind) -> text::Text<'a> {
    let font = match kind {
        ButtonKind::Outline | ButtonKind::Ghost => fonts::MEDIUM,
        _ => fonts::SEMIBOLD,
    };
    text(label).size(FS_SM).font(font).line_height(LineHeight::Absolute(18.into()))
}
