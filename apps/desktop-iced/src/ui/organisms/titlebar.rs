//! Organism: the 30 px custom title bar (`components/shell/titlebar.tsx`): Back and Forward, the open place's mark and
//! name at the exact centre of the window, the mock badge, the network line, and the window controls. The bar drags
//! the window and a double click on it toggles maximize; its buttons are not part of either gesture.

use std::sync::LazyLock;

use dissent_ui_model::net_line::{fitted, steps_to_fit, NetView, Tone, SEPARATOR};
use iced::widget::{container, mouse_area, responsive, row, svg, text, Row, Space};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::atoms::{button_with, dot, tip, ButtonKind, TipPosition};
use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::{Palette, ON_HUE};
use crate::ui::style;
use crate::ui::tokens::{FS_META, FS_SM, FS_TINY, ICON_SM, S1, S2, S3, S8};

/// The bar's height.
pub const TITLEBAR_H: f32 = 30.0;
/// A window control's width.
const CONTROL_W: f32 = 46.0;
/// Back and Forward (`size-7`).
const NAV: f32 = 28.0;
/// The status dot (8 px) and the gap after it (6 px).
const DOT_GAP: f32 = 6.0;
const DOT: f32 = 8.0;
/// About how wide a character of the 11 px line is, for choosing what fits (the digits are tabular).
const CHAR_W: f32 = FS_META * 0.56;

