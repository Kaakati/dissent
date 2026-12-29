//! The pieces every settings page is built from (`settings/settings-ui.tsx`): a block with its small uppercase title
//! under a divider, the hint line, checkbox and radio rows, buttons, fields and a select (a kit dropdown).

use iced::widget::{button, checkbox, column, container, mouse_area, radio, row, text, text_input, Column, Space};
use iced::{Alignment, Element, Length};

use crate::ui::icons::{Icon, Icons};
use crate::ui::menu::{self, Item, Menu, MenuMsg};
use crate::ui::tokens::{BTN_SM_H, FS_BODY, FS_META, FS_SM, FS_UI, ICON_SM, INPUT_H, S1, S2, S3, S6};
use crate::ui::{fonts, separator, style, Placement};

/// A section: its uppercase title, then its rows. Every block after the first sits under a divider.
pub fn block<'a, M: 'a>(title: Option<&'a str>, first: bool, rows: Vec<Element<'a, M>>) -> Element<'a, M> {
    let mut col = Column::new().spacing(S3).width(Length::Fill);
    if let Some(t) = title {
        col = col.push(heading(t));
    }
    col = col.extend(rows);
    if first {
        col.into()
    } else {
        column![separator(), Space::new().height(S6), col].into()
    }
}

/// Blocks one after another, each after the first under a divider with room above.
pub fn blocks<'a, M: 'a>(parts: Vec<(Option<&'a str>, Vec<Element<'a, M>>)>) -> Element<'a, M> {
    let mut col = Column::new().spacing(S6).width(Length::Fill);
    for (i, (title, rows)) in parts.into_iter().enumerate() {
        col = col.push(block(title, i == 0, rows));
    }
    col.into()
}

/// The small uppercase title of a block or a group of radios.
pub fn heading<'a, M: 'a>(title: &'a str) -> Element<'a, M> {
    text(title.to_uppercase()).size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted).into()
}

/// The muted hint under a control.
pub fn hint<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line).size(FS_SM).line_height(text::LineHeight::Absolute(19.into())).style(style::text::muted).into()
}

/// A hint in the warning colour.
pub fn warn<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line)
        .size(FS_SM)
        .style(|t: &iced::Theme| text::Style { color: Some(crate::ui::Palette::of(t).warn) })
        .into()
}

/// An error line, in the danger colour.
pub fn error<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line).size(FS_SM).style(style::text::danger).into()
}

/// Body text in the strong colour.
pub fn strong<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line).size(FS_BODY).style(style::text::strong).into()
}

/// A checkbox with its label, one 32 px row; disabled unless `enabled`.
pub fn check<'a, M: Clone + 'a>(label: &'a str, on: bool, enabled: bool, toggle: impl Fn(bool) -> M + 'a) -> Element<'a, M> {
    container(
        checkbox(on)
            .label(label)
            .size(20)
            .spacing(S3)
            .text_size(FS_BODY)
            .on_toggle_maybe(enabled.then_some(toggle))
            .style(style::checkbox::default),
    )
        .height(32)
        .align_y(Alignment::Center)
        .into()
}

/// A radio row. The label is its own text, pressable like the circle, so the row reads (and is found) by its words.
pub fn radio_row<'a, V: Copy + Eq + 'a, M: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
    value: V,
    selected: Option<V>,
    pick: impl FnOnce(V) -> M,
) -> Element<'a, M> {
    let msg = pick(value);
    let circle = radio("", value, selected, { let msg = msg.clone(); move |_| msg }).size(20).spacing(0).style(style::radio::default);
    let words = mouse_area(text(label).size(FS_BODY)).on_press(msg).interaction(iced::mouse::Interaction::Pointer);
    container(row![circle, words].spacing(S3).align_y(Alignment::Center)).height(32).align_y(Alignment::Center).into()
}

/// A radio with a second, muted line under its label (the input profiles, Hide my IP).
pub fn radio_with<'a, V: Copy + Eq + 'a, M: Clone + 'a>(
    label: &'a str,
    sub: &'a str,
    value: V,
    selected: Option<V>,
    pick: impl FnOnce(V) -> M,
) -> Element<'a, M> {
    let msg = pick(value);
    let circle = radio("", value, selected, { let msg = msg.clone(); move |_| msg }).size(20).spacing(0).style(style::radio::default);
    let words = mouse_area(column![text(label).size(FS_BODY).style(style::text::strong), hint(sub)].spacing(2).width(Length::Fill))
        .on_press(msg)
        .interaction(iced::mouse::Interaction::Pointer);
    row![circle, words].spacing(S3).align_y(Alignment::Start).into()
}

/// Button kinds the pages use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Outline,
    Secondary,
    Ghost,
    /// An outline in the danger colour (Remove, Import phrase).
    DangerOutline,
}

