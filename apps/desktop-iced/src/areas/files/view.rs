//! Drawing the files area's pages. Pure functions of the state.

use dissent_core::tracker::catalog::{FilesView, ListingView};
use dissent_core::TransferView;
use dissent_ui_model::format::{format_bytes, limit_label, DEFAULT_LIMIT, OLDER_VERSIONS_NOTE, RELEASED_LIMIT};
use iced::widget::{button, checkbox, column, container, progress_bar, radio, row, text, text_input, Space};
use iced::{Alignment, Background, Color, Element, Length, Theme};

use super::tracker::{self, Change, Health, SortKey};
use super::transfers;
use super::{saved, Msg, Page, State};
use crate::ui::{self, fonts, modal, style, tokens, Palette};

fn small<'a>(label: impl text::IntoFragment<'a>, msg: Option<Msg>) -> Element<'a, Msg> {
    button(text(label).size(tokens::FS_SM).font(fonts::MEDIUM)).on_press_maybe(msg).padding([6.0, tokens::S3]).style(style::button::secondary).into()
}

fn ghost<'a>(label: impl text::IntoFragment<'a>, msg: Option<Msg>) -> Element<'a, Msg> {
    button(text(label).size(tokens::FS_SM).font(fonts::MEDIUM)).on_press_maybe(msg).padding([6.0, tokens::S3]).style(style::button::ghost).into()
}

fn primary<'a>(label: impl text::IntoFragment<'a>, msg: Option<Msg>) -> Element<'a, Msg> {
    button(text(label).size(tokens::FS_UI).font(fonts::SEMIBOLD)).on_press_maybe(msg).padding([10.0, tokens::S5]).style(style::button::primary).into()
}

/// A tooltip under `content` whose text is made here (the shared `tip` borrows its label).
fn tip_below<'a>(content: impl Into<Element<'a, Msg>>, label: impl Into<String>) -> Element<'a, Msg> {
    let bubble = container(text(label.into()).size(tokens::FS_SM).font(fonts::SEMIBOLD)).padding([6.0, 12.0]).style(style::container::tooltip);
    iced::widget::tooltip(content, bubble, iced::widget::tooltip::Position::Bottom).gap(4.0).into()
}

fn head<'a>(label: &'a str) -> Element<'a, Msg> {
    text(label.to_uppercase()).size(tokens::FS_META).font(fonts::SEMIBOLD).style(style::text::muted).into()
}

fn muted<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Msg> {
    text(label).size(tokens::FS_SM).style(style::text::muted).into()
}

pub fn view<'a>(state: &'a State, kit: &'a ui::Kit, images: Option<&'a ui::images::ImageCache>) -> Element<'a, Msg> {
    let page: Element<'a, Msg> = match &state.page {
        None => Space::new().into(),
        Some(Page::Transfers) => transfers_page(state),
        Some(Page::Saved) => saved_page(state, kit, images),
        Some(Page::Tracker { community }) => tracker_page(state, community),
    };
    let mut body = column![].height(Length::Fill);
    if let Some(e) = state.error() {
        body = body.push(
            container(row![text(e).size(tokens::FS_SM).style(style::text::danger).width(Length::Fill), ghost("Dismiss", Some(Msg::DismissError))].align_y(Alignment::Center))
                .padding([tokens::S2, tokens::S4]),
        );
    }
    body = body.push(page);
    let mut layers: Vec<modal::Layer<'_, Msg>> = super::adding::layer(state).into_iter().collect();
    layers.extend(state.ask.as_ref().map(|c| c.layer(|_| Msg::Confirm, Msg::Dismiss)));
    modal::host(body, layers)
}

// ---- Transfers ----

/// The page header in the chat header's place (`.chat-header`): `title` and what follows it, 56 px over a line.
fn page_header<'a>(title: &'a str, after: Element<'a, Msg>) -> Element<'a, Msg> {
    let r = row![text(title).size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong).wrapping(text::Wrapping::None), after].spacing(tokens::S2).align_y(Alignment::Center);
    let bar = container(r).padding(iced::Padding { top: 0.0, right: tokens::S2, bottom: 0.0, left: tokens::S4 }).height(tokens::HEADER_H - 1.0).center_y(tokens::HEADER_H - 1.0).width(Length::Fill);
    column![bar, ui::separator()].into()
}

/// A header tab (`TransfersTabs`, the Files tabs): 32 px, the label and its count on an elevated pill.
fn header_tab<'a>(label: &'a str, count: usize, on: bool, msg: Msg) -> Element<'a, Msg> {
    let pill = container(text(count.to_string()).size(tokens::FS_META).font(fonts::SEMIBOLD).line_height(text::LineHeight::Absolute(18.into())))
        .padding([0.0, 6.0])
        .style(|t: &Theme| container::Style {
            background: Some(Background::Color(Palette::of(t).elevated)),
            text_color: Some(Palette::of(t).text),
            border: iced::border::rounded(tokens::PILL),
            ..Default::default()
        });
    let label = text(label).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(move |t: &Theme| {
        let p = Palette::of(t);
        text::Style { color: Some(if on { p.text_strong } else { p.muted }) }
    });
    button(container(row![label, pill].spacing(tokens::S2).align_y(Alignment::Center)).center_y(Length::Fill))
        .on_press(msg)
        .height(32)
        .padding([0.0, tokens::S3])
        .style(move |t: &Theme, status| {
            let p = Palette::of(t);
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if on { Some(Background::Color(p.selected)) } else if hovered { Some(Background::Color(p.hover)) } else { None },
                text_color: p.text,
                border: iced::border::rounded(6.0),
                ..Default::default()
            }
        })
        .into()
}

