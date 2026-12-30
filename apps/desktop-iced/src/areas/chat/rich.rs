//! A message body on screen (`chat/markdown.tsx`): `dissent-ui-model`'s markdown blocks become Iced widgets, inline
//! runs become `rich_text` spans, mentions become pills inside them, spoilers stay covered until pressed, links are
//! clickable spans, and fenced code is coloured from the model's tokens. Nothing a user wrote is read as markup
//! anywhere else.
//!
//! Every element here owns its text (`'static`), so a message row can be cached by `lazy` and laid out again only when
//! the message changes. Iced 0.14 text cannot be selected: "Copy Text" in the message menu stands in for it.

use dissent_ui_model::code_highlight::{self, TokenKind};
use dissent_ui_model::markdown::{self, Block, Inline};
use dissent_ui_model::mentions::{split_mentions, MentionKind, MentionRef};
use iced::font::{Style as FontStyle, Weight};
use iced::widget::text::Span;
use iced::widget::{column, container, rich_text, row, span, text, Column};
use iced::{border, Background, Color, Element, Font, Length};

use crate::ui::Palette;

/// What a click on a span of a message does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// A bare link: opened after the app's own confirm.
    Url(String),
    /// A masked link `[label](href)`: when its label names another site, the chat asks first.
    Masked { href: String, label: String },
    /// The n-th spoiler of the message: revealed for good.
    Spoiler(u32),
    /// A person's mention pill: their profile.
    Mention(String),
}

pub const BOLD: Font = Font { weight: Weight::Bold, ..Font::DEFAULT };

/// What the renderer needs besides the text.
pub struct Ctx<'a> {
    pub refs: &'a [MentionRef],
    pub everyone: bool,
    /// The spoilers of this message the viewer revealed.
    pub revealed: &'a [u32],
    /// Applied to every text: `faint` for a pending send.
    pub color: Color,
    /// The look's colours (`chat/chat.css`): the body is laid out once per change, so its colours are fixed at layout
    /// and the row's cache key includes the mode.
    pub p: &'static Palette,
}

#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    /// The spoiler this run is in, and whether it is revealed.
    spoiler: Option<(u32, bool)>,
}

struct Walk<'c, 'a> {
    cx: &'c Ctx<'a>,
    spoilers: u32,
}

type Sp = Span<'static, Link, Font>;

impl Walk<'_, '_> {
    fn font(style: Style) -> Font {
        let mut f = if style.code { Font::MONOSPACE } else { Font::DEFAULT };
        if style.bold {
            f.weight = Weight::Bold;
        }
        if style.italic {
            f.style = FontStyle::Italic;
        }
        f
    }

    fn styled(&self, s: String, style: Style, link: Option<Link>, color: Option<Color>) -> Sp {
        let p = self.cx.p;
        let mut sp: Sp = span(s).font(Self::font(style)).underline(style.underline).strikethrough(style.strike);
        if let Some(c) = color {
            sp = sp.color(c);
        }
        if style.code {
            sp = sp.background(Background::Color(p.sidebar)).border(border::rounded(3)).padding([0, 2]);
        }
        match style.spoiler {
            Some((n, false)) => sp.color(p.ink).background(Background::Color(p.ink)).link(Link::Spoiler(n)),
            Some((_, true)) => sp.link_maybe(link),
            None => sp.link_maybe(link),
        }
    }

    fn text_run(&self, t: &str, style: Style, link: Option<Link>, out: &mut Vec<Sp>) {
        if style.code || link.is_some() {
            out.push(self.styled(t.to_string(), style, link.clone(), link.as_ref().map(|_| self.cx.p.link)));
            return;
        }
        for seg in split_mentions(t, self.cx.refs, self.cx.everyone) {
            match seg.mention {
                None => out.push(self.styled(seg.text, style, None, None)),
                Some(kind) => {
                    let link = match kind {
                        MentionKind::Person(r) => Some(Link::Mention(r.id)),
                        MentionKind::Everyone => None,
                    };
                    let pill = self
                        .styled(seg.text, Style { bold: true, ..style }, link, Some(self.cx.p.accent_text))
                        .background(Background::Color(self.cx.p.accent_tint_soft))
                        .border(border::rounded(3))
                        .padding([0, 2]);
                    out.push(pill);
                }
            }
        }
    }

