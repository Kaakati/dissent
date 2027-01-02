//! Drawing the files area's pages. Pure functions of the state.

use dissent_core::tracker::catalog::{FilesView, ListingView};
use dissent_core::TransferView;
use dissent_ui_model::format::{format_bytes, limit_label, DEFAULT_LIMIT, OLDER_VERSIONS_NOTE, RELEASED_LIMIT};
use dissent_ui_model::transfer::Route;
use iced::widget::text::{IntoFragment, Wrapping};
use iced::widget::{column, container, row, Space};
use iced::{Alignment, Color, Element, Length};

use super::tracker::{self, Change, Health, SortKey};
use super::transfers;
use super::{saved, Msg, Page, State};
use crate::ui::atoms::{
    btn_choice, btn_icon, btn_sm, button_with, checkbox as kit_checkbox, column_title, file_type_tile, label, lh, muted_compact, overline_compact, progress_transfer,
    pill_tall, radio as kit_radio, route_tag, surface, tip, ButtonKind, IconButton, LabelScale, Round, Scale, Surface, TileSize, TipPosition, Tone, Typeset, Weight,
};
use crate::ui::molecules::{banner, count_tab, search_field, transfer_progress, BannerKind};
use crate::ui::organisms::header_bar;
use crate::ui::palette::STORE_SEGMENTS;
use crate::ui::{self, organisms, templates, tokens, Palette};

fn small<'a>(label: impl IntoFragment<'a>, msg: Option<Msg>) -> Element<'a, Msg> {
    btn_sm(label, msg, ButtonKind::Secondary).into()
}

fn ghost<'a>(label: impl IntoFragment<'a>, msg: Option<Msg>) -> Element<'a, Msg> {
    btn_sm(label, msg, ButtonKind::Ghost).into()
}

/// A tooltip under `content`.
fn tip_below<'a>(content: impl Into<Element<'a, Msg>>, label: impl Into<String>) -> Element<'a, Msg> {
    tip(content, label.into(), TipPosition::Bottom)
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
        body = body.push(banner(BannerKind::Error, e, vec![btn_sm("Dismiss", Some(Msg::DismissError), ButtonKind::Ghost).into()]));
    }
    body = body.push(page);
    let mut layers: Vec<organisms::Layer<'_, Msg>> = super::adding::layer(state).into_iter().collect();
    layers.extend(state.ask.as_ref().map(|c| c.layer(|_| Msg::Confirm, Msg::Dismiss)));
    templates::host(body, layers)
}

// ---- Transfers ----

/// The page header in the chat header's place (`.chat-header`): `title` and what follows it, 56 px over a line.
fn page_header<'a>(title: &'a str, after: Element<'a, Msg>) -> Element<'a, Msg> {
    let r = row![label(title, Scale::Head).weight(Weight::Bold).tone(Tone::Strong).wrapping(Wrapping::None), after].spacing(tokens::S2).align_y(Alignment::Center);
    header_bar(r.into(), None)
}

/// A header tab (`TransfersTabs`, the Files tabs): the label and its count.
fn header_tab<'a>(label: &'a str, count: usize, on: bool, msg: Msg) -> Element<'a, Msg> {
    count_tab(label, count, on, msg)
}

/// The transfers table's columns, after `2.2fr 110px 1.5fr 1.6fr 96px` (file, direction, route, progress, actions).
/// The web UI's "Shared in" column read fields the engine never sent, so it is left out.
const T_FILE: u16 = 22;
const T_ROUTE: u16 = 12;
const T_PROGRESS: u16 = 21;

fn transfer_cells<'a>(file: impl Into<Element<'a, Msg>>, dir: impl Into<Element<'a, Msg>>, route: impl Into<Element<'a, Msg>>, progress: impl Into<Element<'a, Msg>>, actions: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    row![
        container(file.into()).width(Length::FillPortion(T_FILE)),
        container(dir.into()).width(110),
        container(route.into()).width(Length::FillPortion(T_ROUTE)),
        container(progress.into()).width(Length::FillPortion(T_PROGRESS)),
        container(actions.into()).width(96).align_right(96),
    ]
    .spacing(tokens::S4)
    .align_y(Alignment::Center)
    .into()
}

fn transfers_page(state: &State) -> Element<'_, Msg> {
    let all = state.transfers();
    let tabs = row(transfers::Tab::ALL.map(|t| header_tab(t.label(), transfers::of_tab(all, t).len(), t == state.transfer_tab, Msg::TransferTab(t)))).spacing(tokens::S2);
    let list = transfers::of_tab(all, state.transfer_tab);
    let header = container(transfer_cells(overline_compact("File"), overline_compact("Direction"), overline_compact("Route"), overline_compact("Progress"), overline_compact("Actions"))).height(40).center_y(40).padding([0.0, tokens::S3]);
    let mut rows = column![header];
    if list.is_empty() {
        rows = rows.push(container(label(state.transfer_tab.empty(), Scale::Sm).tone(Tone::Muted)).center_x(Length::Fill).padding(iced::Padding { top: 64.0, ..Default::default() }));
    }
    for t in list {
        rows = rows.push(transfer_row(state, t));
    }
    // The header spans the list and the storage column, which starts under its line (as the chat's right column).
    let main = ui::atoms::scroll(container(rows).padding([tokens::S4, tokens::S6])).height(Length::Fill);
    column![page_header("Transfers", tabs.into()), row![main, ui::organisms::right_column(storage(state), tokens::RIGHT_W)].height(Length::Fill)].width(Length::Fill).into()
}

