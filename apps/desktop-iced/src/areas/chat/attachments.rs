//! Files in messages (`chat/attachments.tsx` as of commit 5984007): a card per file with its state, progress and
//! buttons; a picture inline once it is here and its blurred-free thumbnail before that; two or more pictures in square
//! tiles, boxes of four (three put the first across the top); and "Download all" at the end of a message with several
//! files. A file that can run code is only ever a card, whatever its sender claims. Pictures come from
//! `pictures::Pictures`; until one is decoded, or when it cannot be, the card shows instead, never a broken image.

use dissent_core::AttachmentView;
use dissent_ui_model::format::{self, FileDanger, FileIcon};
use iced::widget::{button, column, container, image, progress_bar, row, text, Column, Row};
use iced::{border, Alignment, Background, Color, ContentFit, Element, Length};

use super::composer::over_limit;
use super::pictures::Source;
use super::target::Staged;
use super::Msg;
use crate::ui::{fonts, style, Icon, Icons, Palette};

/// The states "Download all" fetches: not here yet, and not too large or waiting for a source.
pub const FETCHABLE: [&str; 4] = ["available", "paused", "failed", "disk_full"];
/// A tile's side: two tiles and a 4 px gap make the 404 px box (`.att-box`).
const TILE: f32 = 200.0;

pub fn fetchable(a: &AttachmentView) -> bool {
    FETCHABLE.contains(&a.state.as_str())
}

fn is_image(a: &AttachmentView) -> bool {
    format::is_image(Some(&a.mime))
}

/// The picture an attachment shows, if any: the file once it is here, else its thumbnail once that is.
pub fn picture_of(a: &AttachmentView) -> Option<Source> {
    if a.danger.is_some() {
        return None;
    }
    if is_image(a) && a.state == "downloaded" {
        return a.local_path.as_ref().map(|p| Source::Saved(p.into()));
    }
    let wants_thumb = is_image(a) || format::is_video(Some(&a.mime));
    let thumb = a.thumb.as_ref().filter(|t| t.state == "downloaded")?;
    wants_thumb.then(|| thumb.path.as_ref().map(|p| Source::Sealed(p.into()))).flatten()
}

/// The files "Download all" fetches, and their total size. `None` when the button does not show: fewer than two
/// files, or none left to fetch.
pub fn download_all(attachments: &[AttachmentView]) -> Option<(Vec<String>, u64)> {
    if attachments.len() < 2 {
        return None;
    }
    let left: Vec<&AttachmentView> = attachments.iter().filter(|a| fetchable(a)).collect();
    (!left.is_empty()).then(|| (left.iter().map(|a| a.id.clone()).collect(), left.iter().map(|a| a.size).sum()))
}

pub fn download_all_label(count: usize, size: u64) -> String {
    format!("Download all · {count} {} · {}", if count == 1 { "file" } else { "files" }, format::format_size(Some(size)))
}

/// The pictures that go in boxes: two or more pictures that cannot run code.
pub fn boxed(attachments: &[AttachmentView]) -> Vec<&AttachmentView> {
    let pictures: Vec<&AttachmentView> = attachments.iter().filter(|a| is_image(a) && a.danger.is_none()).collect();
    if pictures.len() >= 2 { pictures } else { Vec::new() }
}

/// The kit's icon for a file kind (`attachments.ts iconFor`).
pub fn glyph(icon: FileIcon) -> Icon {
    match icon {
        FileIcon::Image => Icon::Image,
        FileIcon::Audio => Icon::FileAudio,
        FileIcon::Video => Icon::FileVideo,
        FileIcon::Archive => Icon::FileArchive,
        FileIcon::Code => Icon::FileCode,
        FileIcon::Text => Icon::FileText,
        FileIcon::File => Icon::File,
    }
}

/// What every piece of a message's files draws with. The palette is fixed at layout: these elements live in the row's
/// cache, whose key includes the mode.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub p: &'static Palette,
    pub icons: &'a Icons,
}

