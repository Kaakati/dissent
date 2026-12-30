//! Menus (`lib/menu.ts`, `menus/menu-items.tsx`): plain data the app builds, a small state machine for the highlight
//! and open submenus, and a view that shows it as a context menu (at the right-click) or a dropdown (below a button).
//!
//! ```ignore
//! // state:   menu: Option<(Target, Menu<Action>)>
//! // view:    menu::context(row, open.then_some(&menu), &icons, Msg::OpenMenu(target), Msg::Menu)
//! // update:  Msg::Menu(m) => match menu.update(m) { Outcome::Pick(action) => { close; run(action) }
//! //                                                  Outcome::Close => close, Outcome::Stay => {} }
//! ```
//!
//! Keys: Up/Down move (wrapping, skipping separators, headers and disabled rows), Home/End jump, Right or Enter on a
//! submenu row opens it, Left or Escape closes a submenu (Escape at the top closes the menu), Enter or Space picks.
//! Hovering a row highlights it and opens its submenu, as the web UI's menus do.

use iced::keyboard::{key::Named, Key, Modifiers};
use iced::widget::{button, column, container, mouse_area, row, rule, text, Space};
use iced::{border, Alignment, Background, Border, Element, Length, Theme};

use super::anchored::{Anchored, Placement};
use super::fonts;
use super::icons::{Icon, Icons};
use super::palette::Palette;
use super::style;
use super::tokens::{FS_META, FS_UI, MENU_PAD, MENU_W, S2};

/// The mark at the end of a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    None,
    Check(bool),
    Radio(bool),
}

/// A row: picking it yields `action`, or it opens `submenu`.
#[derive(Clone, Debug)]
pub struct Item<A> {
    pub label: String,
    pub icon: Option<Icon>,
    /// A second, smaller line under the label.
    pub sub: Option<String>,
    pub danger: bool,
    pub disabled: bool,
    pub mark: Mark,
    /// A presence glyph in the icon's place (the status menu's rows).
    pub presence: Option<dissent_core::Presence>,
    pub action: Option<A>,
    pub submenu: Vec<Entry<A>>,
}

impl<A> Item<A> {
    pub fn new(label: impl Into<String>, action: A) -> Self {
        Self {
            label: label.into(),
            icon: None,
            sub: None,
            danger: false,
            disabled: false,
            mark: Mark::None,
            presence: None,
            action: Some(action),
            submenu: Vec::new(),
        }
    }

    /// A row that opens `entries` beside itself.
    pub fn submenu(label: impl Into<String>, entries: Vec<Entry<A>>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            sub: None,
            danger: false,
            disabled: false,
            mark: Mark::None,
            presence: None,
            action: None,
            submenu: entries,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The presence glyph of a status, in the icon's place.
    pub fn presence(mut self, presence: dissent_core::Presence) -> Self {
        self.presence = Some(presence);
        self
    }

    pub fn subtitle(mut self, text: impl Into<String>) -> Self {
        self.sub = Some(text.into());
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A checkbox row.
    pub fn checked(mut self, on: bool) -> Self {
        self.mark = Mark::Check(on);
        self
    }

    /// A radio row.
    pub fn radio(mut self, on: bool) -> Self {
        self.mark = Mark::Radio(on);
        self
    }

    fn is_submenu(&self) -> bool {
        !self.submenu.is_empty()
    }
}

/// One entry of a menu.
#[derive(Clone, Debug)]
pub enum Entry<A> {
    Item(Item<A>),
    /// A heading the keys skip.
    Header(String),
    Separator,
}

impl<A> Entry<A> {
    pub fn header(text: impl Into<String>) -> Self {
        Entry::Header(text.into())
    }

    fn item(&self) -> Option<&Item<A>> {
        match self {
            Entry::Item(item) => Some(item),
            _ => None,
        }
    }

    /// Whether keys and hover can land on it.
    fn enabled(&self) -> bool {
        self.item().is_some_and(|i| !i.disabled)
    }
}

impl<A> From<Item<A>> for Entry<A> {
    fn from(item: Item<A>) -> Self {
        Entry::Item(item)
    }
}

/// A key the menu understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Home,
    End,
    Left,
    Right,
    Enter,
    Escape,
}

impl Nav {
    pub fn from_key(key: &Key, _modifiers: Modifiers) -> Option<Nav> {
        Some(match key {
            Key::Named(Named::ArrowUp) => Nav::Up,
            Key::Named(Named::ArrowDown) => Nav::Down,
            Key::Named(Named::Home) => Nav::Home,
            Key::Named(Named::End) => Nav::End,
            Key::Named(Named::ArrowLeft) => Nav::Left,
            Key::Named(Named::ArrowRight) => Nav::Right,
            Key::Named(Named::Enter | Named::Space) => Nav::Enter,
            Key::Named(Named::Escape) => Nav::Escape,
            _ => return None,
        })
    }
}

/// What the menu's view sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuMsg {
    Hover { level: usize, index: usize },
    Press { level: usize, index: usize },
    Key(Nav),
    Dismiss,
}