/// The transfers table's columns, after `2.2fr 110px 1.5fr 1.6fr 96px` (file, direction, route, progress, actions).
/// The web UI's "Shared in" column read fields the engine never sent, so it is left out.
const T_FILE: u16 = 22;
const T_ROUTE: u16 = 15;
const T_PROGRESS: u16 = 16;

fn transfer_cells<'a>(file: Element<'a, Msg>, dir: Element<'a, Msg>, route: Element<'a, Msg>, progress: Element<'a, Msg>, actions: Element<'a, Msg>) -> Element<'a, Msg> {
    row![
        container(file).width(Length::FillPortion(T_FILE)),
        container(dir).width(110),
        container(route).width(Length::FillPortion(T_ROUTE)),
        container(progress).width(Length::FillPortion(T_PROGRESS)),
        container(actions).width(96).align_right(96),
    ]
    .spacing(tokens::S4)
    .align_y(Alignment::Center)
    .into()
}

fn transfers_page(state: &State) -> Element<'_, Msg> {
    let all = state.transfers();
    let tabs = row(transfers::Tab::ALL.map(|t| header_tab(t.label(), transfers::of_tab(all, t).len(), t == state.transfer_tab, Msg::TransferTab(t)))).spacing(tokens::S2);
    let list = transfers::of_tab(all, state.transfer_tab);
    let header = container(transfer_cells(head("File"), head("Direction"), head("Route"), head("Progress"), head("Actions"))).height(40).center_y(40).padding([0.0, tokens::S3]);
    let mut rows = column![header];
    if list.is_empty() {
        rows = rows.push(container(text(state.transfer_tab.empty()).size(tokens::FS_SM).style(style::text::muted)).center_x(Length::Fill).padding(iced::Padding { top: 64.0, ..Default::default() }));
    }
    for t in list {
        rows = rows.push(transfer_row(state, t));
    }
    let main = column![page_header("Transfers", tabs.into()), ui::scroll(container(rows).padding([tokens::S4, tokens::S6])).height(Length::Fill)].width(Length::Fill);
    row![main, ui::right_column(storage(state), tokens::RIGHT_W)].height(Length::Fill).into()
}

/// The route tag, its note and its colour, from what the engine reports: how many sources a download has, or that it
/// waits.
fn route_of(t: &TransferView) -> (String, Option<&'static str>, fn(&Palette) -> Color) {
    let n = t.sources.len().max(t.peers);
    match (t.direction.as_str(), t.state.as_str()) {
        (_, "failed") => ("Failed".into(), None, |p| p.danger_text),
        (_, "waiting") => ("Waiting".into(), Some("No one who has it is online"), |p| p.muted),
        ("upload", _) => ("Direct".into(), Some("Peer to peer, no server"), |p| p.success_text),
        _ if n > 1 => (format!("{n} sources"), None, |p| p.success_text),
        _ if n == 1 => ("Direct".into(), Some("Peer to peer, no server"), |p| p.success_text),
        _ => (String::new(), None, |p| p.muted),
    }
}

fn transfer_row<'a>(state: &'a State, t: &'a TransferView) -> Element<'a, Msg> {
    // `h-11 w-9 rounded-md text-[9px] font-bold` on `oklch(45% 0.14 220)`.
    let tile = container(text(transfers::ext_label(&t.name)).size(9).font(fonts::BOLD).color(Color::WHITE))
        .width(36)
        .height(44)
        .center_x(36)
        .center_y(44)
        .style(|_| container::Style { background: Some(Background::Color(crate::ui::avatar::oklch(0.45, 0.14, 220.0))), border: iced::border::rounded(6.0), ..Default::default() });
    let file = row![
        tile,
        column![
            text(t.name.as_str()).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong).wrapping(text::Wrapping::None),
            text(format_bytes(t.size as f64)).size(tokens::FS_CAPTION).style(style::text::muted),
        ]
    ]
    .spacing(tokens::S2)
    .align_y(Alignment::Center);
    let (tag, note, color) = route_of(t);
    let mut route = column![].spacing(4);
    if !tag.is_empty() {
        route = route.push(
            container(text(tag).size(tokens::FS_META).font(fonts::SEMIBOLD).style(move |th: &Theme| text::Style { color: Some(color(Palette::of(th))) }))
                .height(22)
                .center_y(22)
                .padding([0.0, tokens::S2])
                .style(|_| container::Style { background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))), border: iced::border::rounded(2.0), ..Default::default() }),
        );
    }
    if let Some(n) = note {
        route = route.push(text(n).size(tokens::FS_META).style(style::text::muted));
    }
    let p = state.progress_of(t);
    let mut progress = column![].spacing(4);
    if matches!(t.state.as_str(), "active" | "paused") {
        progress = progress.push(thin_bar(p as f32));
    }
    let shown = TransferView { progress: p, ..t.clone() };
    progress = progress.push(text(transfers::status_text(&shown)).size(tokens::FS_CAPTION));
    let actions = row(transfers::actions(t).into_iter().map(|a| round_action(&state.icons, a, Msg::Transfer(t.id.clone(), a)))).spacing(6);
    let cells = transfer_cells(file.into(), text(transfers::direction(t)).size(tokens::FS_SM).into(), route.into(), progress.into(), actions.into());
    // `min-h-18 px-s-3 py-2.5` with a line along its top.
    column![ui::separator(), container(cells).padding([10.0, tokens::S3]).height(Length::Shrink).center_y(Length::Shrink)].into()
}

