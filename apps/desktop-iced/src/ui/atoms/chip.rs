//! Atom: a chip. The tag look (`server-card.tsx` traits) is a 12 px medium label on the elevated fill, fully rounded.
//! The removable look (a file staged above the composer) is 32 px high on a faint fill with a leading icon, the label,
//! a muted detail and a remove button; in the danger colours when `danger`.

use iced::widget::{button, container, row, svg, text, Row};
use iced::{Alignment, Color, Element, Padding};

use crate::ui::atoms::lh;
use crate::ui::fonts;
use crate::ui::icons::{Icon, Icons};
use crate::ui::palette::{Palette, TAG_FILL};
use crate::ui::style;
use crate::ui::tokens::{FS_CAPTION, FS_META, FS_SM, HIT, ICON_SM, R1, S1, S2};

/// A tag 24 px high: 4 by 10 px padding around a 12 px label on 16.
pub fn chip<'a, M: 'a>(label: impl text::IntoFragment<'a>) -> Element<'a, M> {
    tag(label.into_fragment())
}

fn tag<'a, M: 'a>(label: text::Fragment<'a>) -> Element<'a, M> {
    container(text(label).size(FS_CAPTION).line_height(lh(16.0)).font(fonts::MEDIUM).style(style::text::strong)).padding([S1, 10.0]).style(style::container::pill_of(style::container::Pill::Neutral)).into()
}

/// A chip; [`Chip::removable`] switches it to the removable look.
pub struct Chip<'a, M> {
    label: text::Fragment<'a>,
    icon: Option<svg::Handle>,
    detail: Option<String>,
    remove: Option<(svg::Handle, M)>,
    danger: bool,
}

impl<'a, M: Clone + 'a> Chip<'a, M> {
    pub fn new(label: impl text::IntoFragment<'a>) -> Self {
        Self { label: label.into_fragment(), icon: None, detail: None, remove: None, danger: false }
    }

    /// The removable look, with a remove button that sends `msg`.
    pub fn removable(mut self, icons: &Icons, msg: M) -> Self {
        self.remove = Some((icons.handle(Icon::X), msg));
        self
    }

    /// A 16 px icon before the label (removable look), in the detail's colour.
    pub fn icon(mut self, icons: &Icons, icon: Icon) -> Self {
        self.icon = Some(icons.handle(icon));
        self
    }

    /// An 11 px detail after the label (a file's size), muted, or in the danger text colour.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The danger colours: tint, edge and detail (a file over the upload limit).
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }
}

impl<'a, M: Clone + 'a> From<Chip<'a, M>> for Element<'a, M> {
    fn from(c: Chip<'a, M>) -> Self {
        let Some((x, msg)) = c.remove else { return tag(c.label) };
        let danger = c.danger;
        let tone: fn(&Palette) -> Color = if danger { |p| p.danger_text } else { |p| p.muted };
        let glyph = |h: svg::Handle, ink: fn(&Palette) -> Color| svg(h).width(ICON_SM).height(ICON_SM).style(move |t, _| svg::Style { color: Some(ink(Palette::of(t))) });
        let mut r: Row<'a, M> = row![].spacing(6).align_y(Alignment::Center);
        if let Some(h) = c.icon {
            r = r.push(glyph(h, tone));
        }
        r = r.push(text(c.label).size(FS_SM).font(fonts::MEDIUM).style(style::text::body).wrapping(text::Wrapping::None));
        if let Some(d) = c.detail {
            r = r.push(text(d).size(FS_META).style(style::text::of(tone)).wrapping(text::Wrapping::None));
        }
        let close = button(container(glyph(x, |p| p.muted)).center(HIT))
            .padding(0)
            .width(HIT)
            .height(HIT)
            .style(move |t, s| style::button::style(Palette::of(t), style::button::Button::Icon, s))
            .on_press(msg);
        r = r.push(close);
        container(r)
            .height(HIT)
            .max_width(320)
            .padding(Padding { left: S2, ..Padding::ZERO })
            .style(move |t| {
                let p = Palette::of(t);
                let (fill, edge) = if danger { (p.danger_tint, p.danger_text) } else { (TAG_FILL, Color::TRANSPARENT) };
                style::container::outlined(fill, R1, edge)(t)
            })
            .into()
    }
}