    fn inline(&mut self, nodes: &[Inline], style: Style, link: Option<Link>, out: &mut Vec<Sp>) {
        for n in nodes {
            match n {
                Inline::Text(t) => self.text_run(t, style, link.clone(), out),
                Inline::Url(u) => {
                    let l = link.clone().or_else(|| markdown::safe_href(u).map(|h| Link::Url(h.to_string())));
                    // Link-coloured and not underlined, as the web UI shows a bare address (`.msg-text a`).
                    out.push(self.styled(u.clone(), style, l, Some(self.cx.p.link)));
                }
                Inline::Code(c) => self.text_run(c, Style { code: true, ..style }, link.clone(), out),
                Inline::Link { href, label } => {
                    let l = markdown::safe_href(href).map(|h| Link::Masked { href: h.to_string(), label: markdown::inline_plain(label) });
                    let mut inner = Vec::new();
                    self.inline(label, style, l.clone(), &mut inner);
                    let link_color = self.cx.p.link;
                    out.extend(inner.into_iter().map(|s| if l.is_some() { s.color(link_color) } else { s }));
                }
                Inline::Em(c) => self.inline(c, Style { italic: true, ..style }, link.clone(), out),
                Inline::Strong(c) => self.inline(c, Style { bold: true, ..style }, link.clone(), out),
                Inline::Underline(c) => self.inline(c, Style { underline: true, ..style }, link.clone(), out),
                Inline::Strike(c) => self.inline(c, Style { strike: true, ..style }, link.clone(), out),
                Inline::Spoiler(c) => {
                    let n = self.spoilers;
                    self.spoilers += 1;
                    let shown = self.cx.revealed.contains(&n);
                    self.inline(c, Style { spoiler: Some((n, shown)), ..style }, link.clone(), out);
                }
            }
        }
    }

    /// A paragraph of inline runs. Plain text without pills or links is a plain `text`, the cheapest widget.
    fn para<M: Clone + 'static>(&mut self, nodes: &[Inline], size: f32, base: Style, color: Color, on_link: &OnLink<M>) -> Element<'static, M> {
        let mut spans = Vec::new();
        self.inline(nodes, base, None, &mut spans);
        let plain = spans.len() == 1 && nodes.len() == 1 && matches!(&nodes[0], Inline::Text(_)) && spans[0].link.is_none() && !base.bold;
        if plain {
            if let Some(Inline::Text(t)) = nodes.first() {
                if split_mentions(t, self.cx.refs, self.cx.everyone).iter().all(|s| s.mention.is_none()) {
                    return text(t.clone()).size(size).color(color).width(Length::Fill).into();
                }
            }
        }
        let on_link = on_link.clone();
        rich_text(spans).size(size).color(color).width(Length::Fill).on_link_click(move |l| on_link(l)).into()
    }

    fn blocks<M: Clone + 'static>(&mut self, blocks: &[Block], depth: usize, on_link: &OnLink<M>) -> Vec<Element<'static, M>> {
        let color = self.cx.color;
        let p = self.cx.p;
        blocks
            .iter()
            .map(|b| match b {
                Block::Para(inline) => self.para(inline, 15.0, Style::default(), color, on_link),
                Block::Heading { level, inline } => {
                    let size = match level {
                        1 => 24.0,
                        2 => 20.0,
                        _ => 17.0,
                    };
                    self.para(inline, size, Style { bold: true, ..Style::default() }, p.text_strong, on_link)
                }
                Block::Subtext(inline) => self.para(inline, 12.0, Style::default(), p.muted, on_link),
                Block::Quote(inner) => {
                    let body = Column::with_children(self.blocks(inner, depth, on_link)).spacing(2);
                    let bar = p.border;
                    row![container(text("")).width(4).height(Length::Fill).style(move |_| crate::ui::style::container::surface(p, bar)), body]
                        .spacing(8)
                        .height(Length::Shrink)
                        .into()
                }
                Block::List { ordered, items } => {
                    let rows = items.iter().enumerate().map(|(i, item)| {
                        let marker = if *ordered {
                            format!("{}.", i + 1)
                        } else if depth == 0 {
                            "•".to_string()
                        } else {
                            "◦".to_string()
                        };
                        let mut body = vec![self.para(&item.inline, 15.0, Style::default(), color, on_link)];
                        body.extend(self.blocks(&item.children, depth + 1, on_link));
                        row![text(marker).color(p.muted).width(18), Column::with_children(body).spacing(2)].spacing(4).into()
                    });
                    Column::with_children(rows.collect::<Vec<_>>()).spacing(2).into()
                }
                Block::Code { lang, text: code } => code_block(lang, code, p),
            })
            .collect()
    }
}

/// A click on a link span, as the row's message.
pub type OnLink<M> = std::rc::Rc<dyn Fn(Link) -> M>;

/// The colour of a highlighted run: the web UI's highlight.js classes as `chat.css` maps them onto the look's tokens,
/// so code reads in both modes.
pub fn token_color(kind: TokenKind, p: &Palette) -> Color {
    use TokenKind::*;
    match kind {
        Keyword | SelectorTag | BuiltIn | Type => p.accent_text,
        String | Addition | SelectorAttr => p.success_text,
        Number | Literal | Symbol | Bullet => p.warn,
        Title | Section | Name => p.link,
        Comment | Quote | Meta => p.muted,
        Deletion | Variable | Tag => p.danger_text,
        Attr | SelectorId | SelectorClass | SelectorPseudo | Emphasis | Strong | Code | Link => p.text,
    }
}