/// `ProgressBar thin`: 6 px, rail track, accent fill, 3 px corners.
fn thin_bar<'a>(value: f32) -> Element<'a, Msg> {
    progress_bar(0.0..=1.0, value.clamp(0.0, 1.0))
        .girth(6)
        .style(|t: &Theme| {
            let p = Palette::of(t);
            progress_bar::Style { background: Background::Color(p.rail), bar: Background::Color(p.accent), border: iced::border::rounded(3.0) }
        })
        .into()
}

/// A row action: a 36 px round button on the sidebar's colour with a 16 px glyph.
fn round_action<'a>(icons: &crate::ui::Icons, a: transfers::Action, msg: Msg) -> Element<'a, Msg> {
    use crate::ui::Icon;
    let icon = match a {
        transfers::Action::Pause => Icon::Pause,
        transfers::Action::Resume => Icon::Play,
        transfers::Action::Retry => Icon::RotateCcw,
        transfers::Action::Cancel => Icon::X,
        transfers::Action::Remove => Icon::Trash2,
        transfers::Action::Reveal => Icon::Folder,
    };
    let b = button(container(icons.themed(icon, tokens::ICON_SM, |p| p.text)).center(Length::Fill))
        .width(36)
        .height(36)
        .padding(0)
        .on_press(msg)
        .style(|t: &Theme, _| button::Style { background: Some(Background::Color(Palette::of(t).sidebar)), text_color: Palette::of(t).text, border: iced::border::rounded(18.0), ..Default::default() });
    crate::ui::popover::tip(b, a.label(), crate::ui::popover::TipPosition::Top)
}

/// An outline button (`variant="outline"`); `pressed` adds the selected fill and an accent edge.
fn outline<'a>(label: &'a str, pressed: bool, msg: Option<Msg>, height: f32) -> Element<'a, Msg> {
    button(container(text(label).size(tokens::FS_UI).font(fonts::SEMIBOLD)).center_y(Length::Fill))
        .height(height)
        .padding([0.0, tokens::S3])
        .on_press_maybe(msg)
        .style(move |t: &Theme, status| {
            let p = Palette::of(t);
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if pressed { Some(Background::Color(p.selected)) } else if hovered { Some(Background::Color(p.hover)) } else { None },
                text_color: p.text_strong,
                border: iced::Border { color: if pressed { p.accent } else { p.border }, width: 1.0, radius: 6.0.into() },
                ..Default::default()
            }
        })
        .into()
}

/// The store meter's segment colours, the web UI's: accent for shared files, blue for downloads, grey for partials.
const SEGMENT_COLORS: [Color; 3] = [Color::from_rgb8(0xff, 0x4f, 0x00), Color::from_rgb8(0x4f, 0x8c, 0xff), Color::from_rgb8(0x6b, 0x6f, 0x78)];

