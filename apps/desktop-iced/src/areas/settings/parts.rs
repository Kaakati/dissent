//! The pieces every settings page is built from (`settings/settings-ui.tsx`): a block with its small uppercase title
//! under a divider, the hint line, checkbox and radio rows, buttons, fields and a select (a kit dropdown).

use iced::widget::{button, checkbox, column, container, mouse_area, radio, row, text, text_input, Column, Space};
use iced::{Alignment, Element, Length};

use crate::ui::icons::{Icon, Icons};
use crate::ui::menu::{self, Item, Menu, MenuMsg};
use crate::ui::tokens::{BTN_H, BTN_SM_H, FS_BODY, FS_META, FS_SM, FS_UI, ICON_SM, INPUT_H, S1, S2, S3, S5, S6};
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

/// Blocks one after another, each after the first under a divider with room above, as a page's `flex flex-col`
/// stacks them (no gap: the divider sits right under the last row of the block before).
pub fn blocks<'a, M: 'a>(parts: Vec<(Option<&'a str>, Vec<Element<'a, M>>)>) -> Element<'a, M> {
    page(parts.into_iter().map(|(t, rows)| Part::Block(t, rows)).collect(), 0.0)
}

/// One piece of a page: a block (`<Block>`: a divider unless it comes first, its title, rows 12 px apart) or a group of
/// radios under a legend (`<Choices>`: 12 px above, no divider, rows 10 px apart).
pub enum Part<'a, M> {
    Block(Option<&'a str>, Vec<Element<'a, M>>),
    Choices(&'a str, Vec<Element<'a, M>>),
}

/// The parts of a page, `gap` apart (0 for most pages, 24 for those that space their blocks, `gap-s-6`).
pub fn page<'a, M: 'a>(parts: Vec<Part<'a, M>>, gap: f32) -> Element<'a, M> {
    let mut col = Column::new().spacing(gap).width(Length::Fill);
    for (i, part) in parts.into_iter().enumerate() {
        col = col.push(match part {
            Part::Block(title, rows) => block(title, i == 0, rows),
            Part::Choices(legend, rows) => choices(legend, rows),
        });
    }
    col.into()
}

/// A group of radios under its legend (`<Choices>`): 12 px above it, the rows 10 px apart.
pub fn choices<'a, M: 'a>(legend: &'a str, rows: Vec<Element<'a, M>>) -> Element<'a, M> {
    let col = Column::new().spacing(10).width(Length::Fill).push(heading(legend)).extend(rows);
    container(col).padding(iced::Padding { top: S3, ..Default::default() }).into()
}

/// The small uppercase title of a block or a group of radios.
pub fn heading<'a, M: 'a>(title: &'a str) -> Element<'a, M> {
    text(title.to_uppercase()).size(FS_META).line_height(text::LineHeight::Absolute(16.into())).font(fonts::SEMIBOLD).style(style::text::muted).into()
}

/// The muted hint under a control.
pub fn hint<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line).size(FS_SM).line_height(text::LineHeight::Absolute(19.into())).style(style::text::muted).into()
}

/// A muted paragraph at body size (`<p className="text-muted-foreground">`).
pub fn para<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line).size(FS_BODY).line_height(text::LineHeight::Absolute(22.into())).style(style::text::muted).into()
}