/// A fenced block: its language, then its text, coloured when the model knows the language.
pub fn code_block<M: 'static>(lang: &str, code: &str, p: &Palette) -> Element<'static, M> {
    let spans: Vec<Span<'static, (), Font>> = match code_highlight::highlight(code, lang) {
        Some(tokens) => tokens
            .into_iter()
            .map(|t| {
                let s = span(t.text).font(Font::MONOSPACE);
                match t.kind {
                    Some(k) => s.color(token_color(k, p)),
                    None => s,
                }
            })
            .collect(),
        None => vec![span(code.to_string()).font(Font::MONOSPACE)],
    };
    let bg = p.sidebar;
    let mut col = column![].spacing(4);
    if !lang.trim().is_empty() {
        col = col.push(text(lang.trim().to_string()).size(11).color(p.muted));
    }
    let body: Element<'static, M> = rich_text(spans).size(13).color(p.text).on_link_click(|_: ()| -> M { unreachable!("code has no links") }).into();
    container(col.push(body))
        .padding(8)
        .width(Length::Fill)
        .style(move |_| container::Style { background: Some(Background::Color(bg)), border: border::rounded(4), ..Default::default() })
        .into()
}

/// The blocks of a message body.
pub fn body<M: Clone + 'static>(source: &str, cx: &Ctx<'_>, on_link: OnLink<M>) -> Element<'static, M> {
    let blocks = markdown::parse_blocks(source);
    let mut walk = Walk { cx, spoilers: 0 };
    Column::with_children(walk.blocks(&blocks, 0, &on_link)).spacing(4).width(Length::Fill).into()
}

/// How many spoilers a body has, in the order the renderer numbers them.
pub fn spoiler_count(source: &str) -> u32 {
    fn inline(nodes: &[Inline]) -> u32 {
        nodes
            .iter()
            .map(|n| match n {
                Inline::Spoiler(c) => 1 + inline(c),
                Inline::Link { label: c, .. } | Inline::Em(c) | Inline::Strong(c) | Inline::Underline(c) | Inline::Strike(c) => inline(c),
                _ => 0,
            })
            .sum()
    }
    fn blocks(bs: &[Block]) -> u32 {
        bs.iter()
            .map(|b| match b {
                Block::Para(i) | Block::Heading { inline: i, .. } | Block::Subtext(i) => inline(i),
                Block::Quote(inner) => blocks(inner),
                Block::List { items, .. } => items.iter().map(|it| inline(&it.inline) + blocks(&it.children)).sum(),
                Block::Code { .. } => 0,
            })
            .sum()
    }
    blocks(&markdown::parse_blocks(source))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans_of(source: &str, revealed: &[u32]) -> Vec<Sp> {
        let p = &crate::ui::palette::DARK;
        let cx = Ctx { refs: &[MentionRef { id: "m".into(), display_name: "Maya".into() }], everyone: true, revealed, color: p.text, p };
        let mut w = Walk { cx: &cx, spoilers: 0 };
        let mut out = Vec::new();
        for b in markdown::parse_blocks(source) {
            if let Block::Para(i) = b {
                w.inline(&i, Style::default(), None, &mut out);
            }
        }
        out
    }

    #[test]
    fn a_spoiler_is_covered_until_revealed() {
        let hidden = spans_of("a ||secret|| b", &[]);
        let s = hidden.iter().find(|s| s.text == "secret").unwrap();
        assert_eq!(s.link, Some(Link::Spoiler(0)));
        let cover = crate::ui::palette::DARK.ink;
        assert_eq!(s.color, Some(cover), "the text has the cover's colour");
        let shown = spans_of("a ||secret|| b", &[0]);
        let s = shown.iter().find(|s| s.text == "secret").unwrap();
        assert_eq!(s.link, None);
        assert_ne!(s.color, Some(cover));
        assert_eq!(spoiler_count("||a|| and ||b||"), 2);
    }

    #[test]
    fn mentions_are_pills_and_links_are_links() {
        let spans = spans_of("hi @Maya and @everyone see https://example.com and [docs](https://a.example/x)", &[]);
        let maya = spans.iter().find(|s| s.text == "@Maya").unwrap();
        assert_eq!(maya.link, Some(Link::Mention("m".into())));
        assert!(maya.highlight.is_some(), "a pill has a background");
        assert!(spans.iter().any(|s| s.text == "@everyone" && s.highlight.is_some()));
        assert!(spans.iter().any(|s| s.link == Some(Link::Url("https://example.com".into()))));
        assert!(spans.iter().any(|s| s.text == "docs" && s.link == Some(Link::Masked { href: "https://a.example/x".into(), label: "docs".into() })));
    }

    #[test]
    fn raw_html_and_escapes_stay_text() {
        let spans = spans_of("<b>x</b> \\*not italic\\*", &[]);
        let all: String = spans.iter().map(|s| s.text.to_string()).collect();
        assert!(all.contains("<b>x</b>"));
        assert!(all.contains("*not italic*"));
        assert!(spans.iter().all(|s| s.font.unwrap_or_default().style == FontStyle::Normal));
    }

    #[test]
    fn a_javascript_link_is_not_clickable() {
        let spans = spans_of("[x](javascript:alert(1))", &[]);
        assert!(spans.iter().all(|s| s.link.is_none()));
    }
}