fn storage(state: &State) -> Element<'_, Msg> {
    let mut col = column![
        text("Storage").size(17).line_height(text::LineHeight::Absolute(24.into())).font(fonts::BOLD).style(style::text::strong),
        text("Partial and cancelled downloads are kept for 24 hours so they can resume, then cleared.").size(tokens::FS_SM).style(style::text::muted),
    ]
    .spacing(tokens::S4)
    .padding(tokens::S4)
    .width(Length::Fill);
    if let Some(s) = state.stats() {
        let mut meter = column![row![text("Encrypted file store").size(tokens::FS_UI).width(Length::Fill), text(transfers::used_label(s)).size(tokens::FS_UI)]].spacing(tokens::S2);
        let segs = transfers::segments(s);
        let mut bar = row![].height(6);
        let mut used = 0u16;
        for (seg, color) in segs.iter().zip(SEGMENT_COLORS) {
            let w = (seg.share * 1000.0).round() as u16;
            if w > 0 {
                used += w;
                bar = bar.push(container(Space::new()).width(Length::FillPortion(w)).height(6).style(move |_| container::Style { background: Some(Background::Color(color)), ..Default::default() }));
            }
        }
        if used < 1000 {
            bar = bar.push(Space::new().width(Length::FillPortion(1000 - used)).height(6));
        }
        meter = meter.push(container(bar).width(Length::Fill).height(6).clip(true).style(|t: &Theme| container::Style { background: Some(Background::Color(Palette::of(t).elevated)), border: iced::border::rounded(3.0), ..Default::default() }));
        let mut legend = column![].spacing(4);
        for (seg, color) in segs.iter().zip(SEGMENT_COLORS) {
            legend = legend.push(
                row![
                    container(Space::new()).width(8).height(8).style(move |_| container::Style { background: Some(Background::Color(color)), border: iced::border::rounded(2.0), ..Default::default() }),
                    text(seg.label).size(tokens::FS_META).style(style::text::muted).width(Length::Fill),
                    text(format_bytes(seg.bytes as f64)).size(tokens::FS_META).style(style::text::muted),
                ]
                .spacing(tokens::S2)
                .align_y(Alignment::Center),
            );
        }
        col = col.push(meter.push(legend));
    }
    let max = state.max_download().unwrap_or(DEFAULT_LIMIT);
    col = col.push(
        container(
            column![
                text("Largest file you’ll accept").size(tokens::FS_UI).font(fonts::SEMIBOLD).style(style::text::strong),
                text(format!("{}. Larger files never download on their own; you can still choose to download one.", limit_label(max)))
                    .size(tokens::FS_CAPTION)
                    .line_height(text::LineHeight::Absolute(18.into()))
                    .style(style::text::muted)
                    .align_x(Alignment::Center),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        )
        .padding(tokens::S4)
        .width(Length::Fill)
        .style(|t: &Theme| container::Style { background: Some(Background::Color(Palette::of(t).sidebar)), border: iced::border::rounded(tokens::R2), ..Default::default() }),
    );
    if let Some(settings) = state.settings() {
        let opts: Vec<Element<'_, Msg>> = transfers::AUTO_ACCEPT.iter().map(|(bytes, label)| outline(label, settings.auto_accept_bytes == *bytes, Some(Msg::AutoAccept(*bytes)), 32.0)).collect();
        col = col.push(column![text("Auto-accept files up to").size(tokens::FS_SM).font(fonts::SEMIBOLD).style(style::text::strong), row(opts).spacing(tokens::S2).wrap()].spacing(tokens::S2));
        let mut folder = column![
            text("Save downloads to").size(tokens::FS_SM).font(fonts::SEMIBOLD).style(style::text::strong),
            text(&settings.download_dir).size(tokens::FS_META).style(style::text::muted),
        ]
        .spacing(tokens::S2);
        if let Some(problem) = state.dir_error().or(settings.download_dir_problem.as_deref()) {
            folder = folder.push(text(problem).size(tokens::FS_SM).style(style::text::danger));
        }
        folder = folder.push(outline("Change", false, Some(Msg::ChangeDownloadDir), tokens::BTN_H));
        if !settings.download_dir_is_default {
            folder = folder.push(ghost("Reset to default", Some(Msg::ResetDownloadDir)));
        }
        folder = folder.push(text("Downloads already running finish in the folder they started in. New ones and retries use this one.").size(tokens::FS_META).style(style::text::muted));
        col = col.push(folder);
    }
    ui::scroll(col).height(Length::Fill).into()
}

// ---- Saved ----

fn saved_page<'a>(state: &'a State, kit: &'a ui::Kit, images: Option<&'a ui::images::ImageCache>) -> Element<'a, Msg> {
    let header = page_header("Saved Messages", Space::new().into());
    let Some(saved) = state.saved() else { return header };
    let bookmarks: Vec<&saved::Row> = saved.bookmarks.iter().filter(|b| state.shows_bookmark(&b.id)).collect();
    if bookmarks.is_empty() && saved.reminders.is_empty() {
        // `EmptyNode`: a 40 px faint glyph, the title in 16 semibold, a muted line, centred in the page.
        let empty = column![
            container(state.icons.themed(ui::Icon::Bookmark, 40.0, |p| p.faint)).padding(iced::Padding { bottom: tokens::S2, ..Default::default() }),
            text("No saved messages").size(tokens::FS_BODY).font(fonts::SEMIBOLD),
            muted("Use Bookmark Message in a message's menu to keep it here."),
        ]
        .spacing(tokens::S1)
        .align_x(Alignment::Center)
        .max_width(420);
        return column![header, container(empty).center(Length::Fill)].into();
    }
    let mut col = column![].spacing(tokens::S2).padding(tokens::S4);
    if bookmarks.is_empty() {
        col = col.push(container(muted("No saved messages.")).padding([tokens::S2, 0.0]));
    }
    for b in bookmarks {
        let jump = b.place.clone().map(|place| Msg::Jump(dissent_ui_model::links::MessageLink { place, message_id: b.message_id.clone() }));
        col = col.push(saved_row(b, row![small("Jump", jump), ghost("Remove", Some(Msg::Unsave(b.id.clone())))].spacing(tokens::S2).into(), kit, images));
    }
    if !saved.reminders.is_empty() {
        col = col.push(container(head("Reminders")).padding([tokens::S3, 0.0]));
        for r in &saved.reminders {
            let jump = r.place.clone().map(|place| Msg::Jump(dissent_ui_model::links::MessageLink { place, message_id: r.message_id.clone() }));
            let due = text(format!("Due {}", saved::when(r.when_ms))).size(tokens::FS_META).style(style::text::accent);
            col = col.push(saved_row(r, row![due, small("Jump", jump), ghost("Cancel reminder", Some(Msg::CancelReminder(r.id.clone())))].spacing(tokens::S2).align_y(Alignment::Center).into(), kit, images));
        }
    }
    column![header, ui::scroll(col).height(Length::Fill)].into()
}