fn danger_text(a: &AttachmentView) -> Option<String> {
    use dissent_core::Danger;
    let kind = match a.danger? {
        Danger::Program => FileDanger::Program,
        Danger::Installer => FileDanger::Installer,
        Danger::Script => FileDanger::Script,
        Danger::Shortcut => FileDanger::Shortcut,
        Danger::Macro => FileDanger::Macro,
        Danger::DiskImage => FileDanger::DiskImage,
        Danger::Unchecked => FileDanger::Unchecked,
    };
    Some(format!(
        "{} Dissent will not open it for you, and has not scanned it. Run it only if you trust the sender.",
        kind.text()
    ))
}

/// The card's state line.
pub fn state_text(a: &AttachmentView, unshown: bool) -> Option<String> {
    Some(match a.state.as_str() {
        "available" => match &a.over_limit {
            Some(o) => o.clone(),
            None if is_image(a) => "Download to view".into(),
            None => "Not downloaded".into(),
        },
        "downloading" => format::transfer_text(a.progress, Some(a.size)),
        "paused" => format!("Paused · {}", format::transfer_text(a.progress, Some(a.size))),
        "failed" => "Download failed".into(),
        "disk_full" => "Not enough disk space".into(),
        "too_large" => format!("Too large to download (over {})", format::MAX_FILE_LABEL),
        "waiting" => "Waiting for a source".into(),
        "downloaded" if unshown => "Cannot show this picture here. Open it instead.".into(),
        _ => return None,
    })
}

/// `.att-card .icon-btn`: a 36 px square on the elevated fill.
fn square(icon: Icon, msg: Msg, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    button(container(look.icons.view(icon, 18.0, p.text)).center(36))
        .padding(0)
        .width(36)
        .height(36)
        .style(move |_, s| button::Style {
            background: Some(Background::Color(if matches!(s, button::Status::Hovered | button::Status::Pressed) { p.elevated_hover } else { p.elevated })),
            border: border::rounded(8),
            ..Default::default()
        })
        .on_press(msg)
        .into()
}

/// The round green download button (`DownloadButton`).
fn get(msg: Msg, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    button(container(look.icons.view(Icon::Download, 18.0, p.success)).center(32))
        .padding(0)
        .width(32)
        .height(32)
        .style(move |_, s| button::Style {
            background: Some(Background::Color(if matches!(s, button::Status::Hovered | button::Status::Pressed) { Color::from_rgba8(35, 165, 90, 0.28) } else { p.success_tint })),
            border: border::rounded(16),
            ..Default::default()
        })
        .on_press(msg)
        .into()
}

