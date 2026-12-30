//! Molecule: a split button (the user panel's mic and headphones): the control, 32 px with a 20 px glyph, flush with
//! its 16 px options chevron. The two halves come back separately so the caller can give each its tooltip and the
//! chevron its menu; [`split_button`] joins them.

use iced::widget::{button, container, row};
use iced::{border, Background, Border, Element};

use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::tokens::{HIT, ICON, R2};

/// The control. `pressed` (muted, deafened) gives it the selected fill and the strong glyph; with no `msg` (outside a
/// call) it is disabled, its glyph at half strength (`disabled:opacity-50`).
pub fn split_main<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, pressed: bool, msg: Option<M>) -> button::Button<'a, M> {
    let enabled = msg.is_some();
    let glyph = icons.themed(icon, ICON, move |p| if pressed { p.text_strong } else if enabled { p.text } else { p.text.scale_alpha(0.5) });
    button(container(glyph).center(HIT))
        .width(HIT)
        .height(HIT)
        .padding(0)
        .style(move |t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if pressed { Some(Background::Color(p.selected)) } else { hovered.then_some(Background::Color(p.hover)) },
                border: Border { radius: border::Radius { top_left: R2, bottom_left: R2, top_right: 0.0, bottom_right: 0.0 }, ..Border::default() },
                ..button::Style::default()
            }
        })
        .on_press_maybe(msg)
}

/// The options chevron: 16 by 32, a muted 14 px chevron.
pub fn split_options<'a, M: Clone + 'a>(icons: &Icons, msg: M) -> button::Button<'a, M> {
    button(container(icons.themed(Icon::ChevronDown, 14.0, |p| p.muted)).center_y(HIT).center_x(16))
        .width(16)
        .height(HIT)
        .padding(0)
        .style(|t, s| {
            let p = Palette::of(t);
            let hovered = matches!(s, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: hovered.then_some(Background::Color(p.hover)),
                border: Border { radius: border::Radius { top_left: 0.0, bottom_left: 0.0, top_right: R2, bottom_right: R2 }, ..Border::default() },
                ..button::Style::default()
            }
        })
        .on_press(msg)
}

/// The two halves side by side, touching.
pub fn split_button<'a, M: 'a>(main: impl Into<Element<'a, M>>, options: impl Into<Element<'a, M>>) -> Element<'a, M> {
    row![main.into(), options.into()].into()
}