/// The bordered panel surface lists and notes sit on (`rounded-lg border border-border bg-panel`).
pub fn panel_style(t: &iced::Theme) -> container::Style {
    let p = crate::ui::Palette::of(t);
    container::Style {
        background: Some(iced::Background::Color(p.panel)),
        border: iced::Border { color: p.border, width: 1.0, radius: crate::ui::tokens::R2.into() },
        ..Default::default()
    }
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
            .style(native_check),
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
    let circle = radio("", value, selected, { let msg = msg.clone(); move |_| msg }).size(20).spacing(0).style(native_radio);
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
    let circle = radio("", value, selected, { let msg = msg.clone(); move |_| msg }).size(20).spacing(0).style(native_radio);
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

/// A labelled button, optionally with an icon (the React `Button` at its default size: 40 px high, 20 px sides, a 13 px
/// label, semibold on a fill and medium on an outline or ghost). `None` disables it.
pub fn btn<'a, M: Clone + 'a>(icons: &Icons, icon: Option<Icon>, label: impl text::IntoFragment<'a>, kind: Kind, press: Option<M>) -> Element<'a, M> {
    let danger = kind == Kind::DangerOutline;
    let mut line = row![].spacing(S2).align_y(Alignment::Center);
    if let Some(i) = icon {
        line = line.push(icons.themed(i, ICON_SM, move |p| if danger { p.danger_text } else if kind == Kind::Ghost { p.muted } else { p.text_strong }));
    }
    let weight = match kind {
        Kind::Primary | Kind::Secondary => fonts::SEMIBOLD,
        Kind::Outline | Kind::DangerOutline | Kind::Ghost => fonts::MEDIUM,
    };
    let label = text(label).size(FS_SM).font(weight);
    line = line.push(if danger { label.style(style::text::danger) } else { label });
    let inner = container(line).height(Length::Fill).align_y(Alignment::Center);
    let styled = button(inner).padding([0.0, S5]).height(BTN_H).on_press_maybe(press);
    match kind {
        Kind::Primary => styled.style(style::button::primary),
        Kind::Outline => styled.style(style::button::outline),
        Kind::DangerOutline => styled.style(danger_outline),
        Kind::Secondary => styled.style(style::button::secondary),
        Kind::Ghost => styled.style(style::button::ghost),
    }
    .into()
}

/// A small outline button (`variant="outline" size="sm"`): 36 px high, 14 px sides, a medium 13 px label.
pub fn btn_sm<'a, M: Clone + 'a>(icons: &Icons, icon: Option<Icon>, label: impl text::IntoFragment<'a>, press: Option<M>) -> Element<'a, M> {
    let mut line = row![].spacing(S2).align_y(Alignment::Center);
    if let Some(i) = icon {
        line = line.push(icons.themed(i, ICON_SM, |p| p.text_strong));
    }
    line = line.push(text(label).size(FS_SM).font(fonts::MEDIUM));
    button(container(line).height(Length::Fill).align_y(Alignment::Center))
        .padding([0.0, 14.0])
        .height(BTN_SM_H)
        .on_press_maybe(press)
        .style(style::button::outline)
        .into()
}

/// The outline in the danger colour: a danger edge and label, the danger tint on hover.
fn danger_outline(t: &iced::Theme, status: button::Status) -> button::Style {
    let p = crate::ui::Palette::of(t);
    let mut st = style::button::outline(t, status);
    st.border.color = p.danger_text;
    st.text_color = p.danger_text;
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        st.background = Some(iced::Background::Color(p.danger_tint));
    }
    st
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

/// A list surface (devices, guardians, inboxes): the bordered panel, 8 px in, rows 2 px apart.
pub fn list<'a, M: 'a>(rows: Vec<Element<'a, M>>) -> Element<'a, M> {
    container(Column::with_children(rows).spacing(2)).padding(S2).width(Length::Fill).style(panel_style).into()
}

/// A list row, at least 56 px high: a title, a muted second line, and the row's controls on the right.
pub fn list_row<'a, M: 'a>(title: impl text::IntoFragment<'a>, sub: impl text::IntoFragment<'a>, end: Vec<Element<'a, M>>) -> Element<'a, M> {
    let mut r = row![column![text(title).size(FS_BODY).style(style::text::strong), text(sub).size(FS_META).style(style::text::muted)].width(Length::Fill)]
        .spacing(S3)
        .align_y(Alignment::Center);
    r = r.extend(end);
    container(r).padding([S1, S2]).height(Length::Shrink).center_y(56).into()
}

/// A bulleted list in hint text (`list-disc pl-5 gap-1`).
pub fn bullets<'a, M: 'a>(items: Vec<&'a str>) -> Element<'a, M> {
    let rows = items.into_iter().map(|t| row![container(hint("•")).width(14), hint(t)].into());
    container(Column::with_children(rows).spacing(S1)).padding(iced::Padding { left: 6.0, ..Default::default() }).into()
}

/// A dropdown select under its muted label (`<label>` + `<select>`): the box shows the chosen label; pressing it opens
/// `menu` (when it is this select's). An empty label leaves the label line out.
pub fn select<'a, A: Clone + 'a, M: Clone + 'a>(
    icons: &Icons,
    label: &'a str,
    shown: impl text::IntoFragment<'a>,
    open: Option<&'a Menu<A>>,
    press: M,
    on: impl Fn(MenuMsg) -> M + Clone + 'a,
) -> Element<'a, M> {
    let dropdown = select_box(icons, shown, open, press, on, Length::Fill);
    if label.is_empty() {
        return dropdown;
    }
    column![text(label).size(FS_SM).line_height(text::LineHeight::Absolute(19.into())).style(style::text::muted), dropdown]
        .spacing(S1)
        .width(Length::Fill)
        .into()
}

/// The select box alone: at least 32 px high on the field surface, 8 px in, the chevron at the end.
pub fn select_box<'a, A: Clone + 'a, M: Clone + 'a>(
    icons: &Icons,
    shown: impl text::IntoFragment<'a>,
    open: Option<&'a Menu<A>>,
    press: M,
    on: impl Fn(MenuMsg) -> M + Clone + 'a,
    width: Length,
) -> Element<'a, M> {
    let fill = width == Length::Fill;
    let words = text(shown).size(FS_UI).style(style::text::strong);
    let inner = row![if fill { words.width(Length::Fill) } else { words }, icons.themed(Icon::ChevronDown, ICON_SM, |p| p.text_strong)]
        .spacing(S3)
        .align_y(Alignment::Center);
    let anchor = button(container(inner).height(Length::Fill).align_y(Alignment::Center))
        .padding([0.0, S2 + 4.0])
        .height(32)
        .width(width)
        .style(select_style)
        .on_press(press);
    menu::dropdown(anchor, open, icons, Placement::BELOW, on)
}

/// The select's box: the field fill and edge, 8 px radius.
fn select_style(t: &iced::Theme, status: button::Status) -> button::Style {
    let p = crate::ui::Palette::of(t);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(iced::Background::Color(p.input)),
        text_color: p.text_strong,
        border: iced::Border { color: if hovered { p.border_strong } else { p.input_border }, width: 1.0, radius: crate::ui::tokens::R2.into() },
        ..Default::default()
    }
}

/// A labelled slider row (`VolumeRow`, the sounds' Level): the label at body size, the slider at most 260 px, the value
/// in small monospace, right-aligned in 48 px. One row at least 32 px high.
pub fn level_row<'a, M: 'a>(label: &'a str, slider: impl Into<Element<'a, M>>, value: String) -> Element<'a, M> {
    row![
        text(label).size(FS_BODY).style(style::text::strong),
        container(slider).width(260),
        text(value).size(FS_META).font(fonts::MONO).style(style::text::strong).width(48).align_x(iced::alignment::Horizontal::Right),
    ]
    .spacing(S3)
    .height(32)
    .align_y(Alignment::Center)
    .into()
}