/// The route tag, its note and its colour, from what the engine reports: how many sources a download has, or that it
/// waits. The engine does not say whether a link is direct or relayed, so the note claims only what holds either way,
/// unless the IP is hidden through Tor, when every link is relayed.
fn route_of(t: &TransferView, route: Route) -> (String, Option<&'static str>, fn(&Palette) -> Color) {
    let n = t.sources.len().max(t.peers);
    let hint = Some(route.hint());
    match (t.direction.as_str(), t.state.as_str()) {
        (_, "failed") => ("Failed".into(), None, |p| p.danger_text),
        (_, "waiting") => ("Waiting".into(), Some("No one who has it is online"), |p| p.muted),
        ("upload", _) => ("Peer to peer".into(), hint, |p| p.success_text),
        _ if n > 1 => (format!("{n} sources"), hint, |p| p.success_text),
        _ if n == 1 => ("Peer to peer".into(), hint, |p| p.success_text),
        _ => (String::new(), None, |p| p.muted),
    }
}

fn transfer_row<'a>(state: &'a State, t: &'a TransferView) -> Element<'a, Msg> {
    let tile = file_type_tile(transfers::ext_label(&t.name), TileSize::Tall);
    let file = row![
        tile,
        column![
            label(t.name.as_str(), Scale::Ui).weight(Weight::Semibold).tone(Tone::Strong).wrapping(Wrapping::None),
            label(format_bytes(t.size as f64), Scale::Caption).tone(Tone::Muted),
        ]
    ]
    .spacing(tokens::S2)
    .align_y(Alignment::Center);
    let (tag, note, color) = route_of(t, state.route());
    let mut route = column![].spacing(4);
    if !tag.is_empty() {
        route = route.push(route_tag(tag, color));
    }
    if let Some(n) = note {
        route = route.push(label(n, Scale::Meta).tone(Tone::Muted));
    }
    let p = state.progress_of(t);
    let (line, bar) = transfers::line_of(t, p, state.live_of(t));
    let progress = transfer_progress(bar.then_some(p as f32), line.tone.into(), &line.percent, &line.detail);
    let actions = row(transfers::actions(t).into_iter().map(|a| round_action(&state.icons, a, Msg::Transfer(t.id.clone(), a)))).spacing(6);
    let cells = transfer_cells(file, label(transfers::direction(t), Scale::Sm), route, progress, actions);
    // `min-h-18 px-s-3 py-2.5` with a line along its top.
    column![ui::atoms::separator(), container(cells).padding([10.0, tokens::S3]).height(Length::Shrink).center_y(Length::Shrink)].into()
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
    let b = IconButton::new(icons, icon, ButtonKind::Round(Round::Sidebar)).glyph(icons, icon, tokens::ICON_SM, |p| p.text).size(36.0).on_press(msg);
    tip(b, a.label(), TipPosition::Top)
}

/// An outline button (`variant="outline"`); `pressed` adds the selected fill and an accent edge.
fn outline<'a>(label: &'a str, pressed: bool, msg: Option<Msg>, height: f32) -> Element<'a, Msg> {
    btn_choice(label, pressed, msg, height).into()
}