/// A saved message as the chat draws it, read-only (`<MessageRow readOnly start />` in a `bg-panel` row), with its
/// actions at the right.
fn saved_row<'a>(r: &'a saved::Row, actions: Element<'a, Msg>, kit: &'a ui::Kit, images: Option<&'a ui::images::ImageCache>) -> Element<'a, Msg> {
    // The row sends nothing; the map only gives it this area's message type.
    let message = crate::areas::chat::saved_row(&r.item, &r.item.author_name, kit, images, r.avatar.as_deref()).map(|()| Msg::Opened(Ok(())));
    container(row![container(message).width(Length::Fill), container(actions).padding(iced::Padding { top: tokens::S2, ..Default::default() })].spacing(tokens::S3).align_y(Alignment::Start))
        .padding(iced::Padding { top: tokens::S2, right: tokens::S3, bottom: tokens::S2, left: 0.0 })
        .width(Length::Fill)
        .style(|t: &Theme| container::Style { background: Some(Background::Color(Palette::of(t).panel)), border: iced::border::rounded(tokens::R2), ..Default::default() })
        .into()
}

// ---- Tracker ----

fn tracker_page<'a>(state: &'a State, community: &'a str) -> Element<'a, Msg> {
    let Some(view) = state.catalog() else { return container(muted("Loading files…")).padding(tokens::S6).into() };
    let f = &state.filters;
    let tabs = row(tracker::Tab::ALL.map(|t| header_tab(t.label(), tracker::tab_count(view, t), t == f.tab, Msg::Filter(Change::Tab(t))))).spacing(tokens::S2);
    let body: Element<'a, Msg> = match f.open.as_ref().and_then(|id| view.listings.iter().find(|l| &l.id == id)) {
        Some(l) => file_page(state, view, l, community),
        None => row![filters(view, f, &state.icons), listings(view, f, &state.icons), standing(view)].height(Length::Fill).into(),
    };
    column![page_header("Files", tabs.into()), body].height(Length::Fill).into()
}

fn filters<'a>(view: &'a FilesView, f: &'a tracker::Filters, icons: &ui::Icons) -> Element<'a, Msg> {
    let pick = |label: String, count: Option<usize>, on: bool, msg: Msg| -> Element<'a, Msg> {
        let mut r = row![text(label).size(tokens::FS_UI).width(Length::Fill)];
        if let Some(c) = count {
            r = r.push(text(c.to_string()).size(tokens::FS_META));
        }
        button(r).on_press(msg).width(Length::Fill).padding([6.0, tokens::S2]).style(style::button::row(on)).into()
    };
    let mut categories = row![container(head("Categories")).width(Length::Fill)].align_y(Alignment::Center);
    if view.can_manage {
        categories = categories.push(tip_below(
            button(container(icons.themed(ui::Icon::Plus, 16.0, |p| p.muted)).center(24)).on_press(Msg::Add(super::adding::Msg::NewCategory)).padding(0).style(style::button::icon),
            "New category",
        ));
    }
    let mut col = column![categories, pick("All files".into(), Some(view.listings.len()), f.category.is_none(), Msg::Filter(Change::Category(None)))].spacing(tokens::S1);
    for c in &view.categories {
        let name = if c.readable { c.name.clone() } else { "Locked category".into() };
        col = col.push(pick(name, Some(c.files as usize), f.category.as_deref() == Some(&c.id), Msg::Filter(Change::Category(Some(c.id.clone())))));
    }
    col = col.push(container(head("Type")).padding([tokens::S2, 0.0]));
    for t in &view.all_types {
        col = col.push(checkbox(!f.hidden_types.contains(t)).label(t.as_str()).size(16).text_size(tokens::FS_UI).on_toggle(move |_| Msg::Filter(Change::ToggleType(t.clone()))).style(style::checkbox::default));
    }
    let tags = tracker::top_tags(view);
    if !tags.is_empty() {
        col = col.push(container(head("Tags")).padding([tokens::S2, 0.0]));
        let chips = tags.into_iter().map(|t| {
            let on = f.tag.as_deref() == Some(t.as_str());
            button(text(format!("#{t}")).size(tokens::FS_SM)).on_press(Msg::Filter(Change::Tag(t))).padding([2.0, tokens::S2]).style(style::button::tab(on)).into()
        });
        col = col.push(row(chips).spacing(tokens::S1).wrap());
    }
    col = col.push(container(head("Health")).padding([tokens::S2, 0.0]));
    for (h, label, hint) in Health::ALL {
        col = col.push(row![
            radio(label, h, Some(f.health), |h| Msg::Filter(Change::Health(h))).size(16).text_size(tokens::FS_UI).style(style::radio::default).width(Length::Fill),
            text(hint).size(tokens::FS_META).style(style::text::muted)
        ]);
    }
    ui::scroll(col.padding(tokens::S2)).width(220).height(Length::Fill).into()
}

