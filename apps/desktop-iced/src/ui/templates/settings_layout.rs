//! Templates: the two settings frames. [`settings_window`] is the app's Settings (`settings/settings-page.tsx`): the
//! section list on the left, the open page (at most 740 px wide), the round close button with its ESC label.
//! [`section_settings`] is Server and Channel Settings: the section list at the sidebar's width, the section on the
//! right under an outline close button, an optional bar at the foot, Escape closes. No content of their own.

use iced::widget::{column, container, row, scrollable, text, Column, Space};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::atoms::{button_with, scroll, ButtonKind};
use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::layer;
use crate::ui::style;
use crate::ui::tokens::{FS_META, S10, S2, S3, S4, S6, S8, SIDEBAR_W};

/// The Settings page column's widest.
pub const PAGE_MAX_W: f32 = 740.0;
/// The Settings section list's width, right-aligned in its column.
pub const NAV_W: f32 = 232.0;
/// The nav column and the page column share the window as the web UI's 560 px and the rest do at 1600 px wide.
const NAV_PORTION: u16 = 70;
const PAGE_PORTION: u16 = 123;
/// The space above the search field, the title and the close button (`pt-[60px]`).
const TOP: f32 = 60.0;
/// The round close button's side and glyph.
const CLOSE: f32 = 40.0;
const CLOSE_GLYPH: f32 = 18.0;

/// The Settings window: `nav` (the search and the section rows) on the sidebar fill, the page's `title` over its
/// `body` (24 px apart) on the chat fill, and the close button that sends `on_close`, all on the rail fill.
pub fn settings_window<'a, M: Clone + 'a>(icons: &Icons, nav: Column<'a, M>, title: Element<'a, M>, body: Element<'a, M>, on_close: M) -> Element<'a, M> {
    let list = container(nav.width(NAV_W)).width(Length::Fill).align_x(Alignment::End).padding(Padding { top: TOP, right: S4, bottom: S6, left: S4 });
    let nav = container(scroll(list)).width(Length::FillPortion(NAV_PORTION)).height(Length::Fill).style(style::container::fill_of(|p| p.sidebar));
    let padded = container(column![title, body].spacing(S6).max_width(PAGE_MAX_W)).width(Length::Fill).padding(Padding { top: TOP, right: S10, bottom: S10, left: S10 });
    let content = container(scroll(padded)).width(Length::FillPortion(PAGE_PORTION)).height(Length::Fill).style(style::container::fill_of(|p| p.chat));
    let glyph = container(icons.themed(Icon::X, CLOSE_GLYPH, |p| p.muted)).center(Length::Fill);
    let x = button_with(glyph, ButtonKind::Bare).width(CLOSE).height(CLOSE).padding(0).style(style::button::close_ring).on_press(on_close);
    let close = container(column![x, text("ESC").size(FS_META).font(fonts::SEMIBOLD).style(style::text::muted)].spacing(6).align_x(Alignment::Center))
        .padding(Padding { top: TOP, right: S4, bottom: 0.0, left: 0.0 });
    container(row![nav, content, close].height(Length::Fill)).width(Length::Fill).height(Length::Fill).style(style::container::fill_of(|p| p.rail)).into()
}

/// Server or Channel Settings: `nav` (its headings and rows, 2 px apart) on the sidebar fill, `body` under the close
/// button that sends `on_close` (as Escape does), and `bar` (unsaved changes) at the foot.
pub fn section_settings<'a, M: Clone + 'a>(icons: &Icons, nav: Column<'a, M>, body: Element<'a, M>, bar: Option<Element<'a, M>>, on_close: M) -> Element<'a, M> {
    let nav = container(scrollable(nav.spacing(2).padding([S8, S2])).direction(style::scroll::thin()).style(style::scroll::default))
        .width(SIDEBAR_W)
        .height(Length::Fill)
        .style(style::container::fill_of(|p| p.sidebar));
    let mut right = Column::new().width(Length::Fill).height(Length::Fill);
    let x = button_with(icons.themed(Icon::X, 20.0, |p| p.muted), ButtonKind::Outline).on_press(on_close.clone()).padding(8);
    right = right.push(row![Space::new().width(Length::Fill), x].padding([S4, S6]));
    right = right.push(scrollable(container(body).max_width(PAGE_MAX_W).padding([0.0, S8]).width(Length::Fill)).height(Length::Fill).style(style::scroll::default));
    if let Some(bar) = bar {
        right = right.push(container(bar).padding([S3, S8]).max_width(800));
    }
    let main = container(right).width(Length::Fill).height(Length::Fill).style(style::container::fill_of(|p| p.chat));
    layer::trap(row![nav, main], Some(on_close))
}