fn storage(state: &State) -> Element<'_, Msg> {
    let mut col = column![
        column_title("Storage"),
        label("Partial and cancelled downloads are kept for 24 hours so they can resume, then cleared.", Scale::Sm).tone(Tone::Muted),
    ]
    .spacing(tokens::S4)
    .padding(tokens::S4)
    .width(Length::Fill);
    if let Some(s) = state.stats() {
        let mut meter = column![row![label("Encrypted file store", Scale::Ui).width(Length::Fill), label(transfers::used_label(s), Scale::Ui)]].spacing(tokens::S2);
        let segs = transfers::segments(s);
        let mut bar = row![].height(6);
        let mut used = 0u16;
        for (seg, color) in segs.iter().zip(STORE_SEGMENTS) {
            let w = (seg.share * 1000.0).round() as u16;
            if w > 0 {
                used += w;
                bar = bar.push(surface(Space::new(), Surface::FillColor(color)).width(Length::FillPortion(w)).height(6));
            }
        }
        if used < 1000 {
            bar = bar.push(Space::new().width(Length::FillPortion(1000 - used)).height(6));
        }
        meter = meter.push(surface(bar, Surface::Patch(|p| p.elevated, 3.0)).width(Length::Fill).height(6).clip(true));
        let mut legend = column![].spacing(4);
        for (seg, color) in segs.iter().zip(STORE_SEGMENTS) {
            legend = legend.push(
                row![
                    surface(Space::new(), Surface::PatchColor(color, 2.0)).width(8).height(8),
                    label(seg.label, Scale::Meta).tone(Tone::Muted).width(Length::Fill),
                    label(format_bytes(seg.bytes as f64), Scale::Meta).tone(Tone::Muted),
                ]
                .spacing(tokens::S2)
                .align_y(Alignment::Center),
            );
        }
        col = col.push(meter.push(legend));
    }
    let max = state.max_download().unwrap_or(DEFAULT_LIMIT);
    col = col.push(
        surface(
            column![
                label("Largest file you’ll accept", Scale::Ui).weight(Weight::Semibold).tone(Tone::Strong),
                label(format!("{}. Larger files never download on their own; you can still choose to download one.", limit_label(max)), Scale::Caption)
                    .line_height(lh(18.0)).tone(Tone::Muted)
                    .align_x(Alignment::Center),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
            Surface::Patch(|p| p.sidebar, tokens::R2),
        )
        .padding(tokens::S4)
        .width(Length::Fill),
    );
    if let Some(settings) = state.settings() {
        let opts: Vec<Element<'_, Msg>> = transfers::AUTO_ACCEPT.iter().map(|(bytes, label)| outline(label, settings.auto_accept_bytes == *bytes, Some(Msg::AutoAccept(*bytes)), 32.0)).collect();
        col = col.push(column![label("Auto-accept files up to", Scale::Sm).weight(Weight::Semibold).tone(Tone::Strong), row(opts).spacing(tokens::S2).wrap()].spacing(tokens::S2));
        let mut folder = column![
            label("Save downloads to", Scale::Sm).weight(Weight::Semibold).tone(Tone::Strong),
            label(&settings.download_dir, Scale::Meta).tone(Tone::Muted),
        ]
        .spacing(tokens::S2);
        if let Some(problem) = state.dir_error().or(settings.download_dir_problem.as_deref()) {
            folder = folder.push(label(problem, Scale::Sm).tone(Tone::Danger));
        }
        folder = folder.push(outline("Change", false, Some(Msg::ChangeDownloadDir), tokens::BTN_H));
        if !settings.download_dir_is_default {
            folder = folder.push(ghost("Reset to default", Some(Msg::ResetDownloadDir)));
        }
        folder = folder.push(label("Downloads already running finish in the folder they started in. New ones and retries use this one.", Scale::Meta).tone(Tone::Muted));
        col = col.push(folder);
    }
    ui::atoms::scroll(col).height(Length::Fill).into()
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
            label("No saved messages", Scale::Body).weight(Weight::Semibold),
            muted_compact("Use Bookmark Message in a message's menu to keep it here."),
        ]
        .spacing(tokens::S1)
        .align_x(Alignment::Center)
        .max_width(420);
        return column![header, container(empty).center(Length::Fill)].into();
    }
    let mut col = column![].spacing(tokens::S2).padding(tokens::S4);
    if bookmarks.is_empty() {
        col = col.push(container(muted_compact("No saved messages.")).padding([tokens::S2, 0.0]));
    }
    for b in bookmarks {
        let jump = b.place.clone().map(|place| Msg::Jump(dissent_ui_model::links::MessageLink { place, message_id: b.message_id.clone() }));
        col = col.push(saved_row(b, row![small("Jump", jump), ghost("Remove", Some(Msg::Unsave(b.id.clone())))].spacing(tokens::S2).into(), kit, images));
    }
    if !saved.reminders.is_empty() {
        col = col.push(container(overline_compact("Reminders")).padding([tokens::S3, 0.0]));
        for r in &saved.reminders {
            let jump = r.place.clone().map(|place| Msg::Jump(dissent_ui_model::links::MessageLink { place, message_id: r.message_id.clone() }));
            let due = label(format!("Due {}", saved::when(r.when_ms)), Scale::Meta).tone(Tone::Accent);
            col = col.push(saved_row(r, row![due, small("Jump", jump), ghost("Cancel reminder", Some(Msg::CancelReminder(r.id.clone())))].spacing(tokens::S2).align_y(Alignment::Center).into(), kit, images));
        }
    }
    column![header, ui::atoms::scroll(col).height(Length::Fill)].into()
}

/// A saved message as the chat draws it, read-only (`<MessageRow readOnly start />` in a `bg-panel` row), with its
/// actions at the right.
fn saved_row<'a>(r: &'a saved::Row, actions: Element<'a, Msg>, kit: &'a ui::Kit, images: Option<&'a ui::images::ImageCache>) -> Element<'a, Msg> {
    // The row sends nothing; the map only gives it this area's message type.
    let message = crate::areas::chat::saved_row(&r.item, &r.item.author_name, kit, images, r.avatar.as_deref()).map(|()| Msg::Opened(Ok(())));
    let line = row![container(message).width(Length::Fill), container(actions).padding(iced::Padding { top: tokens::S2, ..Default::default() })].spacing(tokens::S3).align_y(Alignment::Start);
    surface(line, Surface::Patch(|p| p.panel, tokens::R2))
        .padding(iced::Padding { top: tokens::S2, right: tokens::S3, bottom: tokens::S2, left: 0.0 })
        .width(Length::Fill)
        .into()
}