fn listings<'a>(view: &'a FilesView, f: &'a tracker::Filters, icons: &ui::Icons) -> Element<'a, Msg> {
    let rows = f.rows(view);
    let total = rows.len();
    // Add files goes to the category filtered to, or the first that takes files when none is (`target` on the web).
    let add_files = match f.category.as_deref() {
        Some(c) => super::adding::targets(view).into_iter().find(|t| t.id == c),
        None => super::adding::add_target(view, None),
    };
    let can_add_any = !super::adding::targets(view).is_empty();
    let pages = tracker::pages(total, f.page_size);
    let page = f.page.min(pages);
    let range = tracker::page_range(total, page, f.page_size);
    let cats: std::collections::HashMap<&str, &str> = view.categories.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
    let line = [
        f.category.as_deref().map_or("All categories".to_string(), |c| cats.get(c).copied().unwrap_or("").to_string()),
        f.tag.as_ref().map(|t| format!("#{t}")).unwrap_or_default(),
        format!("sorted by {}", f.sort.label().to_lowercase()),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let top = row![
        text_input("Search files", &f.query).on_input(|q| Msg::Filter(Change::Query(q))).width(280).padding(8).style(style::input::default),
        container(text(format!("{total} {} · {line}", if total == 1 { "file" } else { "files" })).size(tokens::FS_SM).style(style::text::muted).wrapping(text::Wrapping::None)).width(Length::Fill).clip(true),
        tip_below(
            modal::btn_icon(icons, ui::Icon::Plus, "Add files", add_files.as_ref().map(|_| Msg::Add(super::adding::Msg::AddFiles)), style::button::Button::Primary),
            match &add_files { Some(t) => format!("Add files to {}", t.name), None if view.categories.is_empty() => "No categories yet".into(), None => "You cannot add to this category".into() },
        ),
        tip_below(
            modal::btn_icon(icons, ui::Icon::FolderPlus, "Add folder", can_add_any.then_some(Msg::Add(super::adding::Msg::AddFolder)), style::button::Button::Secondary),
            if can_add_any { "Add a whole folder, seeded where it is" } else { "No category you can add to" },
        ),
    ]
    .spacing(tokens::S3)
    .align_y(Alignment::Center);
    let portion = |k: SortKey| match k {
        SortKey::Name => 30,
        SortKey::Category | SortKey::Uploader => 12,
        SortKey::Size | SortKey::Completed => 8,
        _ => 6,
    };
    let header = row(SortKey::ALL.map(|k| {
        let mark = if f.sort == k { if f.desc { " ▼" } else { " ▲" } } else { "" };
        button(text(format!("{}{mark}", k.label().to_uppercase())).size(tokens::FS_META).font(fonts::SEMIBOLD))
            .on_press(Msg::Filter(Change::Sort(k)))
            .padding(0)
            .style(style::button::ghost)
            .width(Length::FillPortion(portion(k)))
            .into()
    }))
    .spacing(tokens::S2);
    let mut table = column![header].spacing(tokens::S1);
    for l in &rows[range.clone()] {
        let cells = [
            column![text(&l.name).size(tokens::FS_UI).font(fonts::MEDIUM).style(style::text::strong), text(l.tags.iter().take(3).map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ")).size(tokens::FS_META).style(style::text::muted)].into(),
            text(cats.get(l.category.as_str()).copied().unwrap_or("")).size(tokens::FS_UI).style(style::text::muted).into(),
            text(format_bytes(l.size as f64)).size(tokens::FS_UI).into(),
            text(l.seeders.to_string()).size(tokens::FS_UI).font(fonts::SEMIBOLD).style(match Health::of(l) {
                Health::Well => style::text::success,
                Health::Needs => style::text::accent,
                _ => style::text::danger,
            })
            .into(),
            text(l.leechers.to_string()).size(tokens::FS_UI).into(),
            text(l.completed.to_string()).size(tokens::FS_UI).into(),
            text(date(l.added_ms)).size(tokens::FS_UI).style(style::text::muted).into(),
            text(&l.lister_name).size(tokens::FS_UI).into(),
        ];
        let cells: Vec<Element<'a, Msg>> = cells.into_iter().zip(SortKey::ALL).map(|(c, k): (Element<'a, Msg>, SortKey)| container(c).width(Length::FillPortion(portion(k))).into()).collect();
        table = table.push(button(row(cells).spacing(tokens::S2).align_y(Alignment::Center)).on_press(Msg::Filter(Change::Open(Some(l.id.clone())))).padding([tokens::S2, 0.0]).style(style::button::row(false)));
    }
    if rows.is_empty() {
        let note = if !view.listings.is_empty() {
            "No files match these filters."
        } else if !view.categories.is_empty() || !view.can_manage {
            "No files listed yet."
        } else {
            ""
        };
        if !note.is_empty() {
            table = table.push(container(text(note).size(tokens::FS_BODY).style(style::text::muted)).center_x(Length::Fill).padding(tokens::S8));
        } else {
            table = table.push(
                container(modal::btn_icon(icons, ui::Icon::Plus, "Create the first category", Some(Msg::Add(super::adding::Msg::NewCategory)), style::button::Button::Primary))
                    .center_x(Length::Fill)
                    .padding(tokens::S8),
            );
        }
    }
    if view.locked > 0 {
        table = table.push(muted(format!("{} more are locked until a member shares this server’s files key.", view.locked)));
    }
    let showing = if total == 0 { "Nothing to show".to_string() } else { format!("Showing {}–{} of {total}", range.start + 1, range.end) };
    let mut pager = row![text(showing).size(tokens::FS_SM).style(style::text::muted).width(Length::Fill), muted("Per page")].spacing(tokens::S2).align_y(Alignment::Center);
    for n in tracker::PAGE_SIZES {
        pager = pager.push(button(text(n.to_string()).size(tokens::FS_SM)).on_press(Msg::Filter(Change::PageSize(n))).padding([4.0, tokens::S2]).style(style::button::tab(n == f.page_size)));
    }
    pager = pager.push(ghost("Previous", (page > 1).then(|| Msg::Filter(Change::Page(page - 1)))));
    for n in tracker::page_numbers(page, pages) {
        pager = pager.push(match n {
            Some(n) => Element::from(button(text(n.to_string()).size(tokens::FS_SM)).on_press(Msg::Filter(Change::Page(n))).padding([4.0, tokens::S2]).style(style::button::tab(n == page))),
            None => muted("…"),
        });
    }
    pager = pager.push(ghost("Next", (page < pages).then(|| Msg::Filter(Change::Page(page + 1)))));
    column![top, ui::scroll(table).height(Length::Fill), ui::separator(), pager].spacing(tokens::S3).padding([tokens::S3, tokens::S4]).width(Length::Fill).into()
}

fn standing(view: &FilesView) -> Element<'_, Msg> {
    let s = &view.standing;
    let mut col = column![head("Your standing"), text(tracker::level_label(view)).size(tokens::FS_HEAD).font(fonts::BOLD).style(style::text::strong)].spacing(tokens::S3);
    if let Some(next) = &s.next {
        let pct = (next.progress * 100.0).round();
        let need = if next.bytes_needed > 0 { format!("Seed {} more", format_bytes(next.bytes_needed as f64)) } else { "Enough bytes seeded".into() };
        let members = if next.members_needed > 0 { format!(" to {} more members you haven’t served before.", next.members_needed) } else { ".".into() };
        col = col.push(column![
            row![muted(format!("To Level {} · {}", next.level, next.name)), Space::new().width(Length::Fill), muted(format!("{pct}%"))],
            progress_bar(0.0..=1.0, next.progress as f32).girth(6),
            muted(format!("{need}{members}")),
        ]
        .spacing(tokens::S1));
    }
    let ratio = s.ratio.map_or("—".to_string(), |r| format!("{r:.2}"));
    for (k, v) in [("Ratio", ratio), ("Uploaded", format_bytes(s.uploaded as f64)), ("Downloaded", format_bytes(s.downloaded as f64)), ("Served", format!("{} members", s.served_members))] {
        col = col.push(row![muted(k), Space::new().width(Length::Fill), text(v).size(tokens::FS_UI).font(fonts::SEMIBOLD)]);
    }
    let decay = if view.rules.decay_days > 0 { format!(", and credit fades after {} days without seeding", view.rules.decay_days) } else { String::new() };
    col = col.push(muted(format!("Reputation comes from signed receipts that members send when they finish downloading from you. Each member counts once{decay}.")));
    ui::scroll(col.padding(tokens::S4)).width(260).height(Length::Fill).into()
}

