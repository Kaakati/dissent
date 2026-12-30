//! The pieces every settings page is built from (`settings/settings-ui.tsx`): a block with its small uppercase title
//! under a divider, the hint line, checkbox and radio rows, buttons, fields and a select (a kit dropdown).

use iced::widget::{column, container, row, text, Column, Space};
use iced::{Alignment, Element, Length};

use crate::ui::atoms::{self, btn_compact, btn_compact_icon, dropdown_box, icon_button, input, lh, mono, muted, overline, tip, ButtonKind, TipPosition};
use crate::ui::icons::{Icon, Icons};
use crate::ui::menu::{self, Item, Menu, MenuMsg};
use crate::ui::tokens::{FS_BODY, FS_META, FS_SM, S1, S2, S3, S6};
use crate::ui::{fonts, separator, style, Placement};

pub use crate::ui::molecules::{check_row, radio_row, radio_row_with as radio_with};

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
    overline(title).into()
}

/// The muted hint under a control.
pub fn hint<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    muted(line).into()
}

/// A muted paragraph at body size (`<p className="text-muted-foreground">`).
pub fn para<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line).size(FS_BODY).line_height(lh(22.0)).style(style::text::muted).into()
}

/// A hint in the warning colour.
pub fn warn<'a, M: 'a>(line: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(line).size(FS_SM).style(style::text::warn).into()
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
    check_row(label, on, enabled.then_some(toggle))
}

/// Button kinds the pages use.
pub type Kind = ButtonKind;

/// A labelled button, optionally with an icon (the React `Button` at its default size). `None` disables it.
pub fn btn<'a, M: Clone + 'a>(icons: &Icons, icon: Option<Icon>, label: impl text::IntoFragment<'a>, kind: Kind, press: Option<M>) -> Element<'a, M> {
    match icon {
        Some(i) => atoms::btn_icon(icons, i, label, press, kind).into(),
        None => atoms::btn(label, press, kind).into(),
    }
}

/// A small outline button (`variant="outline" size="sm"`): 36 px high, 14 px sides, a medium 13 px label.
pub fn btn_sm<'a, M: Clone + 'a>(icons: &Icons, icon: Option<Icon>, label: impl text::IntoFragment<'a>, press: Option<M>) -> Element<'a, M> {
    match icon {
        Some(i) => btn_compact_icon(icons, i, label, press, ButtonKind::Outline).into(),
        None => btn_compact(label, press, ButtonKind::Outline).into(),
    }
}

/// A square icon button with a label for assistive tech and tests (shown as a tooltip).
pub fn icon_btn<'a, M: Clone + 'a>(icons: &Icons, icon: Icon, label: &'a str, press: Option<M>) -> Element<'a, M> {
    tip(icon_button(icons, icon, press, ButtonKind::Icon), label, TipPosition::Top)
}

/// A one-line field. `on_submit` runs on Enter.
pub fn field<'a, M: Clone + 'a>(placeholder: &str, value: &str, on_input: Option<impl Fn(String) -> M + 'a>, on_submit: Option<M>) -> Element<'a, M> {
    let mut field = input(placeholder, value);
    if let Some(f) = on_input {
        field = field.on_input(f);
    }
    if let Some(m) = on_submit {
        field = field.on_submit(m);
    }
    field.width(Length::Fill).into()
}

/// A value in monospace on the field surface, as the website handle's record rows and addresses show.
pub fn code<'a, M: 'a>(value: impl text::IntoFragment<'a>) -> Element<'a, M> {
    container(mono(value).size(FS_SM).style(style::text::strong)).padding([S1, S2]).width(Length::Fill).style(style::container::patch(|p| p.input, crate::ui::tokens::R1)).into()
}

/// A row of controls, 8 px apart, centred.
pub fn line<'a, M: 'a>(items: Vec<Element<'a, M>>) -> Element<'a, M> {
    iced::widget::Row::with_children(items).spacing(S2).align_y(Alignment::Center).into()
}

/// A list surface (devices, guardians, inboxes): the bordered panel, 8 px in, rows 2 px apart.
pub fn list<'a, M: 'a>(rows: Vec<Element<'a, M>>) -> Element<'a, M> {
    container(Column::with_children(rows).spacing(2)).padding(S2).width(Length::Fill).style(style::container::panel_row).into()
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
    column![muted(label), dropdown].spacing(S1).width(Length::Fill).into()
}

/// The select box alone, its menu dropping below it.
pub fn select_box<'a, A: Clone + 'a, M: Clone + 'a>(
    icons: &Icons,
    shown: impl text::IntoFragment<'a>,
    open: Option<&'a Menu<A>>,
    press: M,
    on: impl Fn(MenuMsg) -> M + Clone + 'a,
    width: Length,
) -> Element<'a, M> {
    menu::dropdown(dropdown_box(icons, shown, press, width), open, icons, Placement::BELOW, on)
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