// The window controls' 12 px glyphs with 1 px strokes, as in the old UI, centred on the 46 x 30 button (so the glyph
// widget covers the button and turns strong wherever it is hovered). Restore is two overlapping squares.
macro_rules! glyph {
    ($body:literal) => {
        concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="46" height="30" viewBox="0 0 46 30" fill="none" stroke="black" stroke-width="1"><g transform="translate(17 9)">"#, $body, "</g></svg>").as_bytes()
    };
}
const MINIMIZE: &[u8] = glyph!(r#"<path d="M1 6h10"/>"#);
const MAXIMIZE: &[u8] = glyph!(r#"<rect x="1.5" y="1.5" width="9" height="9"/>"#);
const RESTORE: &[u8] = glyph!(r#"<path d="M3 3V1.5h7.5V9H9"/><rect x="1.5" y="3.5" width="7" height="7"/>"#);
const CLOSE: &[u8] = glyph!(r#"<path d="M1 1l10 10M11 1 1 11"/>"#);

static GLYPHS: LazyLock<[svg::Handle; 4]> = LazyLock::new(|| [MINIMIZE, MAXIMIZE, RESTORE, CLOSE].map(svg::Handle::from_memory));

/// Minimize, Maximize (Restore while `maximized`) and Close.
pub struct WindowControls<M> {
    pub minimize: M,
    pub maximize: M,
    pub close: M,
    pub maximized: bool,
}

/// What the bar shows. `inset` keeps the left clear (the macOS traffic lights); `controls` is `None` where the
/// system draws its own.
pub struct TitleBar<'a, M> {
    pub back: Option<M>,
    pub forward: Option<M>,
    pub mark: Element<'a, M>,
    pub title: String,
    pub badge: Option<&'a str>,
    pub net: Option<NetView>,
    pub controls: Option<WindowControls<M>>,
    pub inset: f32,
    pub on_drag: M,
    pub on_double_click: M,
}

pub fn titlebar<'a, M: Clone + 'a>(icons: &Icons, bar: TitleBar<'a, M>) -> Element<'a, M> {
    let nav = |icon: Icon, label: &'static str, shortcut: &'static str, msg: Option<M>| -> Element<'a, M> {
        let ink: fn(&Palette) -> iced::Color = if msg.is_some() { |p| p.muted } else { |p| p.faint };
        let glyph = container(icons.themed(icon, ICON_SM, ink)).center(Length::Fill);
        let b = button_with(glyph, ButtonKind::Ghost).width(NAV).height(NAV).padding(0).on_press_maybe(msg);
        tip(b, format!("{label} ({shortcut})"), TipPosition::Bottom)
    };
    let left = row![
        Space::new().width(bar.inset),
        nav(Icon::ArrowLeft, "Back", "Alt+\u{2190}", bar.back),
        nav(Icon::ArrowRight, "Forward", "Alt+\u{2192}", bar.forward),
    ]
    .spacing(S1)
    .padding(Padding { left: S2, ..Padding::ZERO })
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let title = row![bar.mark, text(bar.title).size(FS_SM).font(fonts::SEMIBOLD).style(style::text::of(|p| p.text)).wrapping(text::Wrapping::None)]
        .spacing(S2)
        .align_y(Alignment::Center);

    let mut right = Row::new().spacing(S3).align_y(Alignment::Center).width(Length::Fill);
    if let Some(badge) = bar.badge {
        right = right.push(text(badge).size(FS_TINY).font(fonts::SEMIBOLD).style(style::text::of(|p| p.warn)).wrapping(text::Wrapping::None));
    }
    right = right.push(match bar.net {
        Some(net) => net_line(net),
        None => Space::new().width(Length::Fill).into(),
    });
    if let Some(c) = bar.controls {
        let glyph = if c.maximized { 2 } else { 1 };
        right = right.push(row![
            control(0, "Minimize", c.minimize, false),
            control(glyph, if c.maximized { "Restore" } else { "Maximize" }, c.maximize, false),
            control(3, "Close", c.close, true),
        ]);
    }

    let bar_row = row![left, title, right].spacing(S8).height(TITLEBAR_H).align_y(Alignment::Center);
    let body = container(bar_row).width(Length::Fill).height(TITLEBAR_H).style(style::container::fill_of(|p| p.rail));
    mouse_area(body).on_press(bar.on_drag).on_double_click(bar.on_double_click).into()
}

/// A window control: the glyph fills the button, so it turns strong (white on Close) wherever the button is hovered.
fn control<'a, M: Clone + 'a>(glyph: usize, label: &'static str, msg: M, close: bool) -> Element<'a, M> {
    let ink = svg(GLYPHS[glyph].clone()).width(CONTROL_W).height(TITLEBAR_H).style(move |t, status| {
        let p = Palette::of(t);
        let color = match (status, close) {
            (svg::Status::Idle, _) => p.muted,
            (svg::Status::Hovered, false) => p.text_strong,
            (svg::Status::Hovered, true) => ON_HUE,
        };
        svg::Style { color: Some(color) }
    });
    let b = button_with(ink, ButtonKind::Bare).width(CONTROL_W).height(TITLEBAR_H).padding(0).style(style::button::window_control(close)).on_press(msg);
    tip(b, label, TipPosition::Bottom)
}

/// The network line: the status dot and the pieces that fit the room (whole pieces give way, never an ellipsis), with
/// the full numbers in a tooltip.
fn net_line<'a, M: 'a>(net: NetView) -> Element<'a, M> {
    responsive(move |size| {
        let width = |t: &str| t.chars().count() as f32 * CHAR_W;
        let steps = steps_to_fit(&net.segments, size.width, DOT + DOT_GAP, width);
        let mut words = Row::new();
        for (i, seg) in fitted(&net.segments, steps).into_iter().enumerate() {
            if i > 0 {
                words = words.push(piece(SEPARATOR.to_string(), Tone::Normal));
            }
            words = words.push(piece(seg.text, seg.tone));
        }
        let mark: fn(&Palette) -> iced::Color = if net.ok { |p| p.success } else { |p| p.offline };
        let line = row![dot(DOT, mark), words].spacing(DOT_GAP).align_y(Alignment::Center);
        let line = tip(line, net.lines.join("\n"), TipPosition::Bottom);
        container(line).width(Length::Fill).height(Length::Fill).align_right(Length::Fill).center_y(Length::Fill).clip(true).into()
    })
    .into()
}

fn piece<'a, M: 'a>(words: String, tone: Tone) -> Element<'a, M> {
    let ink: fn(&Palette) -> iced::Color = match tone {
        Tone::Normal => |p| p.muted,
        Tone::Warn => |p| p.warn,
        Tone::Slow => |p| p.danger_text,
    };
    text(words).size(FS_META).font(fonts::SANS).style(style::text::of(ink)).wrapping(text::Wrapping::None).into()
}