/// What the app does after [`Menu::update`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome<A> {
    Stay,
    Close,
    Pick(A),
}

/// An open menu: its entries, the highlighted row of each open level and which level has the keys.
#[derive(Clone, Debug)]
pub struct Menu<A> {
    pub entries: Vec<Entry<A>>,
    /// `path[k]` is the highlighted row of level `k`; level `k + 1`, when present, is that row's submenu.
    path: Vec<Option<usize>>,
    focus: usize,
    /// Where a context menu opens: the right-click's offset from its widget (from [`context`]'s `open`).
    pub at: Option<iced::Vector>,
}

impl<A: Clone> Menu<A> {
    pub fn new(entries: Vec<Entry<A>>) -> Self {
        Self { entries, path: vec![None], focus: 0, at: None }
    }

    /// Opens at `offset` from the widget's top-left corner (what [`context`]'s `open` received).
    pub fn at(mut self, offset: iced::Vector) -> Self {
        self.at = Some(offset);
        self
    }

    /// The entries of open level `level`.
    pub fn level(&self, level: usize) -> &[Entry<A>] {
        let mut entries = self.entries.as_slice();
        for k in 0..level {
            match self.path.get(k).copied().flatten().and_then(|i| entries.get(i)).and_then(Entry::item) {
                Some(item) => entries = &item.submenu,
                None => return &[],
            }
        }
        entries
    }

    /// How many levels show (1 + open submenus).
    pub fn depth(&self) -> usize {
        self.path.len()
    }

    pub fn highlighted(&self, level: usize) -> Option<usize> {
        self.path.get(level).copied().flatten()
    }

    /// The level that has the keys.
    pub fn focus(&self) -> usize {
        self.focus
    }

    fn set(&mut self, level: usize, index: Option<usize>) {
        self.path.truncate(level + 1);
        self.path[level] = index;
        self.focus = level;
    }

    /// Opens the submenu of the highlighted row at `level`, if it has one; `enter` moves the keys into it.
    fn open(&mut self, level: usize, enter: bool) -> bool {
        let Some(i) = self.highlighted(level) else { return false };
        let has = self.level(level).get(i).and_then(Entry::item).is_some_and(|it| it.is_submenu() && !it.disabled);
        if !has {
            return false;
        }
        self.path.truncate(level + 1);
        let first = if enter { next(self.level(level + 1), None, true) } else { None };
        self.path.push(first);
        if enter {
            self.focus = level + 1;
        }
        true
    }

    pub fn update(&mut self, msg: MenuMsg) -> Outcome<A> {
        match msg {
            MenuMsg::Dismiss => Outcome::Close,
            MenuMsg::Hover { level, index } => {
                if level < self.path.len() && self.level(level).get(index).is_some_and(Entry::enabled) {
                    self.set(level, Some(index));
                    self.open(level, false);
                }
                Outcome::Stay
            }
            MenuMsg::Press { level, index } => {
                if level >= self.path.len() || !self.level(level).get(index).is_some_and(Entry::enabled) {
                    return Outcome::Stay;
                }
                self.set(level, Some(index));
                self.activate(level)
            }
            MenuMsg::Key(nav) => self.key(nav),
        }
    }

    fn activate(&mut self, level: usize) -> Outcome<A> {
        if self.open(level, true) {
            return Outcome::Stay;
        }
        match self.highlighted(level).and_then(|i| self.level(level).get(i)).and_then(Entry::item) {
            Some(Item { action: Some(action), disabled: false, .. }) => Outcome::Pick(action.clone()),
            _ => Outcome::Stay,
        }
    }