// ---- Tracker ----

fn tracker_page<'a>(state: &'a State, community: &'a str) -> Element<'a, Msg> {
    let Some(view) = state.catalog() else { return container(muted_compact("Loading files…")).padding(tokens::S6).into() };
    let f = &state.filters;
    let tabs = row(tracker::Tab::ALL.map(|t| header_tab(t.label(), tracker::tab_count(view, t), t == f.tab, Msg::Filter(Change::Tab(t))))).spacing(tokens::S2);
    let body: Element<'a, Msg> = match f.open.as_ref().and_then(|id| view.listings.iter().find(|l| &l.id == id)) {
        Some(l) => file_page(state, view, l, community),
        None => row![filters(view, f, &state.icons), listings(view, f, &state.icons, community), standing(view)].height(Length::Fill).into(),
    };
    column![page_header("Files", tabs.into()), body].height(Length::Fill).into()
}

fn filters<'a>(view: &'a FilesView, f: &'a tracker::Filters, icons: &ui::Icons) -> Element<'a, Msg> {
    let pick = |name: String, count: Option<usize>, on: bool, msg: Msg| -> Element<'a, Msg> {
        let mut r = row![label(name, Scale::Ui).width(Length::Fill)];
        if let Some(c) = count {
            r = r.push(label(c.to_string(), Scale::Meta));
        }
        button_with(r, ButtonKind::Row { selected: on }).on_press(msg).width(Length::Fill).padding([6.0, tokens::S2]).into()
    };
    let mut categories = row![container(overline_compact("Categories")).width(Length::Fill)].align_y(Alignment::Center);
    if view.can_manage {
        categories = categories.push(tip_below(
            IconButton::new(icons, ui::Icon::Plus, ButtonKind::Icon).size(24.0).on_press(Msg::Add(super::adding::Msg::NewCategory)),
            "New category",
        ));
    }
    let mut col = column![categories, pick("All files".into(), Some(view.listings.len()), f.category.is_none(), Msg::Filter(Change::Category(None)))].spacing(tokens::S1);
    for c in &view.categories {
        let name = if c.readable { c.name.clone() } else { "Locked category".into() };
        col = col.push(pick(name, Some(c.files as usize), f.category.as_deref() == Some(&c.id), Msg::Filter(Change::Category(Some(c.id.clone())))));
    }
    col = col.push(container(overline_compact("Type")).padding([tokens::S2, 0.0]));
    for t in &view.all_types {
        col = col.push(kit_checkbox(!f.hidden_types.contains(t)).label(t.as_str()).label_scale(Scale::Ui).on_toggle(move |_| Msg::Filter(Change::ToggleType(t.clone()))));
    }
    let tags = tracker::top_tags(view);
    if !tags.is_empty() {
        col = col.push(container(overline_compact("Tags")).padding([tokens::S2, 0.0]));
        let chips = tags.into_iter().map(|t| {
            let on = f.tag.as_deref() == Some(t.as_str());
            button_with(label(format!("#{t}"), Scale::Sm), ButtonKind::Tab { selected: on }).on_press(Msg::Filter(Change::Tag(t))).padding([2.0, tokens::S2]).into()
        });
        col = col.push(row(chips).spacing(tokens::S1).wrap());
    }
    col = col.push(container(overline_compact("Health")).padding([tokens::S2, 0.0]));
    for (h, name, hint) in Health::ALL {
        col = col.push(row![
            kit_radio(name, h, Some(f.health), |h| Msg::Filter(Change::Health(h))).label_scale(Scale::Ui).width(Length::Fill),
            label(hint, Scale::Meta).tone(Tone::Muted)
        ]
        .align_y(Alignment::Center));
    }
    ui::atoms::scroll(col.padding(tokens::S2)).width(220).height(Length::Fill).into()
}

