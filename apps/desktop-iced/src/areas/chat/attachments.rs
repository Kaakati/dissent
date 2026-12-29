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
use crate::ui::{style, Icon, Icons, Palette};

/// The states "Download all" fetches: not here yet, and not too large or waiting for a source.
pub const FETCHABLE: [&str; 4] = ["available", "paused", "failed", "disk_full"];
/// A tile's side.
const TILE: f32 = 150.0;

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

fn small(label: &str, msg: Msg) -> Element<'static, Msg> {
    button(text(label.to_string()).size(12))
        .padding([3, 8])
        .style(style::button::outline)
        .on_press(msg)
        .into()
}

/// The buttons on a card: download, pause and cancel while it moves, retry, open and show in folder once saved.
fn actions(a: &AttachmentView, message: &str) -> Element<'static, Msg> {
    let download = Msg::Download { message: message.to_string(), attachment: a.id.clone() };
    let mut r = Row::new().spacing(4).align_y(Alignment::Center);
    match a.state.as_str() {
        "available" => r = r.push(small("Download", download)),
        "downloading" => {
            if let Some(t) = &a.transfer_id {
                r = r.push(small("Pause", Msg::Pause(t.clone()))).push(small("Cancel", Msg::Cancel(t.clone())));
            }
        }
        "paused" => r = r.push(small("Resume", download)),
        "failed" | "disk_full" => r = r.push(small("Retry", download)),
        "downloaded" => {
            if let Some(p) = &a.local_path {
                if a.danger.is_none() {
                    r = r.push(small("Open", Msg::OpenFile(p.clone())));
                }
                r = r.push(small("Show in folder", Msg::RevealFile(p.clone())));
            }
        }
        _ => {}
    }
    r.into()
}

/// One file as a card: icon, name and type, size and state, warnings, progress and buttons.
pub fn card(a: &AttachmentView, message: &str, unshown: bool, look: Look<'_>) -> Element<'static, Msg> {
    let p = look.p;
    let ext = format::ext_of(&a.name);
    let mut name = row![text(a.name.clone()).color(p.text_strong)].spacing(6).align_y(Alignment::Center);
    if !ext.is_empty() {
        let color = if a.danger.is_some() { p.danger_text } else { p.faint };
        name = name.push(text(ext.to_uppercase()).size(11).color(color));
    }
    let mut meta = row![text(format::format_size(Some(a.size))).size(12).color(p.muted), look.icons.view(Icon::Lock, 11.0, p.faint)].spacing(6).align_y(Alignment::Center);
    if let Some(s) = state_text(a, unshown) {
        let failed = matches!(a.state.as_str(), "failed" | "disk_full");
        meta = meta.push(text(s).size(12).color(if failed { p.danger_text } else { p.muted }));
    }
    let mut body = column![name, meta].spacing(2).width(Length::Fill);
    if let Some(d) = danger_text(a) {
        body = body.push(row![look.icons.view(Icon::TriangleAlert, 14.0, p.warn), text(d).size(12).color(p.warn)].spacing(4));
    }
    if matches!(a.state.as_str(), "failed" | "disk_full") {
        if let Some(e) = &a.error {
            body = body.push(text(e.clone()).size(12).color(p.danger_text));
        }
    }
    if matches!(a.state.as_str(), "downloading" | "paused") {
        body = body.push(progress_bar(0.0..=1.0, a.progress.clamp(0.0, 1.0) as f32).girth(4));
    }
    if a.state == "downloading" && a.sources.len() > 1 {
        body = body.push(text(format!("From {} sources", a.sources.len())).size(11).color(p.faint));
    }
    let (fill, line) = (p.panel, p.border);
    container(
        row![look.icons.view(glyph(format::icon_for(Some(&a.mime), Some(&a.name))), 24.0, p.muted), body, actions(a, message)]
            .spacing(10)
            .align_y(Alignment::Center),
    )
    .padding(10)
    .max_width(520)
    .style(move |_| container::Style {
        background: Some(Background::Color(fill)),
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
    let label = |s: String| -> Element<'static, Msg> { text(s).size(12).color(Color::WHITE).into() };
    let badge: Option<Element<'static, Msg>> = if here {
        None
    } else if moving {
        Some(label(pct))
    } else if failed {
        Some(label("Retry".into()))
    } else if a.state == "too_large" {
        Some(label("Too large".into()))
    } else if a.state == "waiting" {
        Some(label("Waiting".into()))
    } else if fetchable(a) {
        Some(look.icons.view(Icon::Download, 14.0, Color::WHITE).into())
    } else {
        None
    };
    let face: Element<'static, Msg> = match picture {
        Some(h) => image(h.clone()).content_fit(ContentFit::Cover).width(TILE).height(TILE).into(),
        None => container(look.icons.view(Icon::Image, 28.0, p.muted)).center(TILE).into(),
    };
    let mut layers = iced::widget::Stack::new().push(face);
    if let Some(b) = badge {
        layers = layers.push(
            container(
                // White on a dark badge in both looks: it sits on the picture, not on the page.
                container(b)
                    .padding([2, 6])
                    .style(|_| container::Style { background: Some(Background::Color(Color { a: 0.6, ..Color::BLACK })), border: border::rounded(8), ..Default::default() }),
            )
            .align_right(TILE)
            .align_bottom(TILE)
            .padding(6),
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
        .style(move |_, _| button::Style { background: Some(Background::Color(p.elevated)), border: border::rounded(6), ..Default::default() })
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
    let mut col = Column::new().spacing(6);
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
            button(text(download_all_label(ids.len(), size)).size(13))
                .padding([4, 10])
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
            look.icons.view(glyph(format::icon_for(Some(&file.mime), Some(&file.name))), 16.0, p.muted),
            text(file.name.clone()).color(p.text_strong),
            text(size).size(12).color(color),
            button(look.icons.view(Icon::X, 12.0, p.muted)).padding([2, 4]).style(style::button::icon).on_press(Msg::Unstage(index)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 8])
    .style(move |_| container::Style {
        background: Some(Background::Color(p.elevated)),
        border: border::rounded(6).color(if over { color } else { Color::TRANSPARENT }).width(1),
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