fn file_page<'a>(state: &'a State, view: &'a FilesView, l: &'a ListingView, community: &'a str) -> Element<'a, Msg> {
    let category = view.categories.iter().find(|c| c.id == l.category);
    let own = state.transfers().iter().find(|t| t.message_id == format!("files:{community}:{}", l.id));
    let crumb = row![ghost("← Files", Some(Msg::Filter(Change::Open(None)))), muted("›"), muted(category.map_or("", |c| c.name.as_str()))].spacing(tokens::S2).align_y(Alignment::Center);
    let tags = row(l.tags.iter().map(|t| ui::pill(format!("#{t}"), ui::Pill::Neutral))).spacing(tokens::S1);
    let info = column![
        text(&l.name).size(tokens::FS_TITLE).font(fonts::BOLD).style(style::text::strong),
        muted(format!("{} · {} · Added {} by {}", l.kind, format_bytes(l.size as f64), date(l.added_ms), l.lister_name)),
        tags,
    ]
    .spacing(tokens::S1)
    .width(Length::Fill);
    let mut side = column![].spacing(tokens::S1).align_x(Alignment::End);
    side = side.push(match l.local.as_str() {
        "downloaded" | "seeding" | "paused" => {
            let label = match l.local.as_str() {
                "downloaded" => "Downloaded",
                "paused" => "Seeding paused",
                _ if l.folder.is_some() => "You seed this folder",
                _ => "You seed this file",
            };
            text(label).size(tokens::FS_SM).font(fonts::SEMIBOLD).style(style::text::success).into()
        }
        "downloading" => {
            let p = own.map_or(l.progress, |t| state.progress_of(t));
            let rate = own.filter(|t| t.rate_bps > 0).map(|t| format!(" · {}/s", format_bytes(t.rate_bps as f64))).unwrap_or_default();
            text(format!("Downloading · {}%{rate}", (p * 100.0).round())).size(tokens::FS_SM).font(fonts::SEMIBOLD).into()
        }
        _ => primary(
            format!("Download · {}", format_bytes(l.size as f64)),
            Some(Msg::Download { community: community.to_string(), listing: l.id.clone(), folder: l.folder.is_some(), anyway: false }),
        ),
    });
    side = side.push(muted(format!("From {} {}", l.seeders, if l.seeders == 1 { "seeder" } else { "seeders" })));
    if let Some(over) = &l.over_limit {
        side = side.push(text(over).size(tokens::FS_META).style(style::text::accent));
    }
    if l.size > RELEASED_LIMIT {
        side = side.push(muted(OLDER_VERSIONS_NOTE));
    }
    if l.can_edit {
        side = side.push(ghost("Remove listing", Some(Msg::AskRemoveListing { community: community.to_string(), listing: l.id.clone() })));
    }
    let mut page = column![crumb, row![info, side].spacing(tokens::S4)].spacing(tokens::S4).padding(tokens::S6);
    if let Some(d) = l.danger {
        page = page.push(text(danger_text(d)).size(tokens::FS_SM).style(style::text::danger));
    }
    if !l.description.is_empty() {
        page = page.push(text(&l.description).size(tokens::FS_BODY));
    }
    let fp = &l.fingerprint;
    let short_fp = if fp.len() > 12 { format!("b3:{}…{}", &fp[..6], &fp[fp.len() - 6..]) } else { format!("b3:{fp}") };
    let mut facts = vec![
        (if l.folder.is_some() { "Contents fingerprint" } else { "Fingerprint" }, short_fp),
        ("Size", format!("{} · {} bytes", format_bytes(l.size as f64), l.size)),
        match &l.folder {
            Some(folder) => ("Files", folder.files.to_string()),
            None => ("Pieces", format!("{} × 64 KiB", l.pieces)),
        },
        ("Category", category.map_or(String::new(), |c| c.name.clone())),
        ("Encryption", "AES-256-GCM, server key".into()),
    ];
    if let Some(folder) = category.and_then(|c| c.folder.clone()) {
        facts.insert(4, ("Linked folder", folder));
    }
    for (k, v) in facts {
        page = page.push(row![container(muted(k)).width(160), text(v).size(tokens::FS_UI).style(style::text::strong)]);
    }
    page = page.push(column![
        text(format!("Downloaded completely {} {}", l.completed, if l.completed == 1 { "time" } else { "times" })).size(tokens::FS_SM),
        text(format!("First listed by {} · {}", l.lister_name, date(l.added_ms))).size(tokens::FS_SM),
    ]);
    if !l.also_listed_by.is_empty() {
        page = page.push(muted(format!("Also listed by {} (same file, merged)", l.also_listed_by.join(", "))));
    }
    if let Some(path) = &l.local_path {
        let p = std::path::PathBuf::from(path);
        let mut local = row![muted(path.as_str())].spacing(tokens::S2).align_y(Alignment::Center);
        // A file that can run code is never opened from the app; Show in folder still works.
        if l.danger.is_none() && l.folder.is_none() {
            local = local.push(small("Open", Some(Msg::OpenFile(p.clone()))));
        }
        local = local.push(small("Show in folder", Some(Msg::RevealFile(p))));
        page = page.push(local);
    }
    page = page.push(
        container(column![
            text("Every piece is checked against the file’s fingerprint as it arrives, so a bad seeder can’t slip in wrong bytes.").size(tokens::FS_SM),
            text("Nothing is opened until the whole file is in and verified.").size(tokens::FS_SM),
        ])
        .padding(tokens::S4)
        .style(style::container::card),
    );
    ui::scroll(page).height(Length::Fill).into()
}

fn danger_text(d: dissent_core::Danger) -> String {
    use dissent_core::Danger;
    use dissent_ui_model::format::FileDanger;
    let kind = match d {
        Danger::Program => FileDanger::Program,
        Danger::Installer => FileDanger::Installer,
        Danger::Script => FileDanger::Script,
        Danger::Shortcut => FileDanger::Shortcut,
        Danger::Macro => FileDanger::Macro,
        Danger::DiskImage => FileDanger::DiskImage,
        Danger::Unchecked => FileDanger::Unchecked,
    };
    format!("{} Dissent will not open it for you, and has not scanned it. Run it only if you trust the sender.", kind.text())
}

/// "Oct 29" in local time.
fn date(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.with_timezone(&chrono::Local).format("%b %-d").to_string()).unwrap_or_default()
}