    pub fn key(&mut self, nav: Nav) -> Outcome<A> {
        let level = self.focus;
        let current = self.highlighted(level);
        match nav {
            Nav::Down | Nav::Up | Nav::Home | Nav::End => {
                let entries = self.level(level);
                let to = match nav {
                    Nav::Down => next(entries, current, true),
                    Nav::Up => next(entries, current, false),
                    Nav::Home => next(entries, None, true),
                    _ => next(entries, None, false),
                };
                self.set(level, to.or(current));
                Outcome::Stay
            }
            Nav::Right => {
                self.open(level, true);
                Outcome::Stay
            }
            Nav::Enter => self.activate(level),
            Nav::Left | Nav::Escape if level > 0 => {
                self.path.truncate(level);
                self.focus = level - 1;
                Outcome::Stay
            }
            Nav::Left => Outcome::Stay,
            Nav::Escape => Outcome::Close,
        }
    }
}

/// The next row keys can land on after `from` (or the first/last when `from` is `None`), wrapping round.
fn next<A>(entries: &[Entry<A>], from: Option<usize>, down: bool) -> Option<usize> {
    let n = entries.len();
    if n == 0 {
        return None;
    }
    let start = match (from, down) {
        (None, true) => n - 1,
        (None, false) => 0,
        (Some(i), _) => i,
    };
    (1..=n)
        .map(|step| if down { (start + step) % n } else { (start + n - step % n) % n })
        .find(|&i| entries[i].enabled())
}

// ---- view ----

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
                        container::Style {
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
                    .style(|theme: &Theme| container::Style {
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
                        container::Style {
                            border: Border { color: if on { p.accent } else { p.muted }, width: 2.0, radius: (size / 2.0).into() },
                            ..Default::default()
                        }
                    })
                    .into(),
            )
        }
    }
}

fn row_view<'a, A, M: Clone + 'a>(
    item: &'a Item<A>,
    level: usize,
    index: usize,
    highlighted: bool,
    icons: &Icons,
    on: &(impl Fn(MenuMsg) -> M + 'a),
) -> Element<'a, M> {
    let danger = item.danger;
    let fg = move |p: &Palette| match (highlighted, danger) {
        (true, _) => p.on_accent,
        (false, true) => p.danger_text,
        (false, false) => p.text,
    };
    let mut line = row![].spacing(10).align_y(Alignment::Center);
    if let Some(i) = item.icon {
        line = line.push(icons.themed(i, 16.0, fg).opacity(if item.disabled { 0.5_f32 } else { 1.0 }));
    }
    if let Some(p) = item.presence {
        // `size-2.5`, each state with its own shape.
        line = line.push(super::avatar::presence_dot(p, 10.0, 0.0, None));
    }
    // The room the label has in a panel: the panel less its padding, the row's, and each glyph beside the label. A
    // longer label or second line is cut with "…" and clipped, never run under the chevron or the radio.
    let beside = [item.icon.is_some() || item.presence.is_some(), item.is_submenu(), item.mark != Mark::None].iter().filter(|b| **b).count() as f32;
    let room = MENU_W - 2.0 * MENU_PAD - 2.0 * S2 - beside * 26.0;
    let label = text(super::ellipsize(&item.label, FS_UI, room)).size(FS_UI).font(fonts::MEDIUM).wrapping(text::Wrapping::None);
    let labels: Element<'a, M> = match &item.sub {
        Some(sub) => column![
            label,
            text(super::ellipsize(sub, FS_META, room)).size(FS_META).wrapping(text::Wrapping::None).style(move |theme: &Theme| {
                let p = Palette::of(theme);
                text::Style { color: Some(if highlighted { p.on_accent.scale_alpha(0.8) } else { p.muted }) }
            })
        ]
        .into(),
        None => label.into(),
    };
    line = line.push(container(labels).width(Length::Fill).clip(true));
    if item.is_submenu() {
        line = line.push(icons.themed(Icon::ChevronRight, 16.0, fg));
    }
    if let Some(m) = mark(item.mark, icons) {
        line = line.push(m);
    }
    let press = (!item.disabled).then(|| on(MenuMsg::Press { level, index }));
    let body = button(line)
        .on_press_maybe(press)
        .width(Length::Fill)
        .height(Length::Shrink)
        .padding([6.0, S2])
        .style(style::button::menu_row(highlighted, danger));
    if item.disabled {
        body.into()
    } else {
        mouse_area(body).on_enter(on(MenuMsg::Hover { level, index })).into()
    }
}