/// A labelled button, optionally with an icon. `None` disables it.
pub fn btn<'a, M: Clone + 'a>(icons: &Icons, icon: Option<Icon>, label: impl text::IntoFragment<'a>, kind: Kind, press: Option<M>) -> Element<'a, M> {
    let danger = kind == Kind::DangerOutline;
    let mut line = row![].spacing(S2).align_y(Alignment::Center);
    if let Some(i) = icon {
        line = line.push(icons.themed(i, ICON_SM, move |p| if danger { p.danger_text } else { p.text_strong }));
    }
    let label = text(label).size(FS_UI).font(fonts::SEMIBOLD);
    line = line.push(if danger { label.style(style::text::danger) } else { label });
    let styled = button(line).padding([0.0, 14.0]).height(BTN_SM_H).on_press_maybe(press);
    let styled = match kind {
        Kind::Primary => styled.style(style::button::primary),
        Kind::Outline | Kind::DangerOutline => styled.style(style::button::outline),
        Kind::Secondary => styled.style(style::button::secondary),
        Kind::Ghost => styled.style(style::button::ghost),
    };
    container(styled).align_y(Alignment::Center).into()
}

/// A square icon button with a label for assistive tech and tests (shown as a tooltip).
pub fn icon_btn<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, tip: &'a str, press: Option<M>) -> Element<'a, M> {
    let b = button(icons.themed(icon, ICON_SM, |p| p.muted)).padding(8).style(style::button::icon).on_press_maybe(press);
    crate::ui::popover::tip(b, tip, crate::ui::popover::TipPosition::Top)
}

/// A one-line field. `on_submit` runs on Enter.
pub fn field<'a, M: Clone + 'a>(placeholder: &str, value: &str, on_input: Option<impl Fn(String) -> M + 'a>, on_submit: Option<M>) -> Element<'a, M> {
    let mut input = text_input(placeholder, value).padding([0.0, 12.0]).size(FS_UI).line_height(text::LineHeight::Absolute(INPUT_H.into())).style(style::input::default);
    if let Some(f) = on_input {
        input = input.on_input(f);
    }
    if let Some(m) = on_submit {
        input = input.on_submit(m);
    }
    input.width(Length::Fill).into()
}

/// A value in monospace on the field surface, as the website handle's record rows and addresses show.
pub fn code<'a, M: 'a>(value: impl text::IntoFragment<'a>) -> Element<'a, M> {
    container(text(value).size(FS_SM).font(fonts::MONO).style(style::text::strong))
        .padding([S1, S2])
        .width(Length::Fill)
        .style(|t: &iced::Theme| {
            let p = crate::ui::Palette::of(t);
            container::Style { background: Some(iced::Background::Color(p.input)), border: iced::border::rounded(crate::ui::tokens::R1), ..Default::default() }
        })
        .into()
}

/// A row of controls, 8 px apart, centred.
pub fn line<'a, M: 'a>(items: Vec<Element<'a, M>>) -> Element<'a, M> {
    iced::widget::Row::with_children(items).spacing(S2).align_y(Alignment::Center).into()
}

/// A labelled list surface (devices, guardians, inboxes): a panel with rows.
pub fn list<'a, M: 'a>(rows: Vec<Element<'a, M>>) -> Element<'a, M> {
    container(Column::with_children(rows).spacing(2)).padding(S2).width(Length::Fill).style(style::container::card).into()
}

/// A list row: a title, a muted second line, and the row's controls on the right.
pub fn list_row<'a, M: 'a>(title: impl text::IntoFragment<'a>, sub: impl text::IntoFragment<'a>, end: Vec<Element<'a, M>>) -> Element<'a, M> {
    let mut r = row![column![text(title).size(FS_BODY).style(style::text::strong), text(sub).size(FS_META).style(style::text::muted)].width(Length::Fill)]
        .spacing(S3)
        .align_y(Alignment::Center);
    r = r.extend(end);
    container(r).padding([S2, S2]).height(Length::Shrink).into()
}

/// A dropdown select: the anchor shows the chosen label; pressing it opens `menu` (when it is this select's).
pub fn select<'a, A: Clone + 'a, M: Clone + 'a>(
    icons: &Icons,
    label: impl text::IntoFragment<'a>,
    shown: impl text::IntoFragment<'a>,
    open: Option<&'a Menu<A>>,
    press: M,
    on: impl Fn(MenuMsg) -> M + Clone + 'a,
) -> Element<'a, M> {
    let anchor = button(
        row![text(shown).size(FS_UI).style(style::text::strong).width(Length::Fill), icons.themed(Icon::ChevronDown, ICON_SM, |p| p.muted)]
            .spacing(S2)
            .align_y(Alignment::Center),
    )
    .padding([6.0, S2])
    .width(Length::Fill)
    .style(style::button::outline)
    .on_press(press);
    let dropdown = menu::dropdown(anchor, open, icons, Placement::BELOW, on);
    column![text(label).size(FS_SM).style(style::text::muted), dropdown].spacing(S1).width(Length::Fill).into()
}

/// The entries of a select: one radio row per option, the chosen one marked.
pub fn options<A: Clone>(items: impl IntoIterator<Item = (String, A, bool)>) -> Menu<A> {
    Menu::new(items.into_iter().map(|(label, action, on)| Item::new(label, action).radio(on).into()).collect())
}