fn listings<'a>(view: &'a FilesView, f: &'a tracker::Filters, icons: &ui::Icons, community: &'a str) -> Element<'a, Msg> {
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
        search_field(icons, "Search files", &f.query, |q| Msg::Filter(Change::Query(q))),
        container(label(format!("{total} {} · {line}", if total == 1 { "file" } else { "files" }), Scale::Sm).tone(Tone::Muted).wrapping(Wrapping::None)).width(Length::Fill).clip(true),
        tip_below(
            btn_icon(icons, ui::Icon::Plus, "Add files", add_files.as_ref().map(|_| Msg::Add(super::adding::Msg::AddFiles)), ButtonKind::Primary),
            match &add_files { Some(t) => format!("Add files to {}", t.name), None if view.categories.is_empty() => "No categories yet".into(), None => "You cannot add to this category".into() },
        ),
        tip_below(
            btn_icon(icons, ui::Icon::FolderPlus, "Add folder", can_add_any.then_some(Msg::Add(super::adding::Msg::AddFolder)), ButtonKind::Secondary),
            if can_add_any { "Add a whole folder, seeded where it is" } else { "No category you can add to" },
        ),
    ]
    .spacing(tokens::S3)
    .align_y(Alignment::Center);
    // Numbers and dates get fixed widths that fit their titles; the words share what is left, the name most of it.
    let width = |k: SortKey| match k {
        SortKey::Name => Length::FillPortion(3),
        SortKey::Category | SortKey::Uploader => Length::FillPortion(1),
        SortKey::Size => Length::Fixed(64.0),
        SortKey::Seeders | SortKey::Leechers | SortKey::Added => Length::Fixed(60.0),
        SortKey::Completed => Length::Fixed(56.0),
    };
    // Short titles for the number columns, so they fit their fixed widths; the summary line keeps the full words.
    let title = |k: SortKey| match k {
        SortKey::Seeders => "SEEDS",
        SortKey::Leechers => "LEECH",
        SortKey::Completed => "DONE",
        k => k.label(),
    };
    // Between two side rails the table is only about 800 px wide, so the uploader rides in the line under each name
    // ("by Maya · #tags") instead of taking a column of its own.
    let keys = [SortKey::Name, SortKey::Category, SortKey::Size, SortKey::Seeders, SortKey::Leechers, SortKey::Completed, SortKey::Added];
    // Counts and sizes line up on their right edge, as numbers in a table should; words stay on the left.
    let numeric = |k: SortKey| matches!(k, SortKey::Size | SortKey::Seeders | SortKey::Leechers | SortKey::Completed);
    let cell = move |k: SortKey, c: Element<'a, Msg>| -> Element<'a, Msg> {
        let c = container(c).width(width(k)).clip(true);
        if numeric(k) { c.align_right(width(k)).into() } else { c.into() }
    };
    let mut header = row(keys.map(|k| {
        let on = f.sort == k;
        let mark = if on { if f.desc { " ▼" } else { " ▲" } } else { "" };
        let title = label(format!("{}{mark}", title(k).to_uppercase()), Scale::Meta).weight(Weight::Semibold).tone(if on { Tone::Strong } else { Tone::Muted }).wrapping(Wrapping::None);
        let title = if numeric(k) { container(title).align_right(Length::Fill) } else { container(title).width(Length::Fill) };
        cell(k, button_with(title, ButtonKind::Ghost).on_press(Msg::Filter(Change::Sort(k))).padding(0).width(Length::Fill).into())
    }))
    .spacing(COL_GAP)
    .padding([0.0, tokens::S2]);
    header = header.push(Space::new().width(ACTION_W));
    let mut table = column![header, ui::atoms::separator()].spacing(tokens::S1);
    for l in &rows[range.clone()] {
        let health = Health::of(l);
        let tile = file_type_tile(if l.folder.is_some() { "DIR".to_string() } else { transfers::ext_label(&l.name) }, TileSize::Wide);
        let tags = std::iter::once(format!("by {}", l.lister_name)).chain(l.tags.iter().take(3).map(|t| format!("#{t}"))).collect::<Vec<_>>().join(" · ");
        let name = row![
            tile,
            column![label(&l.name, Scale::Ui).weight(Weight::Medium).tone(Tone::Strong).wrapping(Wrapping::WordOrGlyph), label(tags, Scale::Meta).tone(Tone::Muted).wrapping(Wrapping::None)].spacing(2)
        ]
        .spacing(tokens::S3)
        .align_y(Alignment::Center);
        // Health reads at a glance: the seeder count in a green, amber or red pill, the same bands as the filter.
        let seeders = pill_tall(
            l.seeders.to_string(),
            match health {
                Health::Well => ui::Pill::Success,
                Health::Needs => ui::Pill::Warn,
                _ => ui::Pill::Danger,
            },
        );
        let cells: [Element<'a, Msg>; 7] = [
            container(name).clip(true).into(),
            label(cats.get(l.category.as_str()).copied().unwrap_or(""), Scale::Ui).tone(Tone::Muted).wrapping(Wrapping::None).into(),
            label(format_bytes(l.size as f64), Scale::Ui).into(),
            seeders,
            label(l.leechers.to_string(), Scale::Ui).tone(if l.leechers > 0 { Tone::Body } else { Tone::Muted }).into(),
            label(l.completed.to_string(), Scale::Ui).tone(if l.completed > 0 { Tone::Body } else { Tone::Muted }).into(),
            label(date(l.added_ms), Scale::Ui).tone(Tone::Muted).into(),
        ];
        let mut cells = row(cells.into_iter().zip(keys).map(|(c, k)| cell(k, c))).spacing(COL_GAP).align_y(Alignment::Center);
        cells = cells.push(container(row_action(l, icons, community)).align_right(ACTION_W));
        table = table.push(
            button_with(cells, ButtonKind::Row { selected: false }).on_press(Msg::Filter(Change::Open(Some(l.id.clone())))).padding([tokens::S2, tokens::S2]).width(Length::Fill),
        );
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
            table = table.push(container(label(note, Scale::Body).tone(Tone::Muted)).center_x(Length::Fill).padding(tokens::S8));
        } else {
            table = table.push(
                container(btn_icon(icons, ui::Icon::Plus, "Create the first category", Some(Msg::Add(super::adding::Msg::NewCategory)), ButtonKind::Primary))
                    .center_x(Length::Fill)
                    .padding(tokens::S8),
            );
        }
    }
    if view.locked > 0 {
        table = table.push(muted_compact(format!("{} more are locked until a member shares this server’s files key.", view.locked)));
    }
    let showing = if total == 0 { "Nothing to show".to_string() } else { format!("Showing {}–{} of {total}", range.start + 1, range.end) };
    let mut pager = row![label(showing, Scale::Sm).tone(Tone::Muted).width(Length::Fill), muted_compact("Per page")].spacing(tokens::S2).align_y(Alignment::Center);
    for n in tracker::PAGE_SIZES {
        pager = pager.push(button_with(label(n.to_string(), Scale::Sm), ButtonKind::Tab { selected: n == f.page_size }).on_press(Msg::Filter(Change::PageSize(n))).padding([4.0, tokens::S2]));
    }
    pager = pager.push(ghost("Previous", (page > 1).then(|| Msg::Filter(Change::Page(page - 1)))));
    for n in tracker::page_numbers(page, pages) {
        pager = pager.push(match n {
            Some(n) => Element::from(button_with(label(n.to_string(), Scale::Sm), ButtonKind::Tab { selected: n == page }).on_press(Msg::Filter(Change::Page(n))).padding([4.0, tokens::S2])),
            None => muted_compact("…").into(),
        });
    }
    pager = pager.push(ghost("Next", (page < pages).then(|| Msg::Filter(Change::Page(page + 1)))));
    column![top, ui::atoms::scroll(table).height(Length::Fill), ui::atoms::separator(), pager].spacing(tokens::S3).padding([tokens::S3, tokens::S4]).width(Length::Fill).into()
}