/// The rows of level `level` of `menu`, as its panel lays them out: for a panel of one's own that keeps the row
/// order (the submenus open beside row `i` of the panel's container → column).
pub fn rows<'a, A, M: Clone + 'a>(menu: &'a Menu<A>, level: usize, icons: &Icons, on: impl Fn(MenuMsg) -> M + 'a) -> Vec<Element<'a, M>>
where
    A: Clone,
{
    menu.level(level)
        .iter()
        .enumerate()
        .map(|(index, entry)| match entry {
            Entry::Item(item) => row_view(item, level, index, menu.highlighted(level) == Some(index), icons, &on),
            Entry::Header(h) => container(text(h.as_str()).size(FS_UI).font(fonts::MEDIUM).style(style::text::body)).padding(S2).into(),
            Entry::Separator => container(rule::horizontal(1).style(style::rule::menu)).padding([4.0, 0.0]).into(),
        })
        .collect()
}

/// The panels of `menu`, each paired with the row of the panel before it that it opens from.
pub fn panels<'a, A, M: Clone + 'a>(
    menu: &'a Menu<A>,
    icons: &Icons,
    on: impl Fn(MenuMsg) -> M + 'a,
) -> Vec<(Element<'a, M>, Option<usize>)>
where
    A: Clone,
{
    (0..menu.depth())
        .map(|level| {
            let rows = menu.level(level).iter().enumerate().map(|(index, entry)| match entry {
                Entry::Item(item) => row_view(item, level, index, menu.highlighted(level) == Some(index), icons, &on),
                Entry::Header(h) => container(text(h.as_str()).size(FS_UI).font(fonts::MEDIUM).style(style::text::body)).padding(S2).into(),
                Entry::Separator => container(rule::horizontal(1).style(style::rule::menu)).padding([4.0, 0.0]).into(),
            });
            let panel = container(column(rows)).width(MENU_W).padding(MENU_PAD).style(style::container::menu).into();
            (panel, level.checked_sub(1).and_then(|parent| menu.highlighted(parent)))
        })
        .collect()
}

/// `content` with `menu` open at the right-click (a context menu). A right-click calls `open` with its offset from
/// the content's top-left corner: build the menu with [`Menu::at`] of it.
pub fn context<'a, A: Clone, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    menu: Option<&'a Menu<A>>,
    icons: &Icons,
    open: impl Fn(iced::Vector) -> M + 'a,
    on: impl Fn(MenuMsg) -> M + Clone + 'a,
) -> Element<'a, M> {
    let placement = menu.and_then(|m| m.at).map_or(Placement::Cursor, Placement::Offset);
    attach(content, menu, icons, on).placement(placement).on_context(open).into()
}

/// `anchor` (say, a "more" button) with `menu` open under it.
pub fn dropdown<'a, A: Clone, M: Clone + 'a>(
    anchor: impl Into<Element<'a, M>>,
    menu: Option<&'a Menu<A>>,
    icons: &Icons,
    placement: Placement,
    on: impl Fn(MenuMsg) -> M + Clone + 'a,
) -> Element<'a, M> {
    attach(anchor, menu, icons, on).placement(placement).into()
}

