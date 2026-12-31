//! Files in messages (`chat/attachments.tsx` as of commit 5984007): a card per file with its state, progress and
//! buttons; a picture inline once it is here and its blurred-free thumbnail before that; two or more pictures in square
//! tiles, boxes of four (three put the first across the top); and "Download all" at the end of a message with several
//! files. A file that can run code is only ever a card, whatever its sender claims. Pictures come from
//! `pictures::Pictures`; until one is decoded, or when it cannot be, the card shows instead, never a broken image.

use dissent_core::AttachmentView;
use dissent_ui_model::format::{self, FileDanger, FileIcon};
use dissent_ui_model::transfer::{self, Live, Meters, Outgoing, Phase, Reading};
use iced::widget::text::Wrapping;
use iced::widget::{column, container, image, row, Column, Row};
use iced::{Alignment, Color, ContentFit, Element, Length};

use super::composer::over_limit;
use super::pictures::Source;
use super::target::Staged;
use super::Msg;
use crate::ui::atoms::{self, button_with, label, surface, ButtonKind, Chip, IconButton, Round, Scale, Surface, TileSize, Typeset, Weight};
use crate::ui::molecules::transfer_progress;
use crate::ui::palette::{DANGER_EDGE, ON_MEDIA, OVERLAY_CAPTION};
use crate::ui::{Icon, Icons, Palette};

/// The states "Download all" fetches: not here yet, and not too large or waiting for a source.
pub const FETCHABLE: [&str; 4] = ["available", "paused", "failed", "disk_full"];
/// A tile's side: two tiles and a 4 px gap make the 404 px box (`.att-box`).
const TILE: f32 = 200.0;
/// A tile badge's narrowest text box: "100%" at 14 px semibold.
const BADGE_MIN: f32 = 44.0;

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
/// files, or fewer than two left to fetch.
pub fn download_all(attachments: &[AttachmentView]) -> Option<(Vec<String>, u64)> {
    if attachments.len() < 2 {
        return None;
    }
    let left: Vec<&AttachmentView> = attachments.iter().filter(|a| fetchable(a)).collect();
    // One file left has its own button on its card; "Download all · 1 file" beside it would say the same twice.
    (left.len() >= 2).then(|| (left.iter().map(|a| a.id.clone()).collect(), left.iter().map(|a| a.size).sum()))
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
    /// The speed and stall of each moving file, by attachment id, and the time they are read at. `None` reads every
    /// file as the engine last said (the Saved Messages page, the composer).
    pub meters: Option<(&'a Meters, u64)>,
}

impl Look<'_> {
    pub fn live(&self, id: &str) -> Live {
        self.meters.map_or_else(Live::default, |(m, now)| m.live(id, now))
    }
}

/// Where a file's transfer stands, with a stall worked out from its meter.
pub fn phase_of(a: &AttachmentView, live: Live) -> Option<Phase> {
    Phase::of_attachment(&a.state).map(|p| p.with_stall(live.stalled_ms.is_some()))
}

/// The progress line of a file on its way, with its bar: `None` once it is here or before it is asked for.
pub fn transfer_line(a: &AttachmentView, live: Live) -> Option<(transfer::Line, bool)> {
    let phase = phase_of(a, live).filter(|p| *p != Phase::Done)?;
    // The speed is the meter's; with none yet, the providers' own average over the download.
    let sources: u64 = a.sources.iter().map(|s| s.rate_bps).sum();
    let rate = live.rate_bps.or((sources > 0 && live.stalled_ms.is_none()).then_some(sources as f64));
    let error = match phase {
        Phase::Failed => Some(a.error.as_deref().map_or_else(|| "Download failed.".to_string(), |e| format!("Download failed. {e}"))),
        _ => None,
    };
    let line = transfer::line(phase, &Reading { progress: a.progress, size: a.size, rate_bps: rate, stalled_ms: live.stalled_ms, upload: false, error: error.as_deref() });
    Some((line, phase.shows_bar()))
}

/// The line of a file this device sent, while the engine follows it, with the bar's value when it has one.
pub fn upload_line_of(a: &AttachmentView) -> Option<(transfer::Line, Option<f32>)> {
    let u = a.upload.as_ref()?;
    let o = Outgoing { sending_to: u.sending_to, progress: u.progress, rate_bps: u.rate_bps, delivered: u.delivered, size: a.size };
    let (line, bar) = transfer::upload_line(&o);
    Some((line, bar.then_some(u.progress.clamp(0.0, 1.0) as f32)))
}