/// The row's last column: what this device has of the file, or a one-click download, so a file can be fetched
/// straight from the list without opening its page first.
fn row_action<'a>(l: &'a ListingView, icons: &ui::Icons, community: &'a str) -> Element<'a, Msg> {
    match l.local.as_str() {
        "downloaded" => pill_tall("Downloaded", ui::Pill::Success),
        "seeding" => pill_tall("Seeding", ui::Pill::Success),
        "paused" => pill_tall("Paused", ui::Pill::Muted),
        "downloading" => label(dissent_ui_model::transfer::percent_label(l.progress), Scale::Sm).weight(Weight::Semibold).tone(Tone::Accent).into(),
        _ => tip_below(
            IconButton::new(icons, ui::Icon::Download, ButtonKind::Icon)
                .size(28.0)
                .on_press(Msg::Download { community: community.to_string(), listing: l.id.clone(), folder: l.folder.is_some(), anyway: false }),
            format!("Download · {}", format_bytes(l.size as f64)),
        ),
    }
}

/// The gap between the listings' columns: wide enough that the upper-case titles never run together.
const COL_GAP: f32 = tokens::S3;

/// The width of the listings' last column, which holds [`row_action`].
const ACTION_W: f32 = 88.0;

fn standing(view: &FilesView) -> Element<'_, Msg> {
    let s = &view.standing;
    let mut col = column![overline_compact("Your standing"), label(tracker::level_label(view), Scale::Head).weight(Weight::Bold).tone(Tone::Strong)].spacing(tokens::S3);
    if let Some(next) = &s.next {
        let pct = (next.progress * 100.0).round();
        let need = if next.bytes_needed > 0 { format!("Seed {} more", format_bytes(next.bytes_needed as f64)) } else { "Enough bytes seeded".into() };
        let members = if next.members_needed > 0 { format!(" to {} more members you haven’t served before.", next.members_needed) } else { ".".into() };
        col = col.push(column![
            row![muted_compact(format!("To Level {} · {}", next.level, next.name)), Space::new().width(Length::Fill), muted_compact(format!("{pct}%"))],
            // On the chat colour the rail track would vanish: the strong border colour, as the theme's default bar had.
            progress_transfer(next.progress as f32, ui::atoms::BarTone::Active),
            muted_compact(format!("{need}{members}")),
        ]
        .spacing(tokens::S1));
    }
    // The four numbers as a card of label-value rows split by hairlines, so they read as one block of stats
    // rather than loose lines in the rail.
    let ratio = s.ratio.map_or("No ratio yet".to_string(), |r| format!("{r:.2}"));
    let mut stats = column![].spacing(tokens::S2);
    let facts = [("Ratio", ratio), ("Uploaded", format_bytes(s.uploaded as f64)), ("Downloaded", format_bytes(s.downloaded as f64)), ("Served", format!("{} members", s.served_members))];
    for (i, (k, v)) in facts.into_iter().enumerate() {
        if i > 0 {
            stats = stats.push(ui::atoms::separator());
        }
        stats = stats.push(row![muted_compact(k), Space::new().width(Length::Fill), label(v, Scale::Ui).weight(Weight::Semibold).tone(Tone::Strong)].align_y(Alignment::Center));
    }
    col = col.push(surface(stats, Surface::Card).padding(tokens::S3));
    let decay = if view.rules.decay_days > 0 { format!(", and credit fades after {} days without seeding", view.rules.decay_days) } else { String::new() };
    col = col.push(muted_compact(format!("Reputation comes from signed receipts that members send when they finish downloading from you. Each member counts once{decay}.")));
    ui::atoms::scroll(col.padding(tokens::S4)).width(260).height(Length::Fill).into()
}