fn attach<'a, A: Clone, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    menu: Option<&'a Menu<A>>,
    icons: &Icons,
    on: impl Fn(MenuMsg) -> M + Clone + 'a,
) -> Anchored<'a, M> {
    let anchored = Anchored::new(content).on_dismiss(on(MenuMsg::Dismiss));
    match menu {
        Some(menu) => {
            let keys = on.clone();
            anchored
                .panels(panels(menu, icons, on))
                .on_key(move |key, modifiers| Nav::from_key(key, modifiers).map(|n| keys(MenuMsg::Key(n))))
        }
        None => anchored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum A {
        Read,
        Invite,
        Mute(u32),
        Leave,
    }

    fn sample() -> Menu<A> {
        Menu::new(vec![
            Entry::header("Book Club"),
            Item::new("Mark As Read", A::Read).into(),
            Item::new("Invite", A::Invite).disabled(true).into(),
            Entry::Separator,
            Item::submenu(
                "Mute",
                vec![Item::new("15 minutes", A::Mute(15)).into(), Entry::Separator, Item::new("1 hour", A::Mute(60)).into()],
            )
            .into(),
            Item::new("Leave Server", A::Leave).danger().into(),
        ])
    }

    #[test]
    fn arrows_skip_headers_separators_and_disabled_rows_and_wrap() {
        let mut m = sample();
        m.key(Nav::Down);
        assert_eq!(m.highlighted(0), Some(1), "first enabled row, past the header");
        m.key(Nav::Down);
        assert_eq!(m.highlighted(0), Some(4), "past the disabled row and the separator");
        m.key(Nav::Down);
        assert_eq!(m.highlighted(0), Some(5));
        m.key(Nav::Down);
        assert_eq!(m.highlighted(0), Some(1), "wraps round");
        m.key(Nav::Up);
        assert_eq!(m.highlighted(0), Some(5), "wraps back");
        m.key(Nav::Home);
        assert_eq!(m.highlighted(0), Some(1));
        m.key(Nav::End);
        assert_eq!(m.highlighted(0), Some(5));
    }

    #[test]
    fn right_enters_a_submenu_left_and_escape_leave_it_and_escape_at_the_top_closes() {
        let mut m = sample();
        m.key(Nav::Down);
        m.key(Nav::Down);
        assert_eq!(m.key(Nav::Right), Outcome::Stay);
        assert_eq!((m.depth(), m.focus(), m.highlighted(1)), (2, 1, Some(0)), "the submenu opens with its first row");
        m.key(Nav::Down);
        assert_eq!(m.highlighted(1), Some(2), "skips the submenu's separator");
        assert_eq!(m.key(Nav::Enter), Outcome::Pick(A::Mute(60)));
        assert_eq!(m.key(Nav::Left), Outcome::Stay);
        assert_eq!((m.depth(), m.focus(), m.highlighted(0)), (1, 0, Some(4)), "back on the row that opened it");
        m.key(Nav::Right);
        assert_eq!(m.key(Nav::Escape), Outcome::Stay, "Escape first closes the submenu");
        assert_eq!(m.depth(), 1);
        assert_eq!(m.key(Nav::Escape), Outcome::Close);
    }

    #[test]
    fn enter_picks_and_right_on_a_plain_row_does_nothing() {
        let mut m = sample();
        m.key(Nav::Down);
        assert_eq!(m.key(Nav::Right), Outcome::Stay);
        assert_eq!(m.depth(), 1);
        assert_eq!(m.key(Nav::Enter), Outcome::Pick(A::Read));
    }

    #[test]
    fn hover_highlights_and_opens_submenus_and_disabled_rows_ignore_the_pointer() {
        let mut m = sample();
        m.update(MenuMsg::Hover { level: 0, index: 2 });
        assert_eq!(m.highlighted(0), None, "disabled rows are not highlighted");
        assert_eq!(m.update(MenuMsg::Press { level: 0, index: 2 }), Outcome::Stay, "nor picked");
        m.update(MenuMsg::Hover { level: 0, index: 4 });
        assert_eq!((m.depth(), m.focus()), (2, 0), "the submenu shows; the keys stay on its row");
        assert_eq!(m.update(MenuMsg::Press { level: 1, index: 0 }), Outcome::Pick(A::Mute(15)));
        m.update(MenuMsg::Hover { level: 0, index: 5 });
        assert_eq!(m.depth(), 1, "hovering another row closes the submenu");
        assert_eq!(m.update(MenuMsg::Press { level: 0, index: 5 }), Outcome::Pick(A::Leave));
        assert_eq!(m.update(MenuMsg::Dismiss), Outcome::Close);
    }

    #[test]
    fn stale_messages_for_closed_levels_are_ignored() {
        let mut m = sample();
        assert_eq!(m.update(MenuMsg::Press { level: 1, index: 0 }), Outcome::Stay);
        m.update(MenuMsg::Hover { level: 3, index: 0 });
        assert_eq!(m.depth(), 1);
    }

    #[test]
    fn a_menu_with_nothing_enabled_keeps_no_highlight() {
        let mut m: Menu<A> = Menu::new(vec![Entry::header("Nothing"), Entry::Separator, Item::new("x", A::Read).disabled(true).into()]);
        m.key(Nav::Down);
        assert_eq!(m.highlighted(0), None);
        assert_eq!(m.key(Nav::Enter), Outcome::Stay);
    }

    #[test]
    fn keys_map_to_navigation() {
        let none = Modifiers::empty();
        assert_eq!(Nav::from_key(&Key::Named(Named::ArrowDown), none), Some(Nav::Down));
        assert_eq!(Nav::from_key(&Key::Named(Named::Space), none), Some(Nav::Enter));
        assert_eq!(Nav::from_key(&Key::Character("a".into()), none), None);
    }
}