/// The entries of a select: one radio row per option, the chosen one marked.
pub fn options<A: Clone>(items: impl IntoIterator<Item = (String, A, bool)>) -> Menu<A> {
    Menu::new(items.into_iter().map(|(label, action, on)| Item::new(label, action).radio(on).into()).collect())
}

/// The unchecked fill and edge of the web UI's native boxes and radios (Chromium's dark controls).
const NATIVE_FILL: iced::Color = iced::Color::from_rgb8(59, 59, 59);
const NATIVE_EDGE: iced::Color = iced::Color::from_rgb8(107, 107, 107);

/// A checkbox as the web UI's native one with `accent-color`: a grey filled box, accent with a white tick when on.
pub fn native_check(t: &iced::Theme, status: checkbox::Status) -> checkbox::Style {
    let p = crate::ui::Palette::of(t);
    let (on, hovered, disabled) = match status {
        checkbox::Status::Active { is_checked } => (is_checked, false, false),
        checkbox::Status::Hovered { is_checked } => (is_checked, true, false),
        checkbox::Status::Disabled { is_checked } => (is_checked, false, true),
    };
    let alpha = |c: iced::Color| if disabled { c.scale_alpha(0.5) } else { c };
    let fill = if on { if hovered { p.accent_hover } else { p.accent } } else { NATIVE_FILL };
    checkbox::Style {
        background: iced::Background::Color(alpha(fill)),
        icon_color: alpha(iced::Color::WHITE),
        border: iced::Border { color: alpha(if on { fill } else if hovered { p.muted } else { NATIVE_EDGE }), width: 1.0, radius: 3.0.into() },
        text_color: Some(alpha(p.text_strong)),
    }
}

/// A radio as the web UI's native one: a grey filled disc; when chosen an accent ring, a white gap and an accent dot.
pub fn native_radio(t: &iced::Theme, status: radio::Status) -> radio::Style {
    let p = crate::ui::Palette::of(t);
    let (on, hovered) = match status {
        radio::Status::Active { is_selected } => (is_selected, false),
        radio::Status::Hovered { is_selected } => (is_selected, true),
    };
    radio::Style {
        background: iced::Background::Color(if on { iced::Color::WHITE } else { NATIVE_FILL }),
        dot_color: p.accent,
        border_width: if on { 1.5 } else { 1.0 },
        border_color: if on { p.accent } else if hovered { p.muted } else { NATIVE_EDGE },
        text_color: Some(p.text_strong),
    }
}
