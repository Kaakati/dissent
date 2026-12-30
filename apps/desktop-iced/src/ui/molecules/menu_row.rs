//! Molecule: one row of a menu panel (`menus/menu-items.tsx`): an icon or presence glyph, the label and an optional
//! second line, a submenu chevron or a check/radio mark. Plus the panel's heading and separator rows.
//!
//! The menu organism (`organisms::menu`) owns the data and the highlight; this draws one row from plain values.

use iced::widget::{button, column, container, mouse_area, row, rule, text, Space};
use iced::{border, Alignment, Background, Border, Element, Length, Theme};

use crate::ui::atoms::{presence_dot, Presence};
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::Palette;
use crate::ui::tokens::{FS_META, FS_UI, MENU_PAD, MENU_W, S1, S2};
use crate::ui::{ellipsize, fonts, style};

/// The mark at the end of a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    None,
    Check(bool),
    Radio(bool),
}

/// What a row shows.
#[derive(Clone, Copy, Debug)]
pub struct MenuRow<'a> {
    pub label: &'a str,
    pub sub: Option<&'a str>,
    pub icon: Option<Icon>,
    /// A presence glyph in the icon's place (the status menu's rows).
    pub presence: Option<Presence>,
    pub danger: bool,
    pub disabled: bool,
    pub highlighted: bool,
    /// Draws the chevron of a row that opens a submenu.
    pub submenu: bool,
    pub mark: Mark,
}

impl<'a> MenuRow<'a> {
    /// The row: `on_press` while enabled, `on_hover` when the pointer enters it.
    pub fn view<M: Clone + 'a>(self, icons: &Icons, on_press: M, on_hover: M) -> Element<'a, M> {
        let (highlighted, danger) = (self.highlighted, self.danger);
        let fg = move |p: &Palette| match (highlighted, danger) {
            (true, _) => p.on_accent,
            (false, true) => p.danger_text,
            (false, false) => p.text,
        };
        let mut line = row![].spacing(10).align_y(Alignment::Center);
        if let Some(i) = self.icon {
            line = line.push(icons.themed(i, 16.0, fg).opacity(if self.disabled { 0.5_f32 } else { 1.0 }));
        }
        if let Some(p) = self.presence {
            // `size-2.5`, each state with its own shape.
            line = line.push(presence_dot(p, 10.0, 0.0, None));
        }
        // The room the label has in a panel: the panel less its padding, the row's, and each glyph beside the label. A
        // longer label or second line is cut with "…" and clipped, never run under the chevron or the radio.
        let beside = [self.icon.is_some() || self.presence.is_some(), self.submenu, self.mark != Mark::None].iter().filter(|b| **b).count() as f32;
        let room = MENU_W - 2.0 * MENU_PAD - 2.0 * S2 - beside * 26.0;
        let label = text(ellipsize(self.label, FS_UI, room)).size(FS_UI).font(fonts::MEDIUM).wrapping(text::Wrapping::None);
        let labels: Element<'a, M> = match self.sub {
            Some(sub) => column![
                label,
                text(ellipsize(sub, FS_META, room)).size(FS_META).wrapping(text::Wrapping::None).style(move |theme: &Theme| {
                    let p = Palette::of(theme);
                    text::Style { color: Some(if highlighted { p.on_accent.scale_alpha(0.8) } else { p.muted }) }
                })
            ]
            .into(),
            None => label.into(),
        };
        line = line.push(container(labels).width(Length::Fill).clip(true));
        if self.submenu {
            line = line.push(icons.themed(Icon::ChevronRight, 16.0, fg));
        }
        if let Some(m) = mark(self.mark, icons) {
            line = line.push(m);
        }
        let press = (!self.disabled).then_some(on_press);
        let body = button(line)
            .on_press_maybe(press)
            .width(Length::Fill)
            .height(Length::Shrink)
            .padding([6.0, S2])
            .style(style::button::menu_row(highlighted, danger));
        if self.disabled {
            body.into()
        } else {
            mouse_area(body).on_enter(on_hover).into()
        }
    }
}

/// A heading row the keys skip.
pub fn menu_header<'a, M: 'a>(label: &'a str) -> Element<'a, M> {
    container(text(label).size(FS_UI).font(fonts::MEDIUM).style(style::text::body)).padding(S2).into()
}

/// The line between groups of rows.
pub fn menu_separator<'a, M: 'a>() -> Element<'a, M> {
    container(rule::horizontal(1).style(style::rule::menu)).padding([S1, 0.0]).into()
}

fn mark<'a, M: 'a>(m: Mark, icons: &Icons) -> Option<Element<'a, M>> {
    let size = 14.0;
    match m {
        Mark::None => None,
        Mark::Check(on) => {
            let tick: Element<'a, M> = if on { icons.themed(Icon::Check, 12.0, |p| p.on_accent).into() } else { Space::new().into() };
            Some(
                container(tick)
                    .center(size)
                    .style(move |theme: &Theme| {
                        let p = Palette::of(theme);
                        iced::widget::container::Style {
                            background: on.then_some(Background::Color(p.accent)),
                            border: Border { color: if on { p.accent } else { p.muted }, width: if on { 0.0 } else { 2.0 }, radius: 3.0.into() },
                            ..Default::default()
                        }
                    })
                    .into(),
            )
        }
        Mark::Radio(on) => {
            let dot: Element<'a, M> = if on {
                container(Space::new())
                    .width(6.0)
                    .height(6.0)
                    .style(|theme: &Theme| iced::widget::container::Style {
                        background: Some(Background::Color(Palette::of(theme).accent)),
                        border: border::rounded(3.0),
                        ..Default::default()
                    })
                    .into()
            } else {
                Space::new().into()
            };
            Some(
                container(dot)
                    .center(size)
                    .style(move |theme: &Theme| {
                        let p = Palette::of(theme);
                        iced::widget::container::Style {
                            border: Border { color: if on { p.accent } else { p.muted }, width: 2.0, radius: (size / 2.0).into() },
                            ..Default::default()
                        }
                    })
                    .into(),
            )
        }
    }
}