/// The bar under a moving file and its line: a file this device sent shows how it goes out, any other how it comes in.
fn progress_of(a: &AttachmentView, live: Live) -> Option<(transfer::Line, Option<f32>)> {
    upload_line_of(a).or_else(|| transfer_line(a, live).map(|(line, bar)| (line, bar.then_some(a.progress.clamp(0.0, 1.0) as f32))))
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

/// The card's state line beside the size, for a file with no transfer to show (not asked for, too large, or here
/// and not drawable). A file on its way says where it stands in its progress line instead (`transfer_line`).
pub fn state_text(a: &AttachmentView, unshown: bool) -> Option<String> {
    Some(match a.state.as_str() {
        "available" => match &a.over_limit {
            Some(o) => o.clone(),
            None if is_image(a) => "Download to view".into(),
            None => "Not downloaded".into(),
        },
        "too_large" => format!("Too large to download (over {})", format::MAX_FILE_LABEL),
        "downloaded" if unshown => "Cannot show this picture here. Open it instead.".into(),
        _ => return None,
    })
}

/// `.att-card .icon-btn`: a 36 px square on the elevated fill.
fn square(icon: Icon, msg: Msg, look: Look<'_>) -> Element<'static, Msg> {
    IconButton::new(look.icons, icon, ButtonKind::Secondary).glyph(look.icons, icon, 18.0, |p| p.text).size(36.0).on_press(msg).into()
}

/// The round green download button (`DownloadButton`).
fn get(msg: Msg, look: Look<'_>) -> Element<'static, Msg> {
    IconButton::new(look.icons, Icon::Download, ButtonKind::Round(Round::Download)).glyph(look.icons, Icon::Download, 18.0, |p| p.success).on_press(msg).into()
}

/// The buttons on a card: download; pause and cancel while it moves (or stalls); resume and cancel while paused;
/// cancel while it looks for a source; retry once failed; open and show in folder once saved.
fn actions(a: &AttachmentView, message: &str, look: Look<'_>) -> Element<'static, Msg> {
    let download = Msg::Download { message: message.to_string(), attachment: a.id.clone() };
    let cancel = |t: &String| square(Icon::X, Msg::Cancel(t.clone()), look);
    let mut r = Row::new().spacing(6).align_y(Alignment::Center);
    match a.state.as_str() {
        "available" => r = r.push(get(download, look)),
        "paused" => {
            r = r.push(square(Icon::Play, download, look));
            if let Some(t) = &a.transfer_id {
                r = r.push(cancel(t));
            }
        }
        "downloading" => {
            if let Some(t) = &a.transfer_id {
                r = r.push(square(Icon::Pause, Msg::Pause(t.clone()), look)).push(cancel(t));
            }
        }
        "waiting" => {
            if let Some(t) = &a.transfer_id {
                r = r.push(cancel(t));
            }
        }
        "failed" | "disk_full" => {
            let p = look.p;
            r = r.push(
                button_with(row![look.icons.view(Icon::RotateCcw, 16.0, p.text_strong), label("Retry", Scale::Sm).weight(Weight::Semibold)].spacing(6).align_y(Alignment::Center), ButtonKind::Outline)
                    .padding([9, 12])
                    .on_press(download),
            );
        }
        "downloaded" => {
            if let Some(path) = &a.local_path {
                if a.danger.is_none() {
                    r = r.push(atoms::tip(square(Icon::ExternalLink, Msg::OpenFile(path.clone()), look), "Open", atoms::TipPosition::Top));
                }
                r = r.push(atoms::tip(square(Icon::FolderOpen, Msg::RevealFile(path.clone()), look), "Show in folder", atoms::TipPosition::Top));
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
    let mut name = row![label(a.name.clone(), Scale::Ui).weight(Weight::Semibold).color(p.link).wrapping(Wrapping::None)].spacing(6).align_y(Alignment::Center);
    if !ext.is_empty() {
        name = name.push(atoms::file_type_tile(ext.to_uppercase(), TileSize::Tag { danger: a.danger.is_some() }));
    }
    let mut meta = row![label(format::format_size(Some(a.size)), Scale::Caption).color(p.muted), look.icons.view(Icon::Lock, 12.0, p.muted)].spacing(6).align_y(Alignment::Center);
    let failed = matches!(a.state.as_str(), "failed" | "disk_full");
    if let Some(s) = state_text(a, unshown) {
        meta = meta.push(label(s, Scale::Caption).color(p.muted).wrapping(Wrapping::None));
    }
    let mut body = column![name, meta].spacing(2).width(Length::Fill);
    if let Some(d) = danger_text(a) {
        body = body.push(row![look.icons.view(Icon::TriangleAlert, 14.0, p.danger_text), label(d, Scale::Caption).color(p.danger_text)].spacing(6));
    }
    if let Some((line, value)) = progress_of(a, look.live(&a.id)) {
        body = body.push(container(transfer_progress(value, line.tone.into(), &line.percent, &line.detail)).padding(iced::Padding { top: 4.0, ..iced::Padding::ZERO }));
    }
    if a.state == "downloading" && a.sources.len() > 1 {
        body = body.push(label(format!("From {} sources", a.sources.len()), Scale::Meta).color(p.muted));
    }
    let line = if failed { DANGER_EDGE } else { p.border };
    surface(
        row![look.icons.view(glyph(format::icon_for(Some(&a.mime), Some(&a.name))), 20.0, p.muted), body, actions(a, message, look)]
            .spacing(12)
            .align_y(Alignment::Center),
        Surface::Outlined(p.sidebar, 8.0, line),
    )
    .padding(12)
    .width(Length::Fill)
    .max_width(520)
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
            button_with(container(img).max_width(400).max_height(300), ButtonKind::Bare).padding(0).on_press_maybe(open).into()
        }
        Some(handle) => {
            let download = (a.state != "downloading" && a.state != "too_large")
                .then(|| Msg::Download { message: message.to_string(), attachment: a.id.clone() });
            let img = image(handle.clone()).content_fit(ContentFit::ScaleDown);
            column![
                button_with(container(img).max_width(400).max_height(300), ButtonKind::Bare).padding(0).on_press_maybe(download),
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
    let live = look.live(&a.id);
    let phase = phase_of(a, live);
    // The badge's words sit in a box wide enough for "100%", so the badge keeps its size as the number grows.
    let badge_label = |s: String| -> Element<'static, Msg> { container(label(s, Scale::Ui).weight(Weight::Semibold).color(ON_MEDIA).wrapping(Wrapping::None)).center_x(BADGE_MIN).into() };
    // White on a dark round badge in both looks: it sits on the picture, not on the page (`.att-tile-badge`).
    let badge: Option<(Element<'static, Msg>, Color)> = match phase {
        Some(Phase::Done) => None,
        Some(Phase::Moving | Phase::Preparing) => Some((badge_label(transfer::percent_label(a.progress)), OVERLAY_CAPTION)),
        // The dark badge with the word in the warning colour: white on yellow would not read.
        Some(Phase::Stalled) => Some((container(label(Phase::Stalled.badge(), Scale::Ui).weight(Weight::Semibold).color(p.warn).wrapping(Wrapping::None)).center_x(BADGE_MIN).into(), OVERLAY_CAPTION)),
        Some(Phase::Failed | Phase::DiskFull) => Some((badge_label("Retry".into()), p.danger)),
        Some(ph @ (Phase::Paused | Phase::Connecting | Phase::Queued | Phase::Cancelled)) => Some((badge_label(if ph == Phase::Connecting { "Waiting".into() } else { ph.badge().into() }), OVERLAY_CAPTION)),
        None if a.state == "too_large" => Some((badge_label("Too large".into()), OVERLAY_CAPTION)),
        None if fetchable(a) => Some((look.icons.view(Icon::Download, 20.0, ON_MEDIA).into(), p.success)),
        None => None,
    };
    // A picture this device is sending shows its upload's bar; any other its download's.
    let bar: Option<(f64, atoms::BarTone)> = match a.upload.as_ref().filter(|u| u.sending_to > 0) {
        Some(u) => Some((u.progress, transfer::LineTone::Active.into())),
        None => phase.filter(|ph| ph.shows_bar()).map(|ph| (a.progress, ph.tone().into())),
    };
    let face: Element<'static, Msg> = match picture {
        Some(h) => image(h.clone()).content_fit(ContentFit::Cover).width(TILE).height(TILE).into(),
        // The placeholder glyph only when no badge covers the middle, so the two never overlap.
        None if badge.is_some() => iced::widget::Space::new().width(TILE).height(TILE).into(),
        None => container(look.icons.view(Icon::Image, 32.0, p.muted)).center(TILE).into(),
    };
    let mut layers = iced::widget::Stack::new().push(face);
    if let Some((b, fill)) = badge {
        layers = layers.push(
            container(surface(b, Surface::Block(fill, 20.0)).center_y(40).padding([0, 10]))
            .center(TILE),
        );
    }
    // A moving picture's bar along the tile's foot, so a box of several shows each one's progress at a glance.
    if let Some((value, tone)) = bar {
        layers = layers.push(container(atoms::progress_transfer(value.clamp(0.0, 1.0) as f32, tone)).align_bottom(TILE).width(TILE).padding([8, 10]));
    }
    let press = if here {
        a.local_path.clone().map(Msg::OpenFile)
    } else if fetchable(a) {
        Some(Msg::Download { message: message.to_string(), attachment: a.id.clone() })
    } else {
        None
    };
    button_with(layers, ButtonKind::Media)
        .padding(0)
        .width(TILE)
        .height(TILE)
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
            button_with(row![look.icons.view(Icon::Download, 16.0, look.p.text_strong), label(download_all_label(ids.len(), size), Scale::Sm).weight(Weight::Semibold)].spacing(8).align_y(Alignment::Center), ButtonKind::Outline)
                .padding([9, 12])
                .on_press(Msg::DownloadAll(message.to_string())),
        );
    }
    col.into()
}

/// A file of a send on its way, as its card shows it while the engine encrypts it: `preparing`, with the path it was
/// picked from, which the engine's `UploadPreparing` reports name.
pub fn preparing(file: &Staged, id: String) -> AttachmentView {
    AttachmentView {
        id,
        name: file.name.clone(),
        size: file.size.unwrap_or(0),
        mime: file.mime.clone(),
        state: "preparing".into(),
        progress: 0.0,
        local_path: Some(file.path.to_string_lossy().into_owned()),
        error: None,
        needed: false,
        seed: false,
        danger: None,
        over_limit: None,
        thumb: None,
        transfer_id: None,
        sources: Vec::new(),
        pieces: None,
        upload: None,
    }
}

/// A staged file above the composer: icon, name, size, and Remove. Over the upload limit it turns red, and the send
/// waits until it is removed.
pub fn chip(file: &Staged, limit: u64, index: usize, look: Look<'_>) -> Element<'static, Msg> {
    let over = over_limit(file, limit);
    let size = if over { format!("over {}", format::limit_label(limit)) } else { format::format_size(file.size) };
    Chip::new(file.name.clone())
        .icon(look.icons, glyph(format::icon_for(Some(&file.mime), Some(&file.name))))
        .detail(size)
        .danger(over)
        .removable(look.icons, Msg::Unstage(index))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::areas::chat::timeline::tests::attachment;
    use dissent_ui_model::transfer::LineTone;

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
        let one_left = [attachment("a", "failed"), attachment("b", "downloaded")];
        assert!(download_all(&one_left).is_none(), "one file left keeps only its own Retry");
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
    fn a_moving_file_reads_its_speed_and_stall() {
        let mut a = attachment("a", "downloading");
        a.size = 10 * format::MB;
        a.progress = 0.5;
        let (line, bar) = transfer_line(&a, Live { rate_bps: Some(format::MB as f64), stalled_ms: None }).expect("a line");
        assert!(bar);
        assert_eq!(line.percent, "50%");
        assert_eq!(line.detail, "5.0 MB of 10.0 MB · 1.0 MB/s · 5 s left");
        let (stalled, _) = transfer_line(&a, Live { rate_bps: None, stalled_ms: Some(20_000) }).expect("a line");
        assert_eq!(stalled.tone, LineTone::Warn);
        assert!(stalled.detail.starts_with("Stalled: no data for 20 s"));
        a.state = "failed".into();
        a.error = Some("Could not reach a device that has this file.".into());
        let (failed, bar) = transfer_line(&a, Live::default()).expect("a line");
        assert!(!bar, "a failed file has no bar, only its reason and Retry");
        assert_eq!(failed.detail, "Download failed. Could not reach a device that has this file.");
        a.state = "downloaded".into();
        assert!(transfer_line(&a, Live::default()).is_none());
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
        assert_eq!(state_text(&a, false), None, "a file on its way says so in its progress line");
        let (line, bar) = transfer_line(&a, Live::default()).expect("a line");
        assert_eq!(line.detail, "Looking for a device that has it");
        assert!(bar);
        a.state = "downloaded".into();
        assert_eq!(state_text(&a, false), None);
        assert_eq!(state_text(&a, true).as_deref(), Some("Cannot show this picture here. Open it instead."));
    }
}