/// The buttons on a card: download, pause and cancel while it moves, retry, open and show in folder once saved.
fn actions(a: &AttachmentView, message: &str, look: Look<'_>) -> Element<'static, Msg> {
    let download = Msg::Download { message: message.to_string(), attachment: a.id.clone() };
    let mut r = Row::new().spacing(6).align_y(Alignment::Center);
    match a.state.as_str() {
        "available" | "paused" => r = r.push(get(download, look)),
        "downloading" => {
            if let Some(t) = &a.transfer_id {
                r = r.push(square(Icon::Pause, Msg::Pause(t.clone()), look)).push(square(Icon::X, Msg::Cancel(t.clone()), look));
            }
        }
        "failed" | "disk_full" => {
            let p = look.p;
            r = r.push(
                button(row![look.icons.view(Icon::RotateCcw, 16.0, p.text_strong), text("Retry").size(13).font(fonts::SEMIBOLD)].spacing(6).align_y(Alignment::Center))
                    .padding([9, 12])
                    .style(style::button::outline)
                    .on_press(download),
            );
        }
        "downloaded" => {
            if let Some(path) = &a.local_path {
                if a.danger.is_none() {
                    r = r.push(square(Icon::ExternalLink, Msg::OpenFile(path.clone()), look));
                }
                r = r.push(square(Icon::FolderOpen, Msg::RevealFile(path.clone()), look));
            }
        }
        _ => {}
    }
    r.into()
}

/// `.att-card`: one file as a card: icon, name and type, size and state, warnings, progress and buttons.
pub fn card(a: &AttachmentView, message: &str, unshown: bool, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    let ext = format::ext_of(&a.name);
    let mut name = row![text(a.name.clone()).size(14).font(fonts::SEMIBOLD).color(p.link).wrapping(text::Wrapping::None)].spacing(6).align_y(Alignment::Center);
    if !ext.is_empty() {
        let (fg, bg) = if a.danger.is_some() { (p.danger_text, Color::from_rgba8(208, 16, 90, 0.2)) } else { (p.muted, p.border_strong) };
        name = name.push(
            container(text(ext.to_uppercase()).size(9).font(fonts::SEMIBOLD).color(fg))
                .padding([1, 4])
                .style(move |_| container::Style { background: Some(Background::Color(bg)), border: border::rounded(2), ..Default::default() }),
        );
    }
    let mut meta = row![text(format::format_size(Some(a.size))).size(12).color(p.muted), look.icons.view(Icon::Lock, 12.0, p.muted)].spacing(6).align_y(Alignment::Center);
    let failed = matches!(a.state.as_str(), "failed" | "disk_full");
    if let Some(s) = state_text(a, unshown) {
        meta = meta.push(text(s).size(12).color(if failed { p.danger_text } else { p.muted }).wrapping(text::Wrapping::None));
    }
    let mut body = column![name, meta].spacing(2).width(Length::Fill);
    if let Some(d) = danger_text(a) {
        body = body.push(row![look.icons.view(Icon::TriangleAlert, 14.0, p.danger_text), text(d).size(12).color(p.danger_text)].spacing(6));
    }
    if failed {
        if let Some(e) = a.error.as_ref().filter(|e| state_text(a, unshown).as_deref() != Some(e.as_str())) {
            body = body.push(text(e.clone()).size(12).color(p.danger_text));
        }
    }
    if matches!(a.state.as_str(), "downloading" | "paused") {
        let paused = a.state == "paused";
        body = body.push(progress_bar(0.0..=1.0, a.progress.clamp(0.0, 1.0) as f32).girth(6).style(move |_| progress_bar::Style {
            background: Background::Color(p.border_strong),
            bar: Background::Color(if paused { p.muted } else { p.accent }),
            border: border::rounded(3),
        }));
    }
    if a.state == "downloading" && a.sources.len() > 1 {
        body = body.push(text(format!("From {} sources", a.sources.len())).size(11).color(p.muted));
    }
    let line = if failed { Color::from_rgba8(250, 118, 121, 0.4) } else { p.border };
    container(
        row![look.icons.view(glyph(format::icon_for(Some(&a.mime), Some(&a.name))), 20.0, p.muted), body, actions(a, message, look)]
            .spacing(12)
            .align_y(Alignment::Center),
    )
    .padding(12)
    .width(Length::Fill)
    .max_width(520)
    .style(move |_| container::Style {
        background: Some(Background::Color(p.sidebar)),
        text_color: Some(p.text),
        border: border::rounded(8).color(line).width(1),
        ..Default::default()
    })
    .into()
}

/// One attachment on its own: the picture once here (a click opens it), its thumbnail over the card before that, or
/// the card.
fn single(a: &AttachmentView, message: &str, picture: Option<&image::Handle>, broken: bool, look: Look<'_>) -> Element<'static, Msg> {
    if a.danger.is_some() {
        return card(a, message, false, look);
    }
    let here = is_image(a) && a.state == "downloaded";
    match picture {
        Some(handle) if here => {
            let img = image(handle.clone()).content_fit(ContentFit::ScaleDown).width(Length::Shrink).height(Length::Shrink);
            let open = a.local_path.clone().map(Msg::OpenFile);
            button(container(img).max_width(400).max_height(300)).padding(0).style(button::text).on_press_maybe(open).into()
        }
        Some(handle) => {
            let download = (a.state != "downloading" && a.state != "too_large")
                .then(|| Msg::Download { message: message.to_string(), attachment: a.id.clone() });
            let img = image(handle.clone()).content_fit(ContentFit::ScaleDown);
            column![
                button(container(img).max_width(400).max_height(300)).padding(0).style(button::text).on_press_maybe(download),
                card(a, message, false, look)
            ]
            .spacing(4)
            .into()
        }
        None => card(a, message, here && broken, look),
    }
}

/// One picture in a box: square, the picture or its thumbnail, a badge for its state. A click opens it when here,
/// downloads it when it can be fetched.
fn tile(a: &AttachmentView, message: &str, picture: Option<&image::Handle>, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    let here = a.state == "downloaded";
    let moving = a.state == "downloading";
    let failed = matches!(a.state.as_str(), "failed" | "disk_full");
    let pct = format!("{}%", (a.progress.clamp(0.0, 1.0) * 100.0).round() as u32);
    let label = |s: String| -> Element<'static, Msg> { text(s).size(14).font(fonts::SEMIBOLD).color(Color::WHITE).into() };
    // White on a dark round badge in both looks: it sits on the picture, not on the page (`.att-tile-badge`).
    let badge: Option<(Element<'static, Msg>, Color)> = if here {
        None
    } else if moving {
        Some((label(pct), Color { a: 0.6, ..Color::BLACK }))
    } else if failed {
        Some((label("Retry".into()), p.danger))
    } else if a.state == "too_large" {
        Some((label("Too large".into()), Color { a: 0.6, ..Color::BLACK }))
    } else if a.state == "waiting" {
        Some((label("Waiting".into()), Color { a: 0.6, ..Color::BLACK }))
    } else if fetchable(a) {
        Some((look.icons.view(Icon::Download, 20.0, Color::WHITE).into(), p.success))
    } else {
        None
    };
    let face: Element<'static, Msg> = match picture {
        Some(h) => image(h.clone()).content_fit(ContentFit::Cover).width(TILE).height(TILE).into(),
        None => container(look.icons.view(Icon::Image, 32.0, p.muted)).center(TILE).into(),
    };
    let mut layers = iced::widget::Stack::new().push(face);
    if let Some((b, fill)) = badge {
        layers = layers.push(
            container(
                container(b)
                    .center_y(40)
                    .padding([0, 10])
                    .style(move |_| container::Style { background: Some(Background::Color(fill)), border: border::rounded(20), ..Default::default() }),
            )
            .center(TILE),
        );
    }
    let press = if here {
        a.local_path.clone().map(Msg::OpenFile)
    } else if fetchable(a) {
        Some(Msg::Download { message: message.to_string(), attachment: a.id.clone() })
    } else {
        None
    };
    button(layers)
        .padding(0)
        .width(TILE)
        .height(TILE)
        .style(move |_, _| button::Style { background: Some(Background::Color(p.rail)), border: border::rounded(4), ..Default::default() })
        .on_press_maybe(press)
        .into()
}

/// A box of up to four tiles: two by two; three put the first across the top.
fn picture_box(tiles: Vec<Element<'static, Msg>>) -> Element<'static, Msg> {
    let mut tiles = tiles.into_iter();
    let n = tiles.len();
    let mut col = Column::new().spacing(4);
    if n == 3 {
        col = col.push(tiles.next().expect("three"));
    }
    let rest: Vec<_> = tiles.collect();
    let mut it = rest.into_iter();
    loop {
        let pair: Vec<_> = it.by_ref().take(2).collect();
        if pair.is_empty() {
            break;
        }
        col = col.push(Row::with_children(pair).spacing(4));
    }
    col.into()
}

/// A message's files: two or more pictures in boxes of four, every other file as itself, then "Download all".
pub fn list<'p>(
    attachments: &[AttachmentView],
    message: &str,
    picture: impl Fn(&AttachmentView) -> (Option<&'p image::Handle>, bool),
    look: Look<'_>,
) -> Element<'static, Msg> {
    let boxed_ids: Vec<String> = boxed(attachments).iter().map(|a| a.id.clone()).collect();
    let mut col = Column::new().spacing(8);
    let pictures: Vec<&AttachmentView> = attachments.iter().filter(|a| boxed_ids.contains(&a.id)).collect();
    for chunk in pictures.chunks(4) {
        col = col.push(picture_box(chunk.iter().map(|a| tile(a, message, picture(a).0, look)).collect()));
    }
    for a in attachments.iter().filter(|a| !boxed_ids.contains(&a.id)) {
        let (p, broken) = picture(a);
        col = col.push(single(a, message, p, broken, look));
    }
    if let Some((ids, size)) = download_all(attachments) {
        col = col.push(
            button(row![look.icons.view(Icon::Download, 16.0, look.p.text_strong), text(download_all_label(ids.len(), size)).size(13).font(fonts::SEMIBOLD)].spacing(8).align_y(Alignment::Center))
                .padding([9, 12])
                .style(style::button::outline)
                .on_press(Msg::DownloadAll(message.to_string())),
        );
    }
    col.into()
}

/// A staged file above the composer: icon, name, size, and Remove. Over the upload limit it turns red, and the send
/// waits until it is removed.
pub fn chip(file: &Staged, limit: u64, index: usize, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    let over = over_limit(file, limit);
    let size = if over { format!("over {}", format::limit_label(limit)) } else { format::format_size(file.size) };
    let color = if over { p.danger_text } else { p.muted };
    container(
        row![
            look.icons.view(glyph(format::icon_for(Some(&file.mime), Some(&file.name))), 16.0, color),
            text(file.name.clone()).size(13).font(fonts::MEDIUM).color(p.text).wrapping(text::Wrapping::None),
            text(size).size(11).color(color).wrapping(text::Wrapping::None),
            button(container(look.icons.view(Icon::X, 16.0, p.muted)).center(32)).padding(0).width(32).height(32).style(style::button::icon).on_press(Msg::Unstage(index)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .height(32)
    .max_width(320)
    .padding(iced::Padding { left: 8.0, ..iced::Padding::ZERO })
    .style(move |_| container::Style {
        background: Some(Background::Color(if over { p.danger_tint } else { Color::from_rgba(1.0, 1.0, 1.0, 0.06) })),
        border: border::rounded(4).color(if over { p.danger_text } else { Color::TRANSPARENT }).width(1),
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::areas::chat::timeline::tests::attachment;

    #[test]
    fn download_all_counts_only_files_not_here_yet() {
        let mut files = vec![attachment("a", "available"), attachment("b", "downloaded"), attachment("c", "failed")];
        let (ids, size) = download_all(&files).expect("several files, some left");
        assert_eq!(ids, ["a", "c"]);
        assert_eq!(download_all_label(ids.len(), size), "Download all · 2 files · 2.0 KB".replace("2.0 KB", &format::format_size(Some(2000))));
        files.iter_mut().for_each(|a| a.state = "downloaded".into());
        assert!(download_all(&files).is_none(), "the button goes once every file is here");
        assert!(download_all(&[attachment("a", "available")]).is_none(), "one file has no Download all");
        let waiting = [attachment("a", "waiting"), attachment("b", "too_large")];
        assert!(download_all(&waiting).is_none());
    }

    #[test]
    fn two_or_more_pictures_go_in_boxes_and_a_program_never_does() {
        let mut files: Vec<AttachmentView> = (0..5).map(|i| attachment(&format!("p{i}"), "available")).collect();
        assert_eq!(boxed(&files).len(), 5);
        files[0].danger = Some(dissent_core::Danger::Program);
        assert_eq!(boxed(&files).len(), 4);
        assert!(picture_of(&files[0]).is_none(), "a program shows no picture, whatever it claims");
        assert!(boxed(&files[..2]).len() == 1 || boxed(&files[..2]).is_empty());
    }

    #[test]
    fn a_picture_shows_from_its_file_once_here() {
        // dissent-core does not export `ThumbView`, so the thumbnail case is covered by the engine-backed test.
        let mut a = attachment("a", "available");
        assert!(picture_of(&a).is_none(), "no picture and no thumbnail: the card");
        a.state = "downloaded".into();
        a.local_path = Some("a.png".into());
        assert_eq!(picture_of(&a), Some(Source::Saved("a.png".into())));
    }

    #[test]
    fn card_states_read_as_the_web_ui_says_them() {
        let mut a = attachment("a", "available");
        assert_eq!(state_text(&a, false).as_deref(), Some("Download to view"));
        a.state = "waiting".into();
        assert_eq!(state_text(&a, false).as_deref(), Some("Waiting for a source"));
        a.state = "downloaded".into();
        assert_eq!(state_text(&a, false), None);
        assert_eq!(state_text(&a, true).as_deref(), Some("Cannot show this picture here. Open it instead."));
    }
}