fn file_page<'a>(state: &'a State, view: &'a FilesView, l: &'a ListingView, community: &'a str) -> Element<'a, Msg> {
    let icons = &state.icons;
    let category = view.categories.iter().find(|c| c.id == l.category);
    let own = state.transfers().iter().find(|t| t.message_id == format!("files:{community}:{}", l.id));
    let crumb = row![ghost("← Files", Some(Msg::Filter(Change::Open(None)))), muted_compact("›"), muted_compact(category.map_or("", |c| c.name.as_str()))].spacing(tokens::S2).align_y(Alignment::Center);

    // The header card: what the file is on the left, what you can do with it on the right, in one place.
    let tile = file_type_tile(if l.folder.is_some() { "DIR".to_string() } else { transfers::ext_label(&l.name) }, TileSize::Tall);
    let tags = row(l.tags.iter().map(|t| ui::atoms::pill(format!("#{t}"), ui::Pill::Neutral))).spacing(tokens::S1);
    let info = column![
        label(&l.name, Scale::Title).weight(Weight::Bold).tone(Tone::Strong),
        muted_compact(format!("{} · {} · Added {} by {}", if l.folder.is_some() { "Folder" } else { l.kind.as_str() }, format_bytes(l.size as f64), date(l.added_ms), l.lister_name)),
        tags,
    ]
    .spacing(tokens::S1)
    .width(Length::Fill);
    let mut side = column![].spacing(tokens::S2).align_x(Alignment::End);
    let status: Element<'a, Msg> = match l.local.as_str() {
        "downloaded" | "seeding" | "paused" => {
            let (pill, note) = match l.local.as_str() {
                "downloaded" => (pill_tall("Downloaded", ui::Pill::Success), "On this device"),
                "paused" => (pill_tall("Seeding paused", ui::Pill::Muted), "Others can't fetch it from you"),
                _ if l.folder.is_some() => (pill_tall("Seeding", ui::Pill::Success), "You seed this folder"),
                _ => (pill_tall("Seeding", ui::Pill::Success), "You seed this file"),
            };
            column![pill, muted_compact(note)].spacing(tokens::S1).align_x(Alignment::End).into()
        }
        "downloading" => {
            // The same bar and line as the Transfers page, with that page's actions beside it.
            let body: Element<'a, Msg> = match own {
                Some(t) => {
                    let p = state.progress_of(t);
                    let (line, bar) = transfers::line_of(t, p, state.live_of(t));
                    let actions = row(transfers::actions(t).into_iter().map(|a| round_action(icons, a, Msg::Transfer(t.id.clone(), a)))).spacing(6);
                    row![container(transfer_progress(bar.then_some(p as f32), line.tone.into(), &line.percent, &line.detail)).width(Length::Fill), actions]
                        .spacing(tokens::S3)
                        .align_y(Alignment::Center)
                        .into()
                }
                None => transfer_progress(Some(l.progress as f32), ui::atoms::BarTone::Active, &dissent_ui_model::transfer::percent_label(l.progress), "Downloading"),
            };
            container(body).width(320).into()
        }
        _ => btn_icon(
            icons,
            ui::Icon::Download,
            format!("Download · {}", format_bytes(l.size as f64)),
            Some(Msg::Download { community: community.to_string(), listing: l.id.clone(), folder: l.folder.is_some(), anyway: false }),
            ButtonKind::Primary,
        )
        .into(),
    };
    side = side.push(status);
    if let Some(over) = &l.over_limit {
        side = side.push(label(over, Scale::Meta).tone(Tone::Accent));
    }
    if l.size > RELEASED_LIMIT {
        side = side.push(muted_compact(OLDER_VERSIONS_NOTE));
    }
    if l.can_edit {
        side = side.push(ghost("Remove listing", Some(Msg::AskRemoveListing { community: community.to_string(), listing: l.id.clone() })));
    }
    let head = surface(row![tile, info, side].spacing(tokens::S4).align_y(Alignment::Start), Surface::Card).padding(tokens::S5);

    // The numbers a downloader weighs, as a strip of tiles: how big, how healthy, how proven.
    let health = match Health::of(l) {
        Health::Well => ("Seeded well", ui::Pill::Success),
        Health::Needs => ("Needs seeders", ui::Pill::Warn),
        _ => ("No seeders", ui::Pill::Danger),
    };
    let stat = |caption: &'a str, value: String, under: Element<'a, Msg>| -> Element<'a, Msg> {
        surface(column![muted_compact(caption), label(value, Scale::Head).weight(Weight::Bold).tone(Tone::Strong), under].spacing(tokens::S1), Surface::Card)
            .padding(tokens::S4)
            .width(Length::Fill)
            .into()
    };
    let parts = match &l.folder {
        Some(folder) => ("Files", folder.files.to_string(), Element::from(muted_compact("in this folder"))),
        None => ("Pieces", l.pieces.to_string(), Element::from(muted_compact("of 64 KiB each"))),
    };
    let stats = row![
        stat("Size", format_bytes(l.size as f64), muted_compact(format!("{} bytes", l.size)).into()),
        stat("Seeders", l.seeders.to_string(), pill_tall(health.0, health.1)),
        stat("Downloaded", l.completed.to_string(), muted_compact(if l.completed == 1 { "complete copy" } else { "complete copies" }).into()),
        stat(parts.0, parts.1, parts.2),
    ]
    .spacing(tokens::S3);

    let mut page = column![crumb, head, stats].spacing(tokens::S4);
    if let Some(d) = l.danger {
        page = page.push(surface(label(danger_text(d), Scale::Sm).tone(Tone::Danger), Surface::DangerNote).padding(tokens::S3).width(Length::Fill));
    }
    if !l.description.is_empty() {
        page = page.push(label(&l.description, Scale::Body));
    }

    let fp = &l.fingerprint;
    let short_fp = if fp.len() > 12 { format!("b3:{}…{}", &fp[..6], &fp[fp.len() - 6..]) } else { format!("b3:{fp}") };
    let mut facts = vec![
        (if l.folder.is_some() { "Contents fingerprint" } else { "Fingerprint" }, short_fp),
        ("Category", category.map_or(String::new(), |c| c.name.clone())),
        ("Encryption", "AES-256-GCM, server key".into()),
        ("First listed", format!("{} · {}", l.lister_name, date(l.added_ms))),
    ];
    if let Some(folder) = category.and_then(|c| c.folder.clone()) {
        facts.insert(2, ("Linked folder", folder));
    }
    if !l.also_listed_by.is_empty() {
        facts.push(("Also listed by", format!("{} (same file, merged)", l.also_listed_by.join(", "))));
    }
    let mut details = column![overline_compact("Details")].spacing(tokens::S2);
    for (i, (k, v)) in facts.into_iter().enumerate() {
        if i > 0 {
            details = details.push(ui::atoms::separator());
        }
        details = details.push(row![container(muted_compact(k)).width(160), label(v, Scale::Ui).tone(Tone::Strong)].align_y(Alignment::Center));
    }
    page = page.push(surface(details, Surface::Card).padding(tokens::S4).width(Length::Fill));

    if let Some(path) = &l.local_path {
        let p = std::path::PathBuf::from(path);
        let mut local = row![column![overline_compact("On this device"), muted_compact(path.as_str())].spacing(tokens::S1).width(Length::Fill)].spacing(tokens::S2).align_y(Alignment::Center);
        // A file that can run code is never opened from the app; Show in folder still works.
        if l.danger.is_none() && l.folder.is_none() {
            local = local.push(small("Open", Some(Msg::OpenFile(p.clone()))));
        }
        local = local.push(small("Show in folder", Some(Msg::RevealFile(p))));
        page = page.push(surface(local, Surface::Card).padding(tokens::S4).width(Length::Fill));
    }

    page = page.push(
        surface(
            row![
                icons.themed(ui::Icon::ShieldCheck, tokens::ICON, |p| p.success),
                column![
                    label("Verified piece by piece", Scale::Sm).weight(Weight::Semibold).tone(Tone::Strong),
                    label("Every piece is checked against the file’s fingerprint as it arrives, so a bad seeder can’t slip in wrong bytes. Nothing is opened until the whole file is in and verified.", Scale::Sm).tone(Tone::Muted),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(tokens::S3)
            .align_y(Alignment::Center),
            Surface::Sunken,
        )
        .padding(tokens::S4)
        .width(Length::Fill),
    );
    // One readable column, not a page-wide spread: the actions stay next to what they act on.
    ui::atoms::scroll(container(page.max_width(880)).center_x(Length::Fill).padding(tokens::S6)).height(Length::Fill).into()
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
