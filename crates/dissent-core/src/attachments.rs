//! Files shared in a conversation or a channel.
//!
//! A file is encrypted and stored by `dissent-files`. Its `FileRef` (the hash, the key and the
//! name) travels inside the sealed message text, behind a marker, so the key is only ever sent
//! sealed. Downloads fetch the ciphertext from any device that may have it, then decrypt it into
//! the downloads directory. Seeders that opted in mirror the ciphertext, within `MirrorPolicy`.
//!
//! Known gap: seeders are members, so they can open the sealed text and see the file keys. The
//! ciphertext-only seeding that `seed` promises needs keys wrapped per recipient. Until then, the
//! seed flag only controls whether members mirror the file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use dissent_files::{
    is_preview_image, is_thumbnail, make_thumbnail, pieces_of, FileRef, FilesError, Input,
    MirrorPolicy, SourceCount, Thumbnail, MAX_FILE_SIZE, PREVIEW_IMAGE_MAX_BYTES, PREVIEW_IMAGE_SIDE,
    THUMB_LONG_SIDE, THUMB_SOURCE_MAX,
};
use dissent_identity::RootId;
use dissent_net::PeerAddr;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::engine::{now_ms, Engine};
use crate::error::{CoreError, Result};
use crate::views::EngineEvent;
use crate::world::World;

/// Starts the marked payload. A typed message cannot contain it, because `clean_message` refuses it.
pub(crate) const MARK: &str = "\u{1e}dissent-attachments/v1\u{1e}";

/// One file in a message, with what the seeders need to know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Attached {
    pub file: FileRef,
    /// The root that shared the file. Its devices are the first providers.
    pub from: RootId,
    /// Whether members may mirror the ciphertext.
    pub seed: bool,
}

#[derive(Serialize, Deserialize)]
struct Packed {
    text: String,
    files: Vec<Attached>,
    embeds: Vec<crate::previews::Embed>,
}

/// A thumbnail for one image in a message: a small JPEG of the file whose hash is `of`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Thumb {
    pub of: [u8; 32],
    pub file: FileRef,
    pub width: u32,
    pub height: u32,
}

/// Written after `Packed` when a message has extensions. A reader that stops after `Packed` never
/// looks at it, so older clients show the message and its files, without the extensions. Each
/// extension is a tag and its own postcard body, so a reader skips the tags it does not know.
#[derive(Serialize, Deserialize)]
struct Trailer {
    exts: Vec<(u8, Vec<u8>)>,
}

/// The tag of an extension holding a message's thumbnails: a postcard `Vec<Thumb>`.
const EXT_THUMBS: u8 = 1;

/// The tag of an extension holding the people a message mentions: a postcard [`Mentions`].
const EXT_MENTIONS: u8 = 2;

/// The tag of an extension holding the pictures and theme colours of link previews: a postcard
/// `Vec<EmbedExtra>`. Each entry names its preview by position, so the sealed `Embed` stays as it was.
const EXT_EMBEDS: u8 = 3;

/// The tag of an extension holding the poll a message asks: a postcard [`crate::polls::PollSpec`]. The message text is
/// the question, so an older client shows the poll as a plain message. See `docs/design/22-polls.md`.
const EXT_POLL: u8 = 4;

/// Keeps a link preview's picture on this device, under its attachment id, where the thumbnails are.
pub(crate) fn keep_picture(paths: &crate::store::Paths, file: &FileRef, jpeg: &[u8]) -> Result<()> {
    paths.write_bytes(&thumb_path(paths, &attachment_id(file)), jpeg)
}

/// The picture of a link preview: a re-encoded JPEG blob, and its size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EmbedImage {
    pub file: FileRef,
    pub width: u32,
    pub height: u32,
}

/// What a link preview has beyond its sealed fields: its picture, and its site's theme colour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EmbedExtra {
    /// Position of the preview in the message's `embeds`.
    pub index: u32,
    pub image: Option<EmbedImage>,
    pub theme: Option<[u8; 3]>,
}

/// Who a message mentions. `users` are canonical roots; `everyone` is `@everyone`. A reader keeps a
/// user only if they are a member, and keeps `everyone` only if the author could mention everyone
/// when the message was accepted. The text itself stays plain `@Name`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mentions {
    pub users: Vec<[u8; 32]>,
    pub everyone: bool,
}

impl Mentions {
    /// True when there is nothing to attach.
    pub fn is_empty(&self) -> bool {
        self.users.is_empty() && !self.everyone
    }
}

/// Wraps message text and its files into the sealed payload.
#[cfg(test)]
pub(crate) fn pack(text: &str, files: &[Attached]) -> Result<String> {
    pack_all(text, files, &[], &[], None)
}

/// Packs text, files, link previews and thumbnails into a sealed payload. With no thumbnails the
/// bytes are the ones older versions wrote.
pub(crate) fn pack_full(
    text: &str,
    files: &[Attached],
    embeds: &[crate::previews::Embed],
    thumbs: &[Thumb],
) -> Result<String> {
    pack_all(text, files, embeds, thumbs, None)
}

/// Packs everything a message can carry. `mentions` is left out when it names nobody.
pub(crate) fn pack_all(
    text: &str,
    files: &[Attached],
    embeds: &[crate::previews::Embed],
    thumbs: &[Thumb],
    mentions: Option<&Mentions>,
) -> Result<String> {
    pack_all_with(text, files, embeds, thumbs, mentions, &[])
}

/// Packs everything a message can carry, with the pictures and theme colours of its link previews.
pub(crate) fn pack_all_with(
    text: &str,
    files: &[Attached],
    embeds: &[crate::previews::Embed],
    thumbs: &[Thumb],
    mentions: Option<&Mentions>,
    extras: &[EmbedExtra],
) -> Result<String> {
    let mut bytes = postcard::to_allocvec(&Packed {
        text: text.to_string(),
        files: files.to_vec(),
        embeds: embeds.to_vec(),
    })
    .map_err(|e| CoreError::Encoding(e.to_string()))?;
    let mut exts = Vec::new();
    if !thumbs.is_empty() {
        let body = postcard::to_allocvec(thumbs).map_err(|e| CoreError::Encoding(e.to_string()))?;
        exts.push((EXT_THUMBS, body));
    }
    if let Some(m) = mentions.filter(|m| !m.is_empty()) {
        let body = postcard::to_allocvec(m).map_err(|e| CoreError::Encoding(e.to_string()))?;
        exts.push((EXT_MENTIONS, body));
    }
    if !extras.is_empty() {
        let body = postcard::to_allocvec(extras).map_err(|e| CoreError::Encoding(e.to_string()))?;
        exts.push((EXT_EMBEDS, body));
    }
    if !exts.is_empty() {
        let trailer = postcard::to_allocvec(&Trailer { exts }).map_err(|e| CoreError::Encoding(e.to_string()))?;
        bytes.extend_from_slice(&trailer);
    }
    Ok(format!("{MARK}{}", data_encoding::BASE64URL_NOPAD.encode(&bytes)))
}

/// Packs a poll: its question as the text, the poll itself as an extension, and who the question mentions.
pub(crate) fn pack_poll(poll: &crate::polls::PollSpec, mentions: Option<&Mentions>) -> Result<String> {
    let mut bytes = postcard::to_allocvec(&Packed {
        text: poll.question.clone(),
        files: Vec::new(),
        embeds: Vec::new(),
    })
    .map_err(|e| CoreError::Encoding(e.to_string()))?;
    let mut exts = vec![(EXT_POLL, postcard::to_allocvec(poll).map_err(|e| CoreError::Encoding(e.to_string()))?)];
    if let Some(m) = mentions.filter(|m| !m.is_empty()) {
        exts.push((EXT_MENTIONS, postcard::to_allocvec(m).map_err(|e| CoreError::Encoding(e.to_string()))?));
    }
    let trailer = postcard::to_allocvec(&Trailer { exts }).map_err(|e| CoreError::Encoding(e.to_string()))?;
    bytes.extend_from_slice(&trailer);
    Ok(format!("{MARK}{}", data_encoding::BASE64URL_NOPAD.encode(&bytes)))
}

/// The poll a sealed payload asks, if it is one and the poll is well formed.
pub(crate) fn poll_of(plain: &str) -> Option<crate::polls::PollSpec> {
    let body = plain.strip_prefix(MARK)?;
    let bytes = data_encoding::BASE64URL_NOPAD.decode(body.as_bytes()).ok()?;
    let (_, rest) = postcard::take_from_bytes::<Packed>(&bytes).ok()?;
    trailer_body::<crate::polls::PollSpec>(rest, EXT_POLL).filter(crate::polls::PollSpec::is_valid)
}

/// The parts of a sealed payload.
struct Opened {
    text: String,
    files: Vec<Attached>,
    embeds: Vec<crate::previews::Embed>,
    thumbs: Vec<Thumb>,
    mentions: Mentions,
    extras: Vec<EmbedExtra>,
}

/// Opens a sealed payload. Plain text has none.
fn open(plain: &str) -> Option<Opened> {
    let body = plain.strip_prefix(MARK)?;
    let bytes = data_encoding::BASE64URL_NOPAD.decode(body.as_bytes()).ok()?;
    let (packed, rest) = postcard::take_from_bytes::<Packed>(&bytes).ok()?;
    // Whatever follows `Packed` is the extensions. A trailer that does not decode is ignored.
    let thumbs = if rest.is_empty() { Vec::new() } else { trailer_thumbs(rest) };
    let mentions = if rest.is_empty() { Mentions::default() } else { trailer_mentions(rest) };
    let extras = if rest.is_empty() {
        Vec::new()
    } else {
        trailer_body::<Vec<EmbedExtra>>(rest, EXT_EMBEDS).unwrap_or_default()
    };
    Some(Opened {
        text: packed.text,
        files: packed.files,
        embeds: packed.embeds,
        thumbs,
        mentions,
        extras,
    })
}

/// The body of the first extension with `tag` that decodes as `T`. Tags other than `tag` are
/// skipped, and so is a body that does not decode. A trailer that does not decode gives none.
fn trailer_body<T: serde::de::DeserializeOwned>(rest: &[u8], tag: u8) -> Option<T> {
    let trailer = postcard::from_bytes::<Trailer>(rest).ok()?;
    trailer
        .exts
        .iter()
        .filter(|(t, _)| *t == tag)
        .find_map(|(_, body)| postcard::from_bytes::<T>(body).ok())
}

/// The thumbnails in a trailer.
fn trailer_thumbs(rest: &[u8]) -> Vec<Thumb> {
    trailer_body::<Vec<Thumb>>(rest, EXT_THUMBS).unwrap_or_default()
}

/// The mentions in a trailer.
fn trailer_mentions(rest: &[u8]) -> Mentions {
    trailer_body::<Mentions>(rest, EXT_MENTIONS).unwrap_or_default()
}

/// Who a sealed payload mentions, as the sender wrote it. Nothing is checked here: see the caller.
pub(crate) fn mentions_of(plain: &str) -> Mentions {
    open(plain).map(|o| o.mentions).unwrap_or_default()
}

/// Splits a sealed payload into text and files. Plain text has no files.
pub(crate) fn unpack(plain: &str) -> (String, Vec<Attached>) {
    if !plain.starts_with(MARK) {
        return (plain.to_string(), Vec::new());
    }
    open(plain).map_or((String::new(), Vec::new()), |o| (o.text, o.files))
}

/// The link previews in a sealed payload.
pub(crate) fn embeds_of(plain: &str) -> Vec<crate::previews::Embed> {
    open(plain).map(|o| o.embeds).unwrap_or_default()
}

/// The pictures and theme colours of a sealed payload's link previews. An entry that names no preview,
/// or whose picture this device would not fetch, is left out.
pub(crate) fn embed_extras_of(plain: &str) -> Vec<EmbedExtra> {
    let Some(opened) = open(plain) else {
        return Vec::new();
    };
    let previews = opened.embeds.len();
    opened
        .extras
        .into_iter()
        .filter(|e| (e.index as usize) < previews)
        .filter(|e| match &e.image {
            Some(image) => valid_picture(image),
            None => true,
        })
        .collect()
}

/// A link preview's picture is trusted only when it is small enough to fetch on arrival and its size
/// is one a preview picture can have. Anything else is ignored.
fn valid_picture(p: &EmbedImage) -> bool {
    p.file.size <= PREVIEW_IMAGE_MAX_BYTES as u64
        && p.file.check(PREVIEW_IMAGE_MAX_BYTES as u64).is_ok()
        && (1..=PREVIEW_IMAGE_SIDE).contains(&p.width)
        && (1..=PREVIEW_IMAGE_SIDE).contains(&p.height)
}

/// The link previews of a sealed payload as the UI shows them, with the picture and theme colour this
/// device has. A picture still on its way is left out until it arrives.
pub(crate) fn embed_views(paths: &crate::store::Paths, plain: &str) -> Vec<crate::previews::EmbedView> {
    let extras = embed_extras_of(plain);
    embeds_of(plain)
        .into_iter()
        .enumerate()
        .map(|(i, embed)| {
            let extra = extras.iter().find(|e| e.index as usize == i);
            let picture = extra
                .and_then(|e| e.image.as_ref())
                .filter(|img| thumb_path(paths, &attachment_id(&img.file)).is_file());
            crate::previews::EmbedView {
                embed,
                image: picture.map(|img| thumb_path(paths, &attachment_id(&img.file)).to_string_lossy().into_owned()),
                image_w: picture.map(|img| img.width),
                image_h: picture.map(|img| img.height),
                theme: extra
                    .and_then(|e| e.theme)
                    .map(|c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])),
            }
        })
        .collect()
}

/// The thumbnails in a sealed payload. A thumbnail that could not be fetched on arrival is left out.
pub(crate) fn thumbs_of(plain: &str) -> Vec<Thumb> {
    open(plain)
        .map(|o| o.thumbs.into_iter().filter(valid_thumb).collect())
        .unwrap_or_default()
}

/// A sender's thumbnail is trusted only when it is small enough to fetch on arrival and its size is
/// one a thumbnail can have. Anything else is ignored, so no message makes this device fetch more
/// than `THUMB_AUTO_BYTES`, whatever the sender writes.
fn valid_thumb(t: &Thumb) -> bool {
    t.file.size <= THUMB_AUTO_BYTES
        && t.file.check(THUMB_AUTO_BYTES).is_ok()
        && (1..=THUMB_LONG_SIDE).contains(&t.width)
        && (1..=THUMB_LONG_SIDE).contains(&t.height)
}

/// The text part of a sealed payload.
pub(crate) fn text_of(plain: &str) -> String {
    unpack(plain).0
}

/// The id shown for an attachment: the base32 of the ciphertext hash.
pub(crate) fn attachment_id(file: &FileRef) -> String {
    data_encoding::BASE32_NOPAD.encode(&file.hash).to_lowercase()
}

/// A file as the UI shows it. Field names follow `07-visual-system.md`, Part 5.
#[derive(Clone, Debug, serde::Serialize)]
pub struct AttachmentView {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub mime: String,
    /// `available`, `downloading`, `paused`, `downloaded`, `failed`, `disk_full` or `too_large`.
    pub state: String,
    /// `0..1`.
    pub progress: f64,
    pub local_path: Option<String>,
    /// Why the last download failed, in words the card shows beside Retry. Set only while `state` is `failed` or
    /// `disk_full`.
    pub error: Option<String>,
    /// True until the file is on this device.
    pub needed: bool,
    pub seed: bool,
    /// Set when the file can run code, from its name and claimed type and, once it is here, its content. The card warns
    /// and offers no Open. Nothing here says a file with no flag is safe.
    pub danger: Option<dissent_files::Danger>,
    /// Why this file is not fetched on arrival though it is small enough: over this device's download limit, or over
    /// the server's. A download past this device's limit needs the person to go ahead anyway.
    pub over_limit: Option<String>,
    /// The preview, for an image that has one.
    pub thumb: Option<ThumbView>,
    /// The download's id, while this device has a transfer for the file.
    pub transfer_id: Option<String>,
    /// The providers that delivered bytes to the download, in the order they were tried.
    pub sources: Vec<FileSourceView>,
    /// Verified pieces of the download, while it has any.
    pub pieces: Option<PieceCounts>,
    /// How a file this device sent is moving to the devices fetching it, for a while after it was sent. `None` for
    /// someone else's file, and once this device stops following it (see `uploads`).
    pub upload: Option<crate::uploads::UploadView>,
}

/// Where one attachment stands on this device, before it becomes an [`AttachmentView`].
struct LocalState {
    state: &'static str,
    progress: f64,
    local_path: Option<PathBuf>,
    error: Option<String>,
}

/// Splits a transfer's stored error, `"<kind>: <reason>"`, into its kind and reason. A missing error is a plain failure.
fn split_failure(error: Option<&str>) -> (&str, String) {
    match error.and_then(|e| e.split_once(": ")) {
        Some((kind, reason)) => (kind, reason.to_string()),
        None => ("failed", error.unwrap_or("The download stopped.").to_string()),
    }
}

/// Why a download failed, as the attachment card says it.
pub(crate) fn failure_reason(e: &FilesError) -> String {
    match e {
        FilesError::NoProviders => "No device that has this file is known yet. Try again when the sender is online.".into(),
        FilesError::Fetch(_) => "Could not reach a device that has this file. Try again when the sender is online.".into(),
        FilesError::Refused(_) => "The devices that have this file did not share it with this device. They share files only with members of the server or conversation.".into(),
        FilesError::Decrypt => "The file that arrived did not match the one shared, so it was not saved.".into(),
        FilesError::Io(e) => format!("Could not save the file: {e}"),
        other => other.to_string(),
    }
}

/// One provider of a download, as the attachment card and the details panel show it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct FileSourceView {
    pub display_name: String,
    /// `direct`. The file store does not say whether a provider was reached directly or by relay.
    pub route: String,
    /// The average rate of this provider over the transfer so far, in bytes per second.
    pub rate_bps: u64,
}

/// Verified pieces of a download. A piece is 64 KiB of ciphertext, checked as it arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PieceCounts {
    pub total: u64,
    pub verified: u64,
}

/// The live per-provider counts of one download. Kept in memory: a restart starts the counts again.
#[derive(Clone, Debug, Default)]
pub(crate) struct LiveSources {
    /// The providers the download was given, in the order the file store tries them.
    pub providers: Vec<PeerAddr>,
    pub counts: Vec<SourceCount>,
    pub cipher: u64,
    /// When the meters last heard of these counts.
    pub metered: Option<std::time::Instant>,
}

/// The preview of an image. `state` is `available` until the thumbnail is fetched, then
/// `downloading` and `downloaded`. `path` is set once it is on this device.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ThumbView {
    pub state: String,
    pub path: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// Thumbnails at or under this size are fetched when their message arrives.
pub(crate) const THUMB_AUTO_BYTES: u64 = 64 * 1024;
/// The shortest time between two progress events of a download, and two updates of its speed.
const METER_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// A download or upload, as `list_transfers` lists it. `state` is `active`, `paused`, `waiting`,
/// `done` or `failed`. `direction` is `download` or `upload`.
#[derive(Clone, Debug, serde::Serialize)]
pub struct TransferView {
    pub id: String,
    pub message_id: String,
    pub direction: String,
    pub name: String,
    pub size: u64,
    pub state: String,
    pub progress: f64,
    pub peers: usize,
    pub started_ms: u64,
    pub local_path: Option<String>,
    pub error: Option<String>,
    /// Bytes per second coming in now, for a running download of a tracker listing.
    pub rate_bps: u64,
    /// The providers that have been tried or can be used, with what each delivered.
    pub sources: Vec<SourceView>,
    /// Verified pieces, while the download has counts.
    pub pieces: Option<PieceCounts>,
}

/// One provider of a transfer.
#[derive(Clone, Debug, serde::Serialize)]
pub struct SourceView {
    pub device: String,
    pub name: String,
    /// `waiting` while the transfer runs, and `done` once it finishes.
    pub state: String,
    /// Ciphertext bytes this provider delivered that are in the store.
    pub bytes: u64,
    /// Pieces this provider's bytes completed, each checked against the file's hashes.
    pub verified_pieces: u64,
}

/// One transfer the engine tracks. Downloads keep their providers, so they can resume.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Transfer {
    pub id: String,
    pub message_id: String,
    pub direction: String,
    pub file: FileRef,
    /// Provider addresses, as `PeerAddr` strings.
    pub providers: Vec<String>,
    pub state: String,
    pub progress: f64,
    pub started_ms: u64,
    pub local_path: Option<PathBuf>,
    pub error: Option<String>,
}

/// Attachment state that survives restarts, plus the transfers of this run.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct AttachBook {
    /// Mirror limits for seeding, as `(max_file_size, max_total)`. `None` means this device does
    /// not mirror.
    pub mirror: Option<(u64, u64)>,
    /// Files at or under this size download on arrival. `None` means always ask.
    pub auto_accept_bytes: Option<u64>,
    /// Whether this device makes link previews for messages it sends. Off by default.
    pub link_previews: bool,
    /// Where finished downloads go. `None` means the default folder, which follows the OS Downloads folder.
    pub download_dir: Option<PathBuf>,
    /// The folder downloads use when none is picked: the OS Downloads folder, set by the app on each start. Not
    /// stored, so a moved OS folder is picked up on the next start.
    #[serde(skip)]
    pub default_download_dir: Option<PathBuf>,
    /// A folder a download could not save to this run, as a write test then showed. Not stored.
    #[serde(skip)]
    pub unwritable_dir: Option<PathBuf>,
    /// Finished downloads: attachment id to local path.
    pub downloads: BTreeMap<String, PathBuf>,
    /// What each file on disk turned out to be, by attachment id, so a file is read once a run.
    #[serde(skip)]
    pub content_checks: std::sync::Mutex<BTreeMap<String, Option<dissent_files::Danger>>>,
    pub transfers: BTreeMap<String, Transfer>,
    /// Mirrored ciphertext: attachment id to its size.
    pub mirrored: BTreeMap<String, u64>,
    /// Files whose mirror is running now.
    #[serde(skip)]
    pub mirroring: std::collections::BTreeSet<String>,
    /// Running download tasks, by attachment id.
    #[serde(skip)]
    pub tasks: BTreeMap<String, tokio::task::JoinHandle<()>>,
    /// The default of "Remove identifying details" for photos and personal videos is off. False by default, so the
    /// details are removed unless the user changes a file's choice. Set by the app from its own settings on each start
    /// (`set_keep_photo_metadata`), so it is not stored here.
    #[serde(skip)]
    pub keep_photo_metadata: bool,
    /// How the files this device sent are moving. In memory only. See `uploads`.
    #[serde(skip)]
    pub uploads: crate::uploads::UploadBook,
}

/// A file to send, and whether its identifying details are removed. `scrub: None` follows the default for its kind
/// (`FileInspection::scrub_default`).
#[derive(Clone, Debug)]
pub struct OutgoingFile {
    pub path: PathBuf,
    pub scrub: Option<bool>,
}

impl From<PathBuf> for OutgoingFile {
    fn from(path: PathBuf) -> Self {
        Self { path, scrub: None }
    }
}

/// What the app shows for a file before it is sent: its kind, whether "Remove identifying details" starts on, and
/// whether the details can be removed at all (when they cannot, the app asks before sending it as it is).
#[derive(Clone, Debug, Serialize)]
pub struct FileInspection {
    pub path: String,
    pub kind: crate::scrub::MediaKind,
    pub scrub_default: bool,
    pub scrubbable: bool,
}

fn inspection_of(path: &Path, keep_default: bool) -> FileInspection {
    use crate::scrub::MediaKind;
    let found = crate::scrub::inspect(path, &mime_of(path));
    let scrub_default = !keep_default && match found.kind {
        MediaKind::Photo => true,
        MediaKind::Video => found.identifying,
        MediaKind::Audio | MediaKind::Other => false,
    };
    FileInspection { path: path.to_string_lossy().into_owned(), kind: found.kind, scrub_default, scrubbable: found.removable }
}

/// Each file's kind and whether its details are removed: its own choice, else the default for it.
async fn plan_files(files: &[OutgoingFile], keep_default: bool) -> Vec<(crate::scrub::MediaKind, bool)> {
    let files = files.to_vec();
    tokio::task::spawn_blocking(move || {
        files
            .iter()
            .map(|f| {
                let kind = crate::scrub::kind_of(&mime_of(&f.path));
                let scrub = f.scrub.unwrap_or_else(|| inspection_of(&f.path, keep_default).scrub_default);
                (kind, scrub)
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// A staged copy of a file being sent, in its own folder under the staging folder. Dropping it deletes both.
struct StagedCopy {
    dir: PathBuf,
    path: PathBuf,
}

impl Drop for StagedCopy {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.dir) {
            debug!(error = %e, "could not remove a staged copy");
        }
    }
}

/// The name a file goes out under when its details are removed: what it is, not what the camera or the owner called
/// it ("photo.jpg" rather than "IMG_20261029_1530.jpg" or "Maya's birthday.jpg"). `suffix` tells several apart.
fn generic_name(kind: crate::scrub::MediaKind, ext: &str, suffix: Option<&str>) -> String {
    use crate::scrub::MediaKind;
    let stem = match kind {
        MediaKind::Photo => "photo",
        MediaKind::Video => "video",
        MediaKind::Audio => "audio",
        MediaKind::Other => "file",
    };
    let stem = suffix.map_or_else(|| stem.to_string(), |s| format!("{stem}-{s}"));
    if ext.is_empty() { stem } else { format!("{stem}.{ext}") }
}

/// The original's extension, lowercased, if it is a plain one.
fn plain_ext(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_default()
}

/// Writes a copy of `path` without its identifying details, under `name`, to its own folder in `staging`. A photo that
/// had to be re-encoded gets a `.png` name. The original is never changed.
fn stage_scrubbed(staging: &Path, path: &Path, kind: crate::scrub::MediaKind, suffix: Option<&str>) -> std::result::Result<StagedCopy, crate::scrub::Failed> {
    let dir = staging.join(format!("{:016x}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir)?;
    let work = dir.join("scrubbing");
    let guard = StagedCopy { path: work.clone(), dir: dir.clone() };
    let how = crate::scrub::scrub(path, &work)?;
    let ext = match how {
        crate::scrub::Scrubbed::ReencodedPng => "png".to_string(),
        crate::scrub::Scrubbed::Cleaned => plain_ext(path),
    };
    let named = dir.join(generic_name(kind, &ext, suffix));
    std::fs::rename(&work, &named)?;
    let staged = StagedCopy { path: named, dir };
    std::mem::forget(guard); // `staged` owns the folder now
    Ok(staged)
}

#[cfg(test)]
mod staging_tests {
    use super::*;
    use crate::scrub::MediaKind;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dissent-staging-{tag}-{}-{:x}", std::process::id(), rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A real picture with an Exif block that holds a location, and a name that says who and when.
    fn tagged_jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_fn(4, 4, |x, y| image::Rgb([x as u8 * 60, y as u8 * 60, 90]));
        let mut clean = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut clean, image::ImageFormat::Jpeg).unwrap();
        let clean = clean.into_inner();
        let app0_end = 4 + u16::from_be_bytes([clean[4], clean[5]]) as usize;
        let exif = [b"Exif\0\0II*\0\x08\0\0\0\0\0".as_slice(), b"GPS 37.3349 N Owner Maya Doe"].concat();
        let mut j = clean[..app0_end].to_vec();
        j.extend_from_slice(&[0xFF, 0xE1]);
        j.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        j.extend_from_slice(&exif);
        j.extend_from_slice(&clean[app0_end..]);
        j
    }

    #[test]
    fn a_photo_is_sent_from_a_scrubbed_copy_under_a_generic_name_and_the_original_never_changes() {
        let dir = scratch("photo");
        let original = dir.join("IMG_20261029_1530 Maya.JPG");
        std::fs::write(&original, tagged_jpeg()).unwrap();
        let staged = stage_scrubbed(&dir.join("staging"), &original, MediaKind::Photo, None).expect("a scrubbed copy");
        assert_eq!(staged.path.file_name().unwrap(), "photo.jpg", "a generic name, with the extension lowercased");
        let copy = std::fs::read(&staged.path).unwrap();
        assert!(!copy.windows(7).any(|w| w == b"37.3349") && !copy.windows(8).any(|w| w == b"Maya Doe"));
        assert_eq!(std::fs::read(&original).unwrap(), tagged_jpeg(), "the original is untouched");
        let staged_dir = staged.dir.clone();
        drop(staged);
        assert!(!staged_dir.exists(), "the copy is deleted once it is no longer needed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_files_get_suffixes_and_a_file_that_cannot_be_scrubbed_is_refused() {
        assert_eq!(generic_name(MediaKind::Video, "mp4", Some("3fa2")), "video-3fa2.mp4");
        assert_eq!(generic_name(MediaKind::Other, "", None), "file");
        let dir = scratch("refuse");
        let notes = dir.join("notes.txt");
        std::fs::write(&notes, "by Maya Doe").unwrap();
        assert!(stage_scrubbed(&dir.join("staging"), &notes, MediaKind::Other, None).is_err());
        assert!(std::fs::read_dir(dir.join("staging")).map(|d| d.count()).unwrap_or(0) == 0, "a failed copy leaves nothing behind");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

impl AttachBook {
    pub fn load(paths: &crate::store::Paths) -> Result<Self> {
        let mut book: AttachBook = paths.read_bin(&paths.attachments())?.unwrap_or_default();
        // A download that was running when the engine stopped is paused. Its bytes are kept.
        for t in book.transfers.values_mut() {
            if t.state == "active" || t.state == "waiting" {
                t.state = "paused".into();
            }
        }
        Ok(book)
    }

    pub fn save(&self, paths: &crate::store::Paths) -> Result<()> {
        paths.write_bin(&paths.attachments(), self)
    }
}

fn mime_of(path: &Path) -> String {
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_string()
}

impl World {
    /// The attachments of a message, with their state on this device.
    /// The attachments of a message, as its card shows them. `server` is the largest file the message's server allows,
    /// for a message in one.
    pub(crate) fn attachment_views(&self, text: &str, server: Option<u64>) -> Vec<AttachmentView> {
        let (_, files) = unpack(text);
        let thumbs = thumbs_of(text);
        files
            .iter()
            .map(|a| {
                let id = attachment_id(&a.file);
                let thumb = thumbs
                    .iter()
                    .find(|t| t.of == a.file.hash)
                    .map(|t| self.thumb_view(&id, t));
                let LocalState { state, progress, local_path, error } = self.local_state(&id, &a.file);
                let state = state.to_string();
                let live = self.source_counts.get(&id);
                let transfer = self.attach.transfers.get(&id);
                let elapsed_ms = transfer.map_or(0, |t| now_ms().saturating_sub(t.started_ms));
                let sources = live
                    .map(|l| {
                        file_sources(
                            &source_views(l, "waiting", |p| device_name(self, p)),
                            elapsed_ms,
                        )
                    })
                    .unwrap_or_default();
                // A file this device sent shows under the name it has here; the others got it under the name it was
                // sent with, which is generic when its details were removed.
                let own_name = transfer
                    .filter(|t| t.direction == "upload")
                    .and_then(|t| t.local_path.as_ref())
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned());
                let name = own_name.unwrap_or_else(|| a.file.safe_name());
                let danger = dissent_files::danger_of_name(&name, &a.file.mime)
                    .or_else(|| local_path.as_deref().and_then(|path| self.content_danger(&id, path)));
                let upload = self.attach.uploads.view(&id, now_ms());
                AttachmentView {
                    over_limit: crate::limits::over_limit_note(&self.size_limits, server, a.file.size),
                    id: id.clone(),
                    danger,
                    name,
                    size: a.file.size,
                    mime: a.file.mime.clone(),
                    needed: state != "downloaded",
                    state,
                    progress,
                    local_path: local_path.map(|p| p.to_string_lossy().into_owned()),
                    error,
                    seed: a.seed,
                    thumb,
                    transfer_id: transfer.filter(|t| t.direction == "download").map(|_| id),
                    sources,
                    pieces: live.map(piece_counts),
                    upload,
                }
            })
            .collect()
    }

    /// What a file on this device is, by its content. Read once and remembered until the file is downloaded again.
    pub(crate) fn content_danger(&self, id: &str, path: &Path) -> Option<dissent_files::Danger> {
        let mut checks = self.attach.content_checks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *checks.entry(id.to_string()).or_insert_with(|| dissent_files::danger_of_path(path))
    }

    /// Where one attachment stands on this device. A file this device shared shows from the path it was shared
    /// from, and is never a failed download. Once that file is gone it is `available`: its ciphertext is still in the
    /// local store, so a download decrypts it without the network.
    fn local_state(&self, id: &str, file: &FileRef) -> LocalState {
        let at = |state, progress| LocalState { state, progress, local_path: None, error: None };
        if let Some(path) = self.attach.downloads.get(id) {
            return LocalState { local_path: Some(path.clone()), ..at("downloaded", 1.0) };
        }
        match self.attach.transfers.get(id) {
            Some(t) if t.direction == "upload" => match t.local_path.as_ref().filter(|p| p.is_file()) {
                Some(path) => LocalState { local_path: Some(path.clone()), ..at("downloaded", 1.0) },
                None => at("available", 0.0),
            },
            Some(t) => match t.state.as_str() {
                "active" | "waiting" => at("downloading", t.progress),
                "paused" => at("paused", t.progress),
                "failed" => {
                    let (kind, reason) = split_failure(t.error.as_deref());
                    LocalState { error: Some(reason), ..at(if kind == "disk_full" { "disk_full" } else { "failed" }, t.progress) }
                }
                // A finished download whose saved file is no longer recorded can be fetched again.
                _ => at("available", 0.0),
            },
            // Past the file format's ceiling, which no download can take.
            None if file.size > MAX_FILE_SIZE => at("too_large", 0.0),
            None => at("available", 0.0),
        }
    }

    /// The preview of an attachment on this device.
    fn thumb_view(&self, id: &str, t: &Thumb) -> ThumbView {
        let path = thumb_path(&self.paths, id);
        let (state, path) = if path.is_file() {
            ("downloaded", Some(path.to_string_lossy().into_owned()))
        } else if self.thumb_fetching.contains(id) {
            ("downloading", None)
        } else {
            ("available", None)
        };
        ThumbView {
            state: state.into(),
            path,
            width: t.width,
            height: t.height,
        }
    }
}

/// The blobs a message's thumbnails and preview pictures point at, as `(hash, ciphertext size)`. The sender tells the
/// seeders these so they can keep them (see `mirror_hint`), and nobody else does. A thumbnail is named only when its file
/// is marked `seed`, so a file its sender kept off the seeders keeps its thumbnail off them too. Preview pictures have
/// no such mark; they are the sender's own message's pictures.
pub(crate) fn media_blobs(plain: &str) -> Vec<([u8; 32], u64)> {
    let Some(o) = open(plain) else {
        return Vec::new();
    };
    let seeded = |of: &[u8; 32]| o.files.iter().any(|f| f.seed && f.file.hash == *of);
    let thumbs = o
        .thumbs
        .iter()
        .filter(|t| valid_thumb(t) && seeded(&t.of))
        .map(|t| (t.file.hash, t.file.cipher_size));
    let previews = o.extras.iter().filter_map(|e| e.image.as_ref()).map(|i| (i.file.hash, i.file.cipher_size));
    thumbs.chain(previews).collect()
}

/// Where the thumbnail of an attachment is stored on this device.
fn thumb_path(paths: &crate::store::Paths, id: &str) -> PathBuf {
    paths.thumbnails_dir().join(format!("{id}.jpg"))
}

impl Engine {
    /// Encrypts the files and returns them ready to pack into a message, with the thumbnails of the
    /// images among them. A file whose details are to be removed goes from a scrubbed copy under a generic name; one
    /// whose details cannot be removed fails the send, so nothing goes out with what the user asked to remove.
    pub(crate) async fn add_files(
        &self,
        community: Option<dissent_identity::CommunityId>,
        files: &[OutgoingFile],
        seed: bool,
    ) -> Result<(Vec<Attached>, Vec<Thumb>)> {
        for file in files {
            if let Ok(meta) = std::fs::metadata(&file.path) {
                let name = file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.check_upload(community, &name, meta.len())?;
            }
        }
        let mut out = Vec::new();
        let mut thumbs = Vec::new();
        let (keep_default, staging) = {
            let w = self.read();
            (w.attach.keep_photo_metadata, w.paths.staging_dir())
        };
        // How many files of each generic name this send has, so several photos become photo-xxxx.jpg.
        let plans: Vec<(crate::scrub::MediaKind, bool)> = plan_files(files, keep_default).await;
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        for (file, (kind, scrub)) in files.iter().zip(&plans) {
            if *scrub {
                *names.entry(generic_name(*kind, &plain_ext(&file.path), None)).or_default() += 1;
            }
        }
        for (file, (kind, scrub)) in files.iter().zip(plans) {
            let path = &file.path;
            let mime = mime_of(path);
            let staged = if scrub {
                let crowded = names.get(&generic_name(kind, &plain_ext(path), None)).copied().unwrap_or(0) > 1;
                let suffix = crowded.then(|| format!("{:04x}", rand::random::<u16>()));
                let (staging, source) = (staging.clone(), path.clone());
                let shown = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Some(
                    tokio::task::spawn_blocking(move || stage_scrubbed(&staging, &source, kind, suffix.as_deref()))
                        .await
                        .map_err(|e| CoreError::Invalid(format!("could not prepare {shown}: {e}")))?
                        .map_err(|e| {
                            debug!(file = %shown, reason = %e.0, "details not removed");
                            CoreError::Invalid(format!("Couldn't remove details from {shown}"))
                        })?,
                )
            } else {
                None
            };
            // The card of the send on its way shows the encryption, by the path the file was picked from.
            let (engine, shown) = (self.clone(), path.to_string_lossy().into_owned());
            let mut pace = crate::uploads::PreparePace::default();
            let progress = move |done: u64, total: u64| {
                if pace.due(done, total) {
                    let progress = if total == 0 { 1.0 } else { done as f64 / total as f64 };
                    engine.emit(EngineEvent::UploadPreparing { path: shown.clone(), progress });
                }
            };
            let input = Input::Path { path: staged.as_ref().map_or_else(|| path.clone(), |s| s.path.clone()), mime };
            let file = self.inner.files.add_with_progress(input, progress).await.map_err(files_err)?;
            drop(staged);
            // The sender's own message shows the original, which the staged copy was made from.
            self.record_upload(&file, path);
            if let Some(thumb) = self.thumbnail_of(path, &file).await {
                thumbs.push(thumb);
            }
            out.push(Attached {
                file,
                from: self.inner.me,
                seed,
            });
        }
        if !out.is_empty() {
            // The app lets the webview read the shared files on this event, before the message is shown.
            self.persist_attach();
            self.emit(EngineEvent::TransfersChanged);
        }
        Ok((out, thumbs))
    }

    /// Makes and stores the thumbnail of an image or video file. Other files have none, and neither does
    /// an image that cannot be decoded or is too large to preview, or a video this build cannot read.
    async fn thumbnail_of(&self, path: &Path, file: &FileRef) -> Option<Thumb> {
        let Thumbnail { jpeg, width, height } = if crate::video_thumbs::is_video(&file.mime) {
            crate::video_thumbs::video_thumbnail(path).await?
        } else if file.mime.starts_with("image/") {
            let len = tokio::fs::metadata(path).await.ok()?.len();
            if len > THUMB_SOURCE_MAX as u64 {
                return None;
            }
            let data = tokio::fs::read(path).await.ok()?;
            tokio::task::spawn_blocking(move || make_thumbnail(&data)).await.ok()??
        } else {
            return None;
        };
        // The sender's own preview is kept where a fetched one would go, so its message never waits for a fetch.
        if let Err(e) = keep_picture(&self.read().paths, file, &jpeg) {
            debug!(error = %e, "could not keep our own thumbnail");
        }
        let stored = self
            .inner
            .files
            .add(Input::Bytes {
                name: "thumbnail.jpg".into(),
                mime: "image/jpeg".into(),
                data: jpeg,
            })
            .await
            .map_err(|e| debug!(error = %e, "could not store a thumbnail"))
            .ok()?;
        Some(Thumb {
            of: file.hash,
            file: stored,
            width,
            height,
        })
    }

    /// Records a file this device shared, with the path it was shared from. The sender's message shows that file
    /// while it stays there; it never downloads its own file.
    fn record_upload(&self, file: &FileRef, source: &Path) {
        let mut guard = self.write();
        let id = attachment_id(file);
        guard.attach.uploads.track(file.hash, id.clone(), file.cipher_size, now_ms());
        guard.attach.transfers.insert(
            id.clone(),
            Transfer {
                id,
                message_id: String::new(),
                direction: "upload".into(),
                file: file.clone(),
                providers: Vec::new(),
                state: "done".into(),
                progress: 1.0,
                started_ms: now_ms(),
                local_path: Some(source.to_path_buf()),
                error: None,
            },
        );
    }

    /// Sends a message with files in a channel. `text` may be empty.
    pub async fn send_files(
        &self,
        community: dissent_identity::CommunityId,
        channel: dissent_events::ChannelId,
        paths: Vec<PathBuf>,
        text: String,
        seed: bool,
    ) -> Result<crate::views::MessageItem> {
        self.send_files_with(community, channel, paths, text, seed, Mentions::default()).await
    }

    /// Sends files to a channel with a message that mentions the people in `mentions`.
    pub async fn send_files_with(
        &self,
        community: dissent_identity::CommunityId,
        channel: dissent_events::ChannelId,
        paths: Vec<PathBuf>,
        text: String,
        seed: bool,
        mentions: Mentions,
    ) -> Result<crate::views::MessageItem> {
        let files: Vec<OutgoingFile> = paths.into_iter().map(OutgoingFile::from).collect();
        self.send_files_with_options(community, channel, files, text, seed, mentions).await
    }

    /// Sends files to a channel, each with its own "Remove identifying details" choice.
    pub async fn send_files_with_options(
        &self,
        community: dissent_identity::CommunityId,
        channel: dissent_events::ChannelId,
        files: Vec<OutgoingFile>,
        text: String,
        seed: bool,
        mentions: Mentions,
    ) -> Result<crate::views::MessageItem> {
        let (attached, thumbs) = self.add_files(Some(community), &files, seed).await?;
        let plain = pack_all(text.trim(), &attached, &[], &thumbs, Some(&mentions))?;
        self.send_channel_plain(community, channel, plain).await
    }

    /// Sends files to a conversation. `text` may be empty.
    pub async fn send_conversation_files(
        &self,
        conv: crate::groups::ConvId,
        paths: Vec<PathBuf>,
        text: String,
    ) -> Result<crate::views::DmItem> {
        let files: Vec<OutgoingFile> = paths.into_iter().map(OutgoingFile::from).collect();
        self.send_conversation_files_with(conv, files, text).await
    }

    /// Sends files to a conversation, each with its own "Remove identifying details" choice.
    pub async fn send_conversation_files_with(
        &self,
        conv: crate::groups::ConvId,
        files: Vec<OutgoingFile>,
        text: String,
    ) -> Result<crate::views::DmItem> {
        let (attached, thumbs) = self.add_files(None, &files, true).await?;
        let plain = pack_full(text.trim(), &attached, &[], &thumbs)?;
        self.send_conversation_plain(conv, plain).await
    }

    /// Sends files to a person in a 1:1 conversation. `text` may be empty.
    pub async fn send_dm_files(
        &self,
        peer: dissent_identity::RootId,
        paths: Vec<PathBuf>,
        text: String,
    ) -> Result<crate::views::DmItem> {
        let conv = self.ensure_dm(peer)?;
        self.send_conversation_files(conv, paths, text).await
    }

    /// Sends files to a person in a 1:1 conversation, each with its own "Remove identifying details" choice.
    pub async fn send_dm_files_with(&self, peer: dissent_identity::RootId, files: Vec<OutgoingFile>, text: String) -> Result<crate::views::DmItem> {
        let conv = self.ensure_dm(peer)?;
        self.send_conversation_files_with(conv, files, text).await
    }

    /// The kind of each file, whether "Remove identifying details" starts on for it, and whether its details can be
    /// removed. Photos start on, and so do videos that name the device or place they were recorded with, unless the
    /// user made "keep" the default; music, other videos and other files start off.
    pub async fn inspect_files(&self, paths: Vec<PathBuf>) -> Vec<FileInspection> {
        let keep_default = self.read().attach.keep_photo_metadata;
        tokio::task::spawn_blocking(move || paths.iter().map(|p| inspection_of(p, keep_default)).collect())
            .await
            .unwrap_or_default()
    }

    /// Providers for files from `roots`: their devices whose addresses we know.
    pub(crate) fn providers_for(&self, roots: &[RootId]) -> Vec<PeerAddr> {
        let w = self.read();
        let devices: Vec<dissent_identity::DeviceId> =
            roots.iter().flat_map(|r| w.directory.devices_of(r)).collect();
        w.addresses
            .peers()
            .into_iter()
            .filter(|p| devices.contains(&p.id) && p.id != self.inner.identity.device_id())
            .collect()
    }

    /// Starts a download for one attachment of a message. Community messages are found through
    /// `community`, and direct messages through `None`.
    pub async fn download_attachment(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: String,
        attachment: String,
    ) -> Result<TransferView> {
        self.download_attachment_with(community, message, attachment, false).await
    }

    /// `download_attachment`, past this device's download limit when `anyway` is set: the person chose to.
    pub async fn download_attachment_with(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: String,
        attachment: String,
        anyway: bool,
    ) -> Result<TransferView> {
        let (file, roots, message_id) = self.locate_attachment(community, &message, &attachment)?;
        let id = attachment_id(&file);
        if self.read().local_state(&id, &file).state == "downloaded" {
            // Already here: downloaded before, or shared from this device and still where it was shared from.
            return self.transfer_view(&id);
        }
        if file.size > MAX_FILE_SIZE {
            return Err(CoreError::Invalid("file is over the size limit".into()));
        }
        self.check_download(file.size, anyway)?;
        let providers = self.providers_for(&roots);
        {
            let mut guard = self.write();
            if let Some(t) = guard.attach.transfers.get(&id) {
                if t.state == "active" || t.state == "waiting" {
                    drop(guard);
                    return self.transfer_view(&id);
                }
            }
            guard.attach.transfers.insert(
                id.clone(),
                Transfer {
                    id: id.clone(),
                    message_id: message_id.clone(),
                    direction: "download".into(),
                    file,
                    providers: providers.iter().map(|p| p.to_string()).collect(),
                    state: "active".into(),
                    progress: 0.0,
                    started_ms: now_ms(),
                    local_path: None,
                    error: None,
                },
            );
        }
        self.persist_attach();
        self.start_download(&id);
        self.emit(EngineEvent::TransfersChanged);
        self.transfer_view(&id)
    }

    /// The sealed text of a message, and the roots that may hold its files.
    fn message_text(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: &str,
    ) -> Result<(String, Vec<RootId>)> {
        let w = self.read();
        match community {
            Some(c) => {
                let comm = w
                    .communities
                    .get(&c)
                    .ok_or_else(|| CoreError::NotFound(format!("community {c}")))?;
                let id: dissent_events::EventId = message
                    .parse()
                    .map_err(|_| CoreError::Invalid("not a message id".into()))?;
                let text = comm
                    .content
                    .get(&id)
                    .map(|(_, t)| t.clone())
                    .ok_or_else(|| CoreError::NotFound(format!("message {message}")))?;
                let roots: Vec<RootId> = comm.state().members.keys().copied().collect();
                Ok((text, roots))
            }
            None => {
                let m = w
                    .conv_msgs
                    .values()
                    .flatten()
                    .find(|m| {
                        data_encoding::BASE32_NOPAD.encode(&m.id).to_lowercase() == message
                    })
                    .ok_or_else(|| CoreError::NotFound(format!("message {message}")))?;
                let roots = w
                    .conv_book
                    .convs
                    .get(&m.conv)
                    .map(|meta| meta.members.clone())
                    .unwrap_or_default();
                Ok((m.text.clone(), roots))
            }
        }
    }

    /// The file, providers and message id for an attachment, found in the message text.
    fn locate_attachment(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: &str,
        attachment: &str,
    ) -> Result<(FileRef, Vec<RootId>, String)> {
        let (text, mut roots) = self.message_text(community, message)?;
        let (_, files) = unpack(&text);
        let found = files
            .into_iter()
            .find(|a| attachment_id(&a.file) == attachment)
            .ok_or_else(|| CoreError::NotFound(format!("attachment {attachment}")))?;
        roots.retain(|r| *r != self.inner.me);
        if !roots.contains(&found.from) {
            roots.insert(0, found.from);
        }
        Ok((found.file, roots, message.to_string()))
    }

    /// The thumbnail of an attachment, and the providers that may hold it. The sender's roots come
    /// first, as they do for the file.
    fn locate_thumb(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: &str,
        attachment: &str,
    ) -> Result<(FileRef, Vec<RootId>)> {
        let (text, mut roots) = self.message_text(community, message)?;
        let (_, files) = unpack(&text);
        let of = files
            .iter()
            .find(|a| attachment_id(&a.file) == attachment)
            .ok_or_else(|| CoreError::NotFound(format!("attachment {attachment}")))?;
        let thumb = thumbs_of(&text)
            .into_iter()
            .find(|t| t.of == of.file.hash)
            .ok_or_else(|| CoreError::NotFound(format!("thumbnail of {attachment}")))?;
        roots.retain(|r| *r != self.inner.me);
        if !roots.contains(&of.from) {
            roots.insert(0, of.from);
        }
        Ok((thumb.file, roots))
    }

    /// The picture of a link preview, and the providers that may hold it, found by its attachment id.
    fn locate_embed_image(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: &str,
        picture: &str,
    ) -> Result<(FileRef, Vec<RootId>)> {
        let (text, mut roots) = self.message_text(community, message)?;
        let image = embed_extras_of(&text)
            .into_iter()
            .filter_map(|e| e.image)
            .find(|img| attachment_id(&img.file) == picture)
            .ok_or_else(|| CoreError::NotFound(format!("picture {picture}")))?;
        roots.retain(|r| *r != self.inner.me);
        Ok((image.file, roots))
    }

    pub(crate) fn transfer_view(&self, id: &str) -> Result<TransferView> {
        let w = self.read();
        if let Some(path) = w.attach.downloads.get(id) {
            return Ok(TransferView {
                id: id.to_string(),
                message_id: String::new(),
                direction: "download".into(),
                name: String::new(),
                size: 0,
                state: "done".into(),
                progress: 1.0,
                peers: 0,
                started_ms: 0,
                local_path: Some(path.to_string_lossy().into_owned()),
                error: None,
                sources: Vec::new(),
                pieces: None,
                rate_bps: 0,
            });
        }
        let t = w
            .attach
            .transfers
            .get(id)
            .ok_or_else(|| CoreError::NotFound(format!("transfer {id}")))?;
        Ok(view_of(t, &w))
    }

    /// Every transfer this run, downloads and uploads.
    pub fn transfers(&self) -> Vec<TransferView> {
        let (mut views, hashes): (Vec<TransferView>, Vec<[u8; 32]>) = {
            let w = self.read();
            w.attach.transfers.values().map(|t| (view_of(t, &w), t.file.hash)).unzip()
        };
        for (view, hash) in views.iter_mut().zip(hashes) {
            if view.state == "active" {
                view.rate_bps = self.received_rate(&hash);
            }
        }
        views
    }

    /// Stops a download and keeps what it has. It can resume later.
    pub fn pause_transfer(&self, id: &str) -> Result<()> {
        let running = self.read().attach.transfers.get(id).is_some_and(|t| t.state == "active");
        if !running {
            return Err(CoreError::Invalid("transfer is not running".into()));
        }
        self.abort_task(id);
        self.set_state(id, "paused", None)
    }

    /// Writes the attachment book to disk.
    pub(crate) fn persist_attach(&self) {
        let guard = self.read();
        if let Err(e) = guard.attach.save(&guard.paths) {
            warn!(error = %e, "could not save transfers");
        }
    }

    /// Mirrored attachments on this device, by attachment id.
    pub fn mirrored_attachments(&self) -> Vec<String> {
        self.read().attach.mirrored.keys().cloned().collect()
    }

    /// Continues a paused or failed download from the bytes it already has.
    pub fn resume_transfer(&self, id: &str) -> Result<()> {
        self.set_state(id, "active", None)?;
        self.start_download(id);
        Ok(())
    }

    pub fn retry_transfer(&self, id: &str) -> Result<()> {
        self.resume_transfer(id)
    }

    /// Stops a download and drops its row. The partial bytes stay until they expire.
    pub fn cancel_transfer(&self, id: &str) -> Result<()> {
        self.abort_task(id);
        let removed = self.write().attach.transfers.remove(id);
        // A folder's staged files are kept only while the download can still resume.
        if removed.is_some_and(|t| t.message_id.starts_with(crate::tracker::folder::FOLDER_PREFIX)) {
            self.remove_folder_staging(id);
        }
        self.persist_attach();
        self.emit(EngineEvent::TransfersChanged);
        Ok(())
    }

    /// Removes a row from the list. Same as cancel for a finished transfer.
    pub fn remove_transfer(&self, id: &str) -> Result<()> {
        self.write().source_counts.remove(id);
        self.cancel_transfer(id)
    }

    /// Stores the latest per-provider counts of a download, for the views.
    pub(crate) fn record_sources(&self, id: &str, counts: &[SourceCount]) {
        let totals = {
            let mut w = self.write();
            let hash = w.attach.transfers.get(id).map(|t| t.file.hash);
            let Some(live) = w.source_counts.get_mut(id) else { return };
            live.counts = counts.to_vec();
            let due = live.metered.is_none_or(|at| at.elapsed() >= METER_EVERY);
            if due {
                live.metered = Some(std::time::Instant::now());
            }
            let totals: Vec<(dissent_identity::DeviceId, u64)> = counts
                .iter()
                .filter_map(|c| live.providers.get(c.index).map(|p| (p.id, c.bytes)))
                .collect();
            hash.filter(|_| due).map(|hash| (hash, totals))
        };
        if let Some((hash, totals)) = totals {
            self.meter_received(hash, &totals);
        }
    }

    fn abort_task(&self, id: &str) {
        if let Some(h) = self.write().attach.tasks.remove(id) {
            h.abort();
        }
    }

    fn set_state(&self, id: &str, state: &str, error: Option<String>) -> Result<()> {
        let mut guard = self.write();
        let t = guard
            .attach
            .transfers
            .get_mut(id)
            .ok_or_else(|| CoreError::NotFound(format!("transfer {id}")))?;
        t.state = state.to_string();
        if error.is_some() {
            t.error = error;
        }
        drop(guard);
        self.emit(EngineEvent::TransfersChanged);
        Ok(())
    }

    /// Spawns the task that fetches one download, and keeps its handle so it can be paused.
    pub(crate) fn start_download(&self, id: &str) {
        let engine = Engine {
            inner: self.inner.clone(),
        };
        let id_owned = id.to_string();
        // Under the write lock, which shutdown takes to collect these handles after it set `stopping`.
        let mut w = self.write();
        if self.inner.stopping.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let handle = tokio::spawn(async move {
            engine.run_download(&id_owned).await;
        });
        w.attach.tasks.insert(id.to_string(), handle);
    }

    async fn run_download(&self, id: &str) {
        // A whole folder downloads file by file. See `tracker::folder`.
        if self.read().attach.transfers.get(id).is_some_and(|t| t.message_id.starts_with(crate::tracker::folder::FOLDER_PREFIX)) {
            return self.run_folder_download(id).await;
        }
        let (file, providers, message_id) = {
            let w = self.read();
            match w.attach.transfers.get(id) {
                Some(t) => (t.file.clone(), t.providers.clone(), t.message_id.clone()),
                None => return,
            }
        };
        let (peers, from): (Vec<PeerAddr>, Vec<_>) = providers
            .iter()
            .filter_map(|p| p.parse::<PeerAddr>().ok())
            .filter_map(|p| p.clone().to_iroh().ok().map(|iroh| (p, iroh)))
            .unzip();
        self.write().source_counts.insert(
            id.to_string(),
            LiveSources {
                providers: peers,
                counts: Vec::new(),
                cipher: file.cipher_size,
                metered: None,
            },
        );
        let node = self.node();
        let dest = self.download_dir();
        if let Err(e) = std::fs::create_dir_all(&dest) {
            self.write().attach.unwritable_dir = Some(dest);
            self.fail(id, "failed", format!("Could not create the download folder: {e}"));
            return;
        }
        let engine = Engine {
            inner: self.inner.clone(),
        };
        let att = id.to_string();
        let msg = message_id.clone();
        let sink = Engine {
            inner: self.inner.clone(),
        };
        let sink_id = id.to_string();
        let mut told = None::<std::time::Instant>;
        let on_progress = move |held: u64, total: u64| {
            let progress = if total == 0 { 0.0 } else { held as f64 / total as f64 };
            // The state always moves; the event is at most about ten a second, or a fast download floods the app.
            let tell = held >= total || told.is_none_or(|at: std::time::Instant| at.elapsed() >= METER_EVERY);
            if tell {
                told = Some(std::time::Instant::now());
            }
            engine.set_progress(&att, progress, &msg, tell);
        };
        let on_sources = move |counts: &[SourceCount]| sink.record_sources(&sink_id, counts);
        // A tracker listing comes from its whole swarm at once; an attachment from its providers in turn.
        let swarm = message_id.starts_with(crate::tracker::catalog::TRANSFER_PREFIX);
        let mut failed: Vec<usize> = Vec::new();
        let result = if swarm {
            match self.inner.files.fetch_swarm(node.endpoint(), &from, &file, &dest, on_progress, on_sources).await {
                Ok(done) => {
                    failed = done.failed;
                    // A listing's key comes from the fingerprint it claims, so a lister could encrypt other bytes under
                    // it. The saved file must hash to that fingerprint, or it is removed.
                    match self.check_listing_download(&message_id, &done.path).await {
                        Ok(()) => Ok(done.path),
                        Err(e) => {
                            let _ = std::fs::remove_file(&done.path);
                            self.release_blobs(vec![file.hash]);
                            Err(e)
                        }
                    }
                }
                Err(e) => Err(e),
            }
        } else {
            self.inner.files.fetch_tallied(node.endpoint(), &from, &file, &dest, on_progress, on_sources).await
        };
        match result {
            Ok(path) => {
                {
                    let mut guard = self.write();
                    guard.attach.downloads.insert(id.to_string(), path.clone());
                    if guard.attach.unwritable_dir.as_deref() == Some(dest.as_path()) {
                        guard.attach.unwritable_dir = None;
                    }
                    guard.attach.content_checks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
                    if let Some(t) = guard.attach.transfers.get_mut(id) {
                        t.state = "done".into();
                        t.progress = 1.0;
                        t.local_path = Some(path.clone());
                    }
                    guard.attach.tasks.remove(id);
                    if let Err(e) = guard.attach.save(&guard.paths) {
                        warn!(error = %e, "could not save download state");
                    }
                }
                // A tracker listing is kept and seeded once it is in. See `tracker::catalog`.
                if swarm {
                    self.seed_downloaded(&message_id, file.hash, path.clone()).await;
                    self.send_receipt(id, &message_id, &failed).await;
                }
                self.emit(EngineEvent::AttachmentProgress {
                    message_id,
                    attachment_id: id.to_string(),
                    progress: 1.0,
                });
                self.emit(EngineEvent::TransfersChanged);
            }
            Err(FilesError::DiskFull { .. }) => self.fail(id, "disk_full", "Not enough disk space.".into()),
            Err(e) => {
                debug!(error = %e, "download failed");
                // A failed save is the one time after picking that the folder gets a write test.
                if matches!(e, FilesError::Io(_)) && check_writable_dir(&dest).is_err() {
                    self.write().attach.unwritable_dir = Some(dest.clone());
                }
                self.fail(id, "failed", failure_reason(&e));
            }
        }
    }

    pub(crate) fn fail_transfer(&self, id: &str, state: &str, error: String) {
        self.fail(id, state, error);
    }

    fn fail(&self, id: &str, state: &str, error: String) {
        {
            let mut guard = self.write();
            guard.attach.tasks.remove(id);
            if let Some(t) = guard.attach.transfers.get_mut(id) {
                t.state = "failed".into();
                t.error = Some(format!("{state}: {error}"));
            }
        }
        self.persist_attach();
        self.emit(EngineEvent::TransfersChanged);
    }

    pub(crate) fn set_progress(&self, id: &str, progress: f64, message_id: &str, tell: bool) {
        let changed = {
            let mut guard = self.write();
            match guard.attach.transfers.get_mut(id) {
                Some(t) => {
                    t.progress = progress;
                    true
                }
                None => false,
            }
        };
        if changed && tell {
            self.emit(EngineEvent::AttachmentProgress {
                message_id: message_id.to_string(),
                attachment_id: id.to_string(),
                progress,
            });
        }
    }

    /// Turns on mirroring for seeding, or turns it off with `None`.
    pub fn set_mirror_policy(&self, policy: Option<MirrorPolicy>) -> Result<()> {
        let mut guard = self.write();
        guard.attach.mirror = policy.map(|p| (p.max_file_size, p.max_total));
        guard.attach.save(&guard.paths)
    }

    /// Called when a message with files arrives. A device that opted in mirrors the ciphertext of
    /// every file marked `seed`, within its policy. Mirroring runs in the background.
    pub(crate) fn maybe_mirror(&self, plain: &str) {
        let (_, files) = unpack(plain);
        if files.is_empty() {
            return;
        }
        let policy = {
            let w = self.read();
            match w.attach.mirror {
                Some((max_file_size, max_total)) => MirrorPolicy {
                    max_file_size,
                    max_total,
                },
                None => return,
            }
        };
        for a in files.into_iter().filter(|a| a.seed && a.from != self.inner.me) {
            let providers: Vec<_> = self
                .providers_for(&[a.from])
                .iter()
                .filter_map(|p| p.to_iroh().ok())
                .collect();
            let engine = Engine {
                inner: self.inner.clone(),
            };
            let policy = MirrorPolicy {
                max_file_size: policy.max_file_size,
                max_total: policy.max_total,
            };
            let id = attachment_id(&a.file);
            let size = a.file.cipher_size;
            self.spawn_task(async move {
                let node = engine.node();
                let result = engine
                    .inner
                    .files
                    .mirror(
                        node.endpoint(),
                        &providers,
                        a.file.hash,
                        a.file.cipher_size,
                        policy,
                        |_, _| {},
                    )
                    .await;
                match result {
                    Ok(()) => {
                        let mut guard = engine.write();
                        guard.attach.mirrored.insert(id, size);
                        if let Err(e) = guard.attach.save(&guard.paths) {
                            warn!(error = %e, "could not save mirror state");
                        }
                    }
                    Err(e) => debug!(error = %e, "not mirroring a file"),
                }
            });
        }
    }

    /// Opens the Files store. Mounted on the node, so it lives as long as the node.
    pub(crate) async fn open_files(dir: &Path) -> Result<dissent_files::Files> {
        dissent_files::Files::open(dir)
            .await
            .map_err(files_err)
    }
}

/// The name shown for a provider device: its person's name, or the device id when it is unknown.
fn device_name(w: &World, p: &PeerAddr) -> String {
    w.directory
        .root_of(&p.id)
        .map(|r| w.display_name(&r))
        .unwrap_or_else(|| p.id.to_string())
}

/// The per-provider view of a download's live counts, in the order the providers were tried.
pub(crate) fn source_views(
    live: &LiveSources,
    state: &str,
    name_of: impl Fn(&PeerAddr) -> String,
) -> Vec<SourceView> {
    live.providers
        .iter()
        .zip(live.counts.iter())
        .map(|(p, c)| SourceView {
            device: p.id.to_string(),
            name: name_of(p),
            state: state.to_string(),
            bytes: c.bytes,
            verified_pieces: c.pieces,
        })
        .collect()
}

/// The pieces of a download, from its live counts.
pub(crate) fn piece_counts(live: &LiveSources) -> PieceCounts {
    PieceCounts {
        total: pieces_of(live.cipher),
        verified: live.counts.iter().map(|c| c.pieces).sum(),
    }
}

/// The providers that delivered bytes, as the attachment card lists them. A provider that has not
/// delivered anything yet is left out, so "From N sources" counts the ones that served the file.
pub(crate) fn file_sources(sources: &[SourceView], elapsed_ms: u64) -> Vec<FileSourceView> {
    sources
        .iter()
        .filter(|s| s.bytes > 0)
        .map(|s| FileSourceView {
            display_name: s.name.clone(),
            route: "direct".into(),
            rate_bps: s.bytes.saturating_mul(1000).checked_div(elapsed_ms).unwrap_or(0),
        })
        .collect()
}

fn view_of(t: &Transfer, w: &World) -> TransferView {
    let live = w.source_counts.get(&t.id);
    let sources = match live {
        Some(live) => {
            let state = if t.state == "done" { "done" } else { "waiting" };
            source_views(live, state, |p| device_name(w, p))
        }
        None => t
            .providers
            .iter()
            .filter_map(|p| p.parse::<PeerAddr>().ok())
            .map(|p| SourceView {
                device: p.id.to_string(),
                name: device_name(w, &p),
                state: if t.state == "done" { "done" } else { "waiting" }.to_string(),
                bytes: 0,
                verified_pieces: 0,
            })
            .collect(),
    };
    // A file this device sent is running while it is being sent to someone: how far the furthest is, at what rate.
    let sending = (t.direction == "upload").then(|| w.attach.uploads.view(&t.id, now_ms())).flatten().filter(|u| u.sending_to > 0);
    let (state, progress, rate_bps, peers) = match &sending {
        Some(u) => ("active".to_string(), u.progress, u.rate_bps, u.sending_to as usize),
        None => (t.state.clone(), t.progress, 0, t.providers.len()),
    };
    TransferView {
        rate_bps,
        pieces: live.map(piece_counts),
        sources,
        id: t.id.clone(),
        message_id: t.message_id.clone(),
        direction: t.direction.clone(),
        name: t.file.safe_name(),
        size: t.file.size,
        state,
        progress,
        peers,
        started_ms: t.started_ms,
        local_path: t.local_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        error: t.error.clone(),
    }
}

fn files_err(e: FilesError) -> CoreError {
    CoreError::Invalid(format!("files: {e}"))
}

/// Starts a cleartext manifest in front of a sealed payload. The manifest lists each file's
/// ciphertext hash and size, and whether it may be mirrored. It is inside the signed event, so
/// it cannot be changed. No key, name or MIME type is in it.
pub(crate) const MANIFEST_MAGIC: &[u8] = b"DFM1";

/// One file in the cleartext manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ManifestEntry {
    pub hash: [u8; 32],
    pub cipher_size: u64,
    pub seed: bool,
}

/// The manifest for the files in a sealed text.
pub(crate) fn manifest_of(plain: &str) -> Vec<ManifestEntry> {
    unpack(plain)
        .1
        .iter()
        .map(|a| ManifestEntry {
            hash: a.file.hash,
            cipher_size: a.file.cipher_size,
            seed: a.seed,
        })
        .collect()
}

/// The cleartext header in front of a sealed payload, inside the signed event: the manifest, and the commitment to
/// the text (`text_commit`). The block is `MANIFEST_MAGIC`, its length, the postcard manifest, then a postcard
/// `HeaderTail` when there is a commitment. A release from before the commitment decodes the manifest and ignores
/// the rest of the block, so it still finds the ciphertext after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SealedHeader {
    pub manifest: Vec<ManifestEntry>,
    pub commitment: Option<crate::text_commit::TextCommitment>,
}

/// What follows the manifest in the header block. Appended fields go after `commitment`.
#[derive(Serialize, Deserialize)]
struct HeaderTail {
    commitment: crate::text_commit::TextCommitment,
}

/// Puts the header in front of the ciphertext. A payload without files or commitment is unchanged.
pub(crate) fn wrap_header(header: &SealedHeader, ciphertext: Vec<u8>) -> Result<Vec<u8>> {
    if *header == SealedHeader::default() {
        return Ok(ciphertext);
    }
    let encoding = |e: postcard::Error| CoreError::Encoding(e.to_string());
    let mut body = postcard::to_allocvec(&header.manifest).map_err(encoding)?;
    if let Some(commitment) = header.commitment {
        body.extend(postcard::to_allocvec(&HeaderTail { commitment }).map_err(encoding)?);
    }
    let mut out = MANIFEST_MAGIC.to_vec();
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
    out.extend(ciphertext);
    Ok(out)
}

/// Splits the header off a payload. A payload without a well-formed header returns an empty one and unchanged bytes.
pub(crate) fn split_header(payload: &[u8]) -> (SealedHeader, &[u8]) {
    let Some(rest) = payload.strip_prefix(MANIFEST_MAGIC) else {
        return (SealedHeader::default(), payload);
    };
    if rest.len() < 4 {
        return (SealedHeader::default(), payload);
    }
    let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
    if rest.len() < 4 + len {
        return (SealedHeader::default(), payload);
    }
    match postcard::take_from_bytes::<Vec<ManifestEntry>>(&rest[4..4 + len]) {
        Ok((manifest, tail)) => {
            let commitment = postcard::from_bytes::<HeaderTail>(tail).ok().map(|t| t.commitment);
            (SealedHeader { manifest, commitment }, &rest[4 + len..])
        }
        Err(_) => (SealedHeader::default(), payload),
    }
}

/// Puts the manifest in front of the MLS ciphertext. A payload without files is unchanged.
pub(crate) fn wrap_manifest(entries: &[ManifestEntry], ciphertext: Vec<u8>) -> Result<Vec<u8>> {
    wrap_header(&SealedHeader { manifest: entries.to_vec(), commitment: None }, ciphertext)
}

/// Splits the manifest off a payload. A payload without a well-formed manifest returns no entries
/// and unchanged bytes.
pub(crate) fn split_manifest(payload: &[u8]) -> (Vec<ManifestEntry>, &[u8]) {
    let (header, rest) = split_header(payload);
    (header.manifest, rest)
}

/// True when the manifest describes exactly the files in the sealed text, in order.
pub(crate) fn manifest_matches(entries: &[ManifestEntry], files: &[Attached]) -> bool {
    entries.len() == files.len()
        && entries.iter().zip(files).all(|(e, a)| {
            e.hash == a.file.hash && e.cipher_size == a.file.cipher_size && e.seed == a.seed
        })
}

impl Engine {
    /// Mirrors the ciphertext of files named in a manifest, from the device that signed the event.
    /// Runs for any device with a mirror policy, including storage-only members that cannot read
    /// the sealed text. Files already mirrored, or being mirrored, are skipped.
    pub(crate) fn mirror_manifest(&self, device: dissent_identity::DeviceId, entries: &[ManifestEntry]) {
        let (policy, providers) = {
            let w = self.read();
            let Some((max_file_size, max_total)) = w.attach.mirror else {
                return;
            };
            let providers: Vec<_> = w
                .addresses
                .peers()
                .into_iter()
                .filter(|p| p.id == device)
                .filter_map(|p| p.to_iroh().ok())
                .collect();
            (
                MirrorPolicy {
                    max_file_size,
                    max_total,
                },
                providers,
            )
        };
        if providers.is_empty() {
            return;
        }
        for e in entries.iter().filter(|e| e.seed) {
            let id = data_encoding::BASE32_NOPAD.encode(&e.hash).to_lowercase();
            {
                let mut guard = self.write();
                if guard.attach.mirrored.contains_key(&id) || !guard.attach.mirroring.insert(id.clone()) {
                    continue;
                }
            }
            let engine = Engine {
                inner: self.inner.clone(),
            };
            let (hash, size) = (e.hash, e.cipher_size);
            let policy = MirrorPolicy {
                max_file_size: policy.max_file_size,
                max_total: policy.max_total,
            };
            let providers = providers.clone();
            self.spawn_task(async move {
                let node = engine.node();
                let result = engine
                    .inner
                    .files
                    .mirror(node.endpoint(), &providers, hash, size, policy, |_, _| {})
                    .await;
                let mut guard = engine.write();
                guard.attach.mirroring.remove(&id);
                match result {
                    Ok(()) => {
                        guard.attach.mirrored.insert(id, size);
                        if let Err(e) = guard.attach.save(&guard.paths) {
                            warn!(error = %e, "could not save mirror state");
                        }
                    }
                    Err(e) => debug!(error = %e, "not mirroring a file"),
                }
            });
        }
    }
}

/// The pauses between a picture's fetches. After the last it is tried again only when its message is shown, its
/// sender comes online, or the maintenance pass comes round.
const PICTURE_RETRIES: [std::time::Duration; 4] = [
    std::time::Duration::from_secs(1),
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(4),
    std::time::Duration::from_secs(8),
];
/// The shortest time between two later tries of one missed picture.
const MISSED_AGAIN_MS: u64 = 15_000;

/// Which kind of picture a fetch is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PictureKind {
    Thumbnail,
    Preview,
}

/// A picture whose fetches all failed: where it is named, and when it was last tried.
#[derive(Clone, Debug)]
pub(crate) struct MissedPicture {
    community: Option<dissent_identity::CommunityId>,
    message: String,
    kind: PictureKind,
    at_ms: u64,
}

impl Engine {
    /// Claims the fetch of picture `id`, unless it is on this device or being fetched. Two fetches of one picture never
    /// run at once.
    fn claim_picture(&self, id: &str) -> bool {
        let mut guard = self.write();
        let w = &mut *guard;
        !thumb_path(&w.paths, id).is_file() && w.thumb_fetching.insert(id.to_string())
    }

    /// Fetches a picture, trying again after each of `PICTURE_RETRIES`. The claim is held across the pauses.
    pub(crate) fn spawn_picture_fetch(&self, community: Option<dissent_identity::CommunityId>, message: String, id: String, kind: PictureKind) {
        let engine = self.clone();
        self.spawn_task(async move {
            let mut pauses = PICTURE_RETRIES.iter();
            let outcome = loop {
                let result = match kind {
                    PictureKind::Thumbnail => engine.download_thumbnail(community, &message, &id).await,
                    PictureKind::Preview => engine.download_embed_image(community, &message, &id).await,
                };
                match (result, pauses.next()) {
                    (Ok(()), _) => break Ok(()),
                    (Err(e), Some(pause)) => {
                        debug!(error = %e, ?kind, "could not fetch a picture yet");
                        tokio::time::sleep(*pause).await;
                    }
                    (Err(e), None) => break Err(e),
                }
            };
            {
                let mut w = engine.write();
                w.thumb_fetching.remove(&id);
                match &outcome {
                    Ok(()) => {
                        w.thumb_missed.remove(&id);
                    }
                    Err(_) => {
                        w.thumb_missed.insert(id.clone(), MissedPicture { community, message: message.clone(), kind, at_ms: now_ms() });
                    }
                }
            }
            match outcome {
                Ok(()) => engine.emit(EngineEvent::AttachmentChanged { message_id: message, attachment_id: id }),
                Err(e) => debug!(error = %e, ?kind, "gave up on a picture for now"),
            }
        });
    }

    /// Tries again the pictures whose fetches all failed, at most once per `MISSED_AGAIN_MS` each. Called when messages
    /// are shown, when someone comes online, and from the maintenance pass.
    pub(crate) fn retry_missed_pictures(&self) {
        let now = now_ms();
        let due: Vec<(String, MissedPicture)> = {
            let w = self.read();
            if w.thumb_missed.is_empty() {
                return;
            }
            w.thumb_missed.iter().filter(|(_, m)| now.saturating_sub(m.at_ms) >= MISSED_AGAIN_MS).map(|(id, m)| (id.clone(), m.clone())).collect()
        };
        for (id, missed) in due {
            if self.claim_picture(&id) {
                if let Some(m) = self.write().thumb_missed.get_mut(&id) {
                    m.at_ms = now;
                }
                self.spawn_picture_fetch(missed.community, missed.message, id, missed.kind);
            } else {
                // On this device by now, or being fetched.
                self.write().thumb_missed.remove(&id);
            }
        }
    }

    /// Fetches the thumbnails of a message's images, for those small enough to fetch on arrival.
    fn auto_fetch_thumbnails(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: String,
        plain: &str,
    ) {
        let (_, files) = unpack(plain);
        for t in thumbs_of(plain).into_iter().filter(|t| t.file.size <= THUMB_AUTO_BYTES) {
            let Some(a) = files.iter().find(|a| a.file.hash == t.of) else {
                continue;
            };
            let id = attachment_id(&a.file);
            // A fetch tells the seeders nothing: a hint from each fetching member would tell them who fetched what, and
            // when. Only the sender hints (see `media_blobs`).
            if self.claim_picture(&id) {
                self.spawn_picture_fetch(community, message.clone(), id, PictureKind::Thumbnail);
            }
        }
    }

    /// Fetches the pictures of a message's link previews, for those small enough to fetch on arrival.
    fn auto_fetch_embed_images(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: String,
        plain: &str,
    ) {
        for picture in embed_extras_of(plain).into_iter().filter_map(|e| e.image) {
            let id = attachment_id(&picture.file);
            if self.claim_picture(&id) {
                self.spawn_picture_fetch(community, message.clone(), id, PictureKind::Preview);
            }
        }
    }

    /// Downloads and decrypts a link preview's picture into the thumbnails folder.
    async fn download_embed_image(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: &str,
        picture: &str,
    ) -> Result<()> {
        let (file, roots) = self.locate_embed_image(community, message, picture)?;
        self.download_picture(file, roots, picture, is_preview_image).await
    }

    /// Downloads and decrypts a thumbnail into the thumbnails folder, under the attachment's id.
    async fn download_thumbnail(
        &self,
        community: Option<dissent_identity::CommunityId>,
        message: &str,
        attachment: &str,
    ) -> Result<()> {
        let (file, roots) = self.locate_thumb(community, message, attachment)?;
        self.download_picture(file, roots, attachment, is_thumbnail).await
    }

    /// Downloads a picture blob and keeps it under `id` only if `valid` accepts what it decrypts to.
    async fn download_picture(
        &self,
        file: FileRef,
        roots: Vec<RootId>,
        id: &str,
        valid: fn(&[u8]) -> bool,
    ) -> Result<()> {
        let from: Vec<_> = self
            .providers_for(&roots)
            .into_iter()
            .filter_map(|p| p.to_iroh().ok())
            .collect();
        let node = self.node();
        let paths = self.paths();
        let target = thumb_path(&paths, id);
        // Decrypted in memory and kept sealed, so the picture is never plaintext on disk.
        let data = self
            .inner
            .files
            .fetch_bytes(node.endpoint(), &from, &file, file.size)
            .await
            .map_err(files_err)?;
        // The sender chose these bytes. Keep them only if they are a picture this device could make.
        if !valid(&data) {
            return Err(CoreError::Invalid("the blob is not a picture this device accepts".into()));
        }
        paths.write_bytes(&target, &data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(hash: u8, cipher_size: u64) -> Attached {
        Attached {
            file: FileRef {
                hash: [hash; 32],
                size: cipher_size.saturating_sub(16),
                cipher_size,
                name: "a.txt".into(),
                mime: "text/plain".into(),
                key: [9; 32],
                nonce_prefix: [1; 8],
            },
            from: RootId([7; 32]),
            seed: true,
        }
    }

    #[tokio::test]
    async fn the_default_download_folder_is_in_place_when_the_engine_starts() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dissent-core-default-dir-{}-{nanos}", std::process::id()));
        let os = dir.join("OS-Downloads");
        let identity = dissent_identity::Identity::create(now_ms());
        let net = dissent_net::NodeConfig {
            relay: dissent_net::RelayChoice::Disabled,
            loopback_only: true,
            ..dissent_net::NodeConfig::default()
        };
        let (engine, _events) = Engine::start_with_options(
            identity,
            dir.clone(),
            net,
            crate::test_support::vault_for(&dir),
            crate::Timings::default(),
            Some(os.clone()),
        )
        .await
        .expect("engine starts");
        let settings = engine.transfer_settings();
        assert_eq!(settings.download_dir, os.to_string_lossy());
        assert!(settings.download_dir_is_default);
        engine.shutdown().await.expect("engine stops");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picked_folder_wins_over_the_os_folder_and_the_os_folder_over_the_profile() {
        let profile = Path::new("/profile/downloads");
        let os = Path::new("/home/ada/Downloads");
        let picked = Path::new("/mnt/shared");
        assert_eq!(resolve_download_dir(Some(picked), Some(os), profile), picked, "a picked folder wins");
        let gone = std::env::temp_dir().join(format!("dissent-no-such-folder-{}", std::process::id()));
        assert!(download_dir_problem(&gone, false).is_some_and(|p| p.contains("no longer exists")));
        assert!(check_writable_dir(&gone).is_err());
        let here = std::env::temp_dir().join(format!("dissent-a-folder-{}", std::process::id()));
        std::fs::create_dir_all(&here).unwrap();
        assert_eq!(download_dir_problem(&here, false), None);
        assert_eq!(std::fs::read_dir(&here).unwrap().count(), 0, "reading the settings writes nothing there");
        assert!(download_dir_problem(&here, true).is_some_and(|p| p.contains("cannot save")), "a failed save's write test counts");
        let mut marked = std::fs::metadata(&here).unwrap().permissions();
        marked.set_readonly(true);
        std::fs::set_permissions(&here, marked.clone()).unwrap();
        assert!(download_dir_problem(&here, false).is_some_and(|p| p.contains("cannot save")), "marked read-only");
        #[allow(clippy::permissions_set_readonly_false)]
        marked.set_readonly(false);
        std::fs::set_permissions(&here, marked).unwrap();
        let file = here.join("a-file");
        std::fs::write(&file, b"x").unwrap();
        assert!(download_dir_problem(&file, false).is_some_and(|p| p.contains("cannot save")), "a file is not a folder");
        let _ = std::fs::remove_dir_all(&here);
        assert_eq!(resolve_download_dir(None, Some(os), profile), os, "reset to the default gives the OS folder");
        assert_eq!(resolve_download_dir(None, None, profile), profile, "no OS folder gives the profile folder");
    }

    #[test]
    fn manifest_round_trips_in_front_of_the_ciphertext() {
        let files = vec![file(1, 100), file(2, 200)];
        let manifest = manifest_of(&pack("text", &files).unwrap());
        let wrapped = wrap_manifest(&manifest, b"mls bytes".to_vec()).unwrap();
        let (got, rest) = split_manifest(&wrapped);
        assert_eq!(got, manifest);
        assert_eq!(rest, b"mls bytes");
    }

    /// How a release from before the commitment split a payload: the manifest block by its length, then
    /// `postcard::from_bytes` of the manifest alone.
    fn split_as_released(payload: &[u8]) -> (Vec<ManifestEntry>, &[u8]) {
        let rest = payload.strip_prefix(MANIFEST_MAGIC).expect("a header");
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        (postcard::from_bytes(&rest[4..4 + len]).expect("the manifest decodes"), &rest[4 + len..])
    }

    #[test]
    fn a_commitment_rides_in_the_header_and_an_older_reader_skips_it() {
        let commitment = Some(crate::text_commit::TextCommitment([5; 32]));
        for manifest in [Vec::new(), manifest_of(&pack("text", &[file(1, 100)]).unwrap())] {
            let header = SealedHeader { manifest: manifest.clone(), commitment };
            let wrapped = wrap_header(&header, b"mls bytes".to_vec()).unwrap();
            assert_eq!(split_header(&wrapped), (header, b"mls bytes".as_slice()));
            assert_eq!(split_as_released(&wrapped), (manifest, b"mls bytes".as_slice()), "the older split finds the ciphertext");
        }
    }

    #[test]
    fn a_payload_without_files_is_unchanged() {
        let wrapped = wrap_manifest(&[], b"mls bytes".to_vec()).unwrap();
        assert_eq!(wrapped, b"mls bytes");
        let (got, rest) = split_manifest(&wrapped);
        assert!(got.is_empty());
        assert_eq!(rest, b"mls bytes");
    }

    #[test]
    fn a_truncated_manifest_is_treated_as_absent() {
        let manifest = manifest_of(&pack("t", &[file(1, 100)]).unwrap());
        let wrapped = wrap_manifest(&manifest, b"x".to_vec()).unwrap();
        let (got, rest) = split_manifest(&wrapped[..wrapped.len() - 3]);
        assert!(got.is_empty());
        assert_eq!(rest.len(), wrapped.len() - 3);
    }

    #[test]
    fn the_manifest_matches_the_sealed_files() {
        let files = vec![file(1, 100), file(2, 200)];
        let manifest = manifest_of(&pack("t", &files).unwrap());
        assert!(manifest_matches(&manifest, &files));
    }

    #[test]
    fn a_sender_cannot_advertise_a_different_blob() {
        // The manifest names blob A, but the sealed text carries blob B.
        let sealed = vec![file(0xB, 100)];
        let advertised = manifest_of(&pack("t", &[file(0xA, 100)]).unwrap());
        assert!(!manifest_matches(&advertised, &sealed), "a different hash is refused");
    }

    #[test]
    fn a_sender_cannot_understate_the_size_or_the_seed_flag() {
        let sealed = vec![file(1, 100)];
        let mut smaller = manifest_of(&pack("t", &sealed).unwrap());
        smaller[0].cipher_size = 50;
        assert!(!manifest_matches(&smaller, &sealed), "a different size is refused");
        let mut flipped = manifest_of(&pack("t", &sealed).unwrap());
        flipped[0].seed = false;
        assert!(!manifest_matches(&flipped, &sealed), "a different seed flag is refused");
    }

    #[test]
    fn a_sender_cannot_add_or_drop_entries() {
        let sealed = vec![file(1, 100), file(2, 200)];
        let one = manifest_of(&pack("t", &[file(1, 100)]).unwrap());
        assert!(!manifest_matches(&one, &sealed), "a missing entry is refused");
        let mut extra = manifest_of(&pack("t", &sealed).unwrap());
        extra.push(extra[0].clone());
        assert!(!manifest_matches(&extra, &sealed), "an extra entry is refused");
        let reordered = vec![
            manifest_of(&pack("t", &[file(2, 200)]).unwrap())[0].clone(),
            manifest_of(&pack("t", &[file(1, 100)]).unwrap())[0].clone(),
        ];
        assert!(!manifest_matches(&reordered, &sealed), "a reordered manifest is refused");
    }
}

/// Transfer settings, as the UI shows them.
#[derive(Clone, Debug, serde::Serialize)]
pub struct TransferSettings {
    /// Files at or under this many bytes download on arrival. `None` means always ask.
    pub auto_accept_bytes: Option<u64>,
    /// Where finished downloads are written.
    pub download_dir: String,
    /// True until the user picks a folder. Then the reset to the default is offered.
    pub download_dir_is_default: bool,
    /// Why downloads may not reach that folder now, for the person to act on.
    #[serde(default)]
    pub download_dir_problem: Option<String>,
}

/// What the encrypted file store holds on this device.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct StoreStats {
    /// Ciphertext bytes this device keeps pinned.
    pub used_bytes: u64,
    /// Files this device keeps pinned.
    pub files: u64,
    /// The most ciphertext the mirror policy allows in total. `0` when this device does not mirror.
    pub budget_bytes: u64,
    /// Ciphertext of the files this device shared. Taken from its upload records.
    pub shared_bytes: u64,
    /// Ciphertext of the downloads that finished.
    pub downloaded_bytes: u64,
    /// Ciphertext held so far for downloads still in progress.
    pub partial_bytes: u64,
    /// Bytes of the thumbnails this device keeps for pictures in messages. They are plaintext JPEGs.
    pub thumbnail_bytes: u64,
}

/// The size of the files in a thumbnails folder. A missing folder counts as empty.
fn thumbnail_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

/// Attachment ids that a message still shows: those in messages that are not deleted, in
/// conversations that are not left.
fn live_attachment_ids(w: &World) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut add = |text: &str| {
        for a in unpack(text).1 {
            ids.insert(attachment_id(&a.file));
        }
        for picture in embed_extras_of(text).into_iter().filter_map(|e| e.image) {
            ids.insert(attachment_id(&picture.file));
        }
    };
    for c in w.communities.values() {
        let deleted: BTreeSet<dissent_events::EventId> = c
            .state()
            .messages
            .values()
            .flatten()
            .filter(|m| m.deleted)
            .map(|m| m.id)
            .collect();
        for (id, (_, text)) in &c.content {
            if !deleted.contains(id) {
                add(text);
            }
        }
    }
    for (conv, msgs) in &w.conv_msgs {
        if w.conv_book.convs.get(conv).is_some_and(|meta| meta.left) {
            continue;
        }
        let acts = w.conv_acts.get(conv).map_or(&[][..], Vec::as_slice);
        let deleted = crate::conv_actions::deleted_messages(acts, msgs);
        for m in msgs.iter().filter(|m| !deleted.contains(&m.id)) {
            add(&m.text);
        }
    }
    ids
}

impl Engine {
    /// Deletes the thumbnails of attachments that no live message shows any more, such as the
    /// thumbnails of deleted messages and of left conversations. Runs at start and after a local
    /// delete or leave. Other devices' deletions are picked up at the next start.
    pub(crate) fn prune_thumbnails(&self) {
        let (dir, live) = {
            let w = self.read();
            (w.paths.thumbnails_dir(), live_attachment_ids(&w))
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".jpg").unwrap_or(&name);
            if live.contains(id) {
                continue;
            }
            let path = entry.path();
            let removed = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if let Err(e) = removed {
                debug!(error = %e, "could not remove a stale thumbnail");
            }
        }
    }
}
impl Engine {
    pub fn transfer_settings(&self) -> TransferSettings {
        let (auto_accept_bytes, dir, download_dir_is_default, unwritable) = {
            let w = self.read();
            let dir = resolve_download_dir(w.attach.download_dir.as_deref(), w.attach.default_download_dir.as_deref(), &w.paths.downloads());
            let unwritable = w.attach.unwritable_dir.as_deref() == Some(dir.as_path());
            (w.attach.auto_accept_bytes, dir, w.attach.download_dir.is_none(), unwritable)
        };
        TransferSettings {
            auto_accept_bytes,
            download_dir_problem: download_dir_problem(&dir, unwritable),
            download_dir: dir.to_string_lossy().into_owned(),
            download_dir_is_default,
        }
    }

    /// Sets the auto-download limit. `None` asks every time.
    pub fn set_transfer_settings(&self, auto_accept_bytes: Option<u64>) -> Result<TransferSettings> {
        {
            let mut guard = self.write();
            guard.attach.auto_accept_bytes = auto_accept_bytes;
            guard.attach.save(&guard.paths)?;
        }
        Ok(self.transfer_settings())
    }

    /// Usage of the encrypted file store.
    pub async fn store_stats(&self) -> Result<StoreStats> {
        let (used_bytes, files) = self.inner.files.pinned_stats().await.map_err(files_err)?;
        let budget_bytes = self.read().attach.mirror.map_or(0, |(_, total)| total);
        let (shared_bytes, downloaded_bytes, partial_bytes) = {
            let w = self.read();
            let mut shared = 0u64;
            let mut done = 0u64;
            let mut partial = 0u64;
            for t in w.attach.transfers.values() {
                let size = t.file.cipher_size;
                match (t.direction.as_str(), t.state.as_str()) {
                    ("upload", _) => shared += size,
                    ("download", "done") => done += size,
                    ("download", _) => {
                        partial += (t.progress.clamp(0.0, 1.0) * size as f64) as u64;
                    }
                    _ => {}
                }
            }
            (shared, done, partial)
        };
        Ok(StoreStats {
            used_bytes,
            files,
            budget_bytes,
            shared_bytes,
            downloaded_bytes,
            partial_bytes,
            thumbnail_bytes: thumbnail_bytes(&self.read().paths.thumbnails_dir()),
        })
    }

    /// Starts downloads for the files in a message that arrived, when they are within the
    /// auto-download limit. `message` is the id `download_attachment` takes.
    pub(crate) fn auto_download(&self, community: Option<dissent_identity::CommunityId>, message: String, plain: &str) {
        self.auto_fetch_thumbnails(community, message.clone(), plain);
        self.auto_fetch_embed_images(community, message.clone(), plain);
        let limit = {
            let w = self.read();
            let Some(auto) = w.attach.auto_accept_bytes else { return };
            let server = community.and_then(|c| w.communities.get(&c)).map(|c| c.state().max_file_size());
            crate::limits::auto_fetch_limit(&w.size_limits, server, auto)
        };
        let (_, files) = unpack(plain);
        // A file that says it can run code always waits for a click, whatever its size.
        let wanted = files.into_iter().filter(|a| a.file.size <= limit && dissent_files::danger_of_name(&a.file.safe_name(), &a.file.mime).is_none());
        for a in wanted {
            let id = attachment_id(&a.file);
            {
                let w = self.read();
                if w.attach.downloads.contains_key(&id) || w.attach.transfers.contains_key(&id) {
                    continue;
                }
            }
            let engine = Engine {
                inner: self.inner.clone(),
            };
            let message = message.clone();
            self.spawn_task(async move {
                if let Err(e) = engine.download_attachment(community, message, id).await {
                    debug!(error = %e, "could not start an automatic download");
                }
            });
        }
    }
}

impl Engine {
    /// The folder finished downloads are written to.
    pub(crate) fn download_dir(&self) -> PathBuf {
        let w = self.read();
        resolve_download_dir(w.attach.download_dir.as_deref(), w.attach.default_download_dir.as_deref(), &w.paths.downloads())
    }

    /// Every file this device saved from a download, in any folder it has used, and every file it shared, where it
    /// was shared from. The app shows, opens and reveals only these.
    pub fn saved_files(&self) -> Vec<PathBuf> {
        let w = self.read();
        let shared = w
            .attach
            .transfers
            .values()
            .filter(|t| t.direction == "upload")
            .filter_map(|t| t.local_path.clone());
        w.attach.downloads.values().cloned().chain(shared).collect()
    }

    /// Whether photos and videos keep their location and camera details when sent. Off (they are removed) unless the
    /// app turns it on; the app keeps the choice and sets it on every start.
    pub fn set_keep_photo_metadata(&self, keep: bool) {
        self.write().attach.keep_photo_metadata = keep;
    }

    /// Sets the folder finished downloads are written to, or resets it to the default with `None`.
    /// The folder must already exist and accept new files.
    pub fn set_download_dir(&self, dir: Option<PathBuf>) -> Result<TransferSettings> {
        if let Some(dir) = &dir {
            check_writable_dir(dir)?;
        }
        {
            let mut guard = self.write();
            guard.attach.download_dir = dir;
            guard.attach.unwritable_dir = None;
            guard.attach.save(&guard.paths)?;
        }
        Ok(self.transfer_settings())
    }
}

/// The folder finished downloads go to: a folder the user picked, else the OS Downloads folder, else the profile's
/// own downloads folder.
pub(crate) fn resolve_download_dir(picked: Option<&Path>, os_default: Option<&Path>, profile: &Path) -> PathBuf {
    picked.or(os_default).unwrap_or(profile).to_path_buf()
}

/// What stands between `dir` and the next download. This is read whenever settings are, and the folder may be synced or
/// watched, so it writes nothing: `known_unwritable` is what a write test found when a save failed. A missing folder is made
/// again when a download starts, if it can be.
fn download_dir_problem(dir: &Path, known_unwritable: bool) -> Option<String> {
    let Ok(meta) = std::fs::metadata(dir) else {
        return Some("This folder no longer exists. Dissent will try to make it again for the next download, or you can choose another.".into());
    };
    (known_unwritable || !meta.is_dir() || meta.permissions().readonly())
        .then(|| "Dissent cannot save to this folder, so downloads will fail until you choose another.".into())
}

/// Fails unless `dir` is an existing directory that this process can write a file into.
fn check_writable_dir(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        return Err(CoreError::Invalid(format!("{} is not an existing folder. Choose another.", dir.display())));
    }
    let probe = dir.join(".dissent-write-check");
    std::fs::write(&probe, b"ok").map_err(|e| {
        CoreError::Invalid(format!("Dissent cannot save to {}, so it was not changed. Choose another folder. ({e})", dir.display()))
    })?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// Tests of the payload format. The v1 bytes are what the release before thumbnails wrote, and
/// they must keep opening and keep being written unchanged.
#[cfg(test)]
mod wire_tests {
    use super::*;

    /// `pack("hello there", [a.txt])` from the release before thumbnails, as the sealed text.
    const V1: &str = "\u{1e}dissent-attachments/v1\u{1e}C2hlbGxvIHRoZXJlAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBVGQFYS50eHQKdGV4dC9wbGFpbgkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJAQEBAQEBAQEHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwEA";

    fn a_file() -> Attached {
        Attached {
            file: FileRef {
                hash: [1; 32],
                size: 84,
                cipher_size: 100,
                name: "a.txt".into(),
                mime: "text/plain".into(),
                key: [9; 32],
                nonce_prefix: [1; 8],
            },
            from: RootId([7; 32]),
            seed: true,
        }
    }

    fn a_thumb() -> Thumb {
        Thumb {
            of: [1; 32],
            file: FileRef {
                hash: [2; 32],
                size: 40,
                cipher_size: 56,
                name: "thumbnail.jpg".into(),
                mime: "image/jpeg".into(),
                key: [3; 32],
                nonce_prefix: [4; 8],
            },
            width: 320,
            height: 160,
        }
    }

    #[test]
    fn a_payload_from_the_release_before_thumbnails_still_opens() {
        let (text, files) = unpack(V1);
        assert_eq!(text, "hello there");
        assert_eq!(files, vec![a_file()]);
        assert!(thumbs_of(V1).is_empty());
    }

    #[test]
    fn a_message_without_thumbnails_is_written_as_before() {
        assert_eq!(pack("hello there", &[a_file()]).unwrap(), V1);
        assert_eq!(pack_full("hello there", &[a_file()], &[], &[]).unwrap(), V1);
    }

    #[test]
    fn thumbnails_round_trip_with_their_files() {
        let sealed = pack_full("look", &[a_file()], &[], &[a_thumb()]).unwrap();
        assert_eq!(unpack(&sealed), ("look".to_string(), vec![a_file()]));
        assert_eq!(thumbs_of(&sealed), vec![a_thumb()]);
    }

    #[test]
    fn seeders_are_told_a_thumbnail_only_when_its_file_may_be_seeded() {
        let seeded = pack_full("look", &[a_file()], &[], &[a_thumb()]).unwrap();
        assert_eq!(media_blobs(&seeded), vec![([2; 32], 56)]);
        let kept_off = Attached { seed: false, ..a_file() };
        let unseeded = pack_full("look", &[kept_off], &[], &[a_thumb()]).unwrap();
        assert!(media_blobs(&unseeded).is_empty(), "a file kept off the seeders keeps its thumbnail off them");
    }

    #[test]
    fn a_reader_of_the_old_format_ignores_the_thumbnail_trailer() {
        // The old reader decodes `Packed` and stops. The bytes after it are not an error.
        let sealed = pack_full("look", &[a_file()], &[], &[a_thumb()]).unwrap();
        let bytes = data_encoding::BASE64URL_NOPAD
            .decode(sealed.strip_prefix(MARK).unwrap().as_bytes())
            .unwrap();
        let old: Packed = postcard::from_bytes(&bytes).expect("the old reader opens the payload");
        assert_eq!(old.text, "look");
        assert_eq!(old.files, vec![a_file()]);
    }

    #[test]
    fn a_sender_cannot_make_us_fetch_a_large_or_odd_thumbnail() {
        // Each of these is a thumbnail a sender could write. None is trusted, and the message still opens.
        let mut big = a_thumb();
        big.file.size = 70_000;
        big.file.cipher_size = dissent_files::cipher_len(70_000);
        let mut wide = a_thumb();
        wide.width = 4_000;
        let mut no_size = a_thumb();
        no_size.height = 0;
        let mut mismatched = a_thumb();
        mismatched.file.cipher_size += 1;
        for bad in [big, wide, no_size, mismatched] {
            let sealed = pack_full("look", &[a_file()], &[], &[bad]).unwrap();
            assert!(thumbs_of(&sealed).is_empty());
            assert_eq!(unpack(&sealed), ("look".to_string(), vec![a_file()]));
        }
    }

    #[test]
    fn a_damaged_trailer_leaves_the_text_and_files_readable() {
        let sealed = pack_full("look", &[a_file()], &[], &[a_thumb()]).unwrap();
        let mut bytes = data_encoding::BASE64URL_NOPAD
            .decode(sealed.strip_prefix(MARK).unwrap().as_bytes())
            .unwrap();
        let (_, rest) = postcard::take_from_bytes::<Packed>(&bytes).unwrap();
        let start = bytes.len() - rest.len();
        bytes.truncate(start + 3);
        let damaged = format!("{MARK}{}", data_encoding::BASE64URL_NOPAD.encode(&bytes));
        assert_eq!(unpack(&damaged), ("look".to_string(), vec![a_file()]));
        assert!(thumbs_of(&damaged).is_empty());
    }

    /// A payload whose trailer holds the given extensions after `Packed`, as a newer sender writes it.
    fn sealed_with(exts: &[(u8, Vec<u8>)]) -> String {
        let mut bytes = postcard::to_allocvec(&Packed {
            text: "look".into(),
            files: vec![a_file()],
            embeds: Vec::new(),
        })
        .unwrap();
        bytes.extend_from_slice(&postcard::to_allocvec(&Trailer { exts: exts.to_vec() }).unwrap());
        format!("{MARK}{}", data_encoding::BASE64URL_NOPAD.encode(&bytes))
    }

    #[test]
    fn a_trailer_tag_this_reader_does_not_know_is_skipped() {
        // A tag from a newer sender (here `mentions`) is skipped, and the thumbnails after it still arrive.
        let thumbs = postcard::to_allocvec(&vec![a_thumb()]).unwrap();
        let sealed = sealed_with(&[(200, vec![0xff; 5]), (EXT_THUMBS, thumbs)]);
        assert_eq!(unpack(&sealed), ("look".to_string(), vec![a_file()]));
        assert_eq!(thumbs_of(&sealed), vec![a_thumb()]);
    }

    #[test]
    fn mentions_travel_in_the_trailer_and_the_text_stays_plain() {
        let bob = [7u8; 32];
        let sealed = pack_all("hi @bob", &[], &[], &[], Some(&Mentions { users: vec![bob], everyone: false })).unwrap();
        assert_eq!(text_of(&sealed), "hi @bob");
        assert_eq!(mentions_of(&sealed), Mentions { users: vec![bob], everyone: false });
    }

    #[test]
    fn a_message_without_mentions_packs_the_same_bytes_as_before() {
        let plain = pack_all("hello", &[], &[], &[], Some(&Mentions::default())).unwrap();
        assert_eq!(plain, pack_full("hello", &[], &[], &[]).unwrap());
        assert!(mentions_of(&plain).is_empty());
    }

    #[test]
    fn a_mentions_body_that_does_not_decode_is_ignored_and_thumbnails_still_arrive() {
        let thumbs = postcard::to_allocvec(&vec![a_thumb()]).unwrap();
        let sealed = sealed_with(&[(EXT_MENTIONS, vec![0xff, 0xff]), (EXT_THUMBS, thumbs)]);
        assert!(mentions_of(&sealed).is_empty());
        assert_eq!(thumbs_of(&sealed), vec![a_thumb()]);
    }

    #[test]
    fn a_message_before_mentions_existed_has_none() {
        assert!(mentions_of(&sealed_with(&[(EXT_THUMBS, postcard::to_allocvec(&vec![a_thumb()]).unwrap())])).is_empty());
        assert!(mentions_of("plain text").is_empty());
    }

    #[test]
    fn a_trailer_with_only_unknown_tags_gives_no_thumbnails() {
        let sealed = sealed_with(&[(200, vec![1, 2, 3])]);
        assert_eq!(unpack(&sealed), ("look".to_string(), vec![a_file()]));
        assert!(thumbs_of(&sealed).is_empty());
    }

    #[test]
    fn a_thumbs_body_that_does_not_decode_is_skipped_alone() {
        let sealed = sealed_with(&[
            (EXT_THUMBS, vec![0xff, 0xff]),
            (EXT_THUMBS, postcard::to_allocvec(&vec![a_thumb()]).unwrap()),
        ]);
        assert_eq!(thumbs_of(&sealed), vec![a_thumb()]);
    }
}

#[cfg(test)]
mod source_view_tests {
    use super::*;
    use dissent_files::PIECE_BYTES;
    use dissent_identity::DeviceKey;

    fn provider() -> PeerAddr {
        PeerAddr {
            id: DeviceKey::generate().id(),
            relay: None,
            direct: Vec::new(),
        }
    }

    fn live(providers: Vec<PeerAddr>, counts: Vec<(u64, u64)>, cipher: u64) -> LiveSources {
        LiveSources {
            metered: None,
            providers,
            counts: counts
                .into_iter()
                .enumerate()
                .map(|(index, (bytes, pieces))| SourceCount {
                    index,
                    bytes,
                    pieces,
                    busy: false,
                })
                .collect(),
            cipher,
        }
    }

    #[test]
    fn source_views_keep_the_order_providers_were_tried_in() {
        let (a, b) = (provider(), provider());
        let live = live(vec![a.clone(), b.clone()], vec![(100, 1), (300, 4)], 1024);
        let views = source_views(&live, "waiting", |p| format!("name-{}", p.id.suffix()));
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].device, a.id.to_string());
        assert_eq!((views[0].bytes, views[0].verified_pieces), (100, 1));
        assert_eq!(views[1].device, b.id.to_string());
        assert_eq!((views[1].bytes, views[1].verified_pieces), (300, 4));
        assert!(views.iter().all(|v| v.state == "waiting"));
    }

    #[test]
    fn pieces_total_comes_from_the_ciphertext_size() {
        let cipher = 2 * PIECE_BYTES + 1;
        let live = live(
            vec![provider(), provider()],
            vec![(PIECE_BYTES, 1), (PIECE_BYTES + 1, 2)],
            cipher,
        );
        assert_eq!(
            piece_counts(&live),
            PieceCounts {
                total: 3,
                verified: 3
            }
        );
    }

    #[test]
    fn only_providers_that_delivered_bytes_are_listed_with_a_rate() {
        let sources = vec![
            SourceView {
                device: "a".into(),
                name: "Ada".into(),
                state: "waiting".into(),
                bytes: 2_000,
                verified_pieces: 1,
            },
            SourceView {
                device: "b".into(),
                name: "Bo".into(),
                state: "waiting".into(),
                bytes: 0,
                verified_pieces: 0,
            },
        ];
        let listed = file_sources(&sources, 4_000);
        assert_eq!(
            listed,
            vec![FileSourceView {
                display_name: "Ada".into(),
                route: "direct".into(),
                rate_bps: 500
            }]
        );
    }

    #[test]
    fn a_zero_elapsed_time_gives_a_zero_rate() {
        let sources = vec![SourceView {
            device: "a".into(),
            name: "Ada".into(),
            state: "done".into(),
            bytes: 9,
            verified_pieces: 0,
        }];
        assert_eq!(file_sources(&sources, 0)[0].rate_bps, 0);
    }
}

#[cfg(test)]
mod preview_extra_tests {
    use super::*;

    fn a_preview() -> crate::previews::Embed {
        crate::previews::Embed {
            url: "https://a.example/x".into(),
            site: "a.example".into(),
            title: "Title".into(),
            description: None,
        }
    }

    fn a_picture(cipher_size: u64) -> EmbedImage {
        EmbedImage {
            file: FileRef {
                hash: [4; 32],
                size: cipher_size.saturating_sub(16),
                cipher_size,
                name: "preview.jpg".into(),
                mime: "image/jpeg".into(),
                key: [9; 32],
                nonce_prefix: [1; 8],
            },
            width: 640,
            height: 320,
        }
    }

    #[test]
    fn a_preview_picture_and_theme_round_trip_by_position() {
        let extras = vec![EmbedExtra { index: 0, image: Some(a_picture(1000)), theme: Some([1, 2, 3]) }];
        let sealed = pack_all_with("look", &[], &[a_preview()], &[], None, &extras).unwrap();
        assert_eq!(embed_extras_of(&sealed), extras);
        assert_eq!(embeds_of(&sealed), vec![a_preview()]);
    }

    #[test]
    fn an_entry_for_no_preview_or_an_oversized_picture_is_dropped() {
        let no_preview = vec![EmbedExtra { index: 4, image: Some(a_picture(1000)), theme: None }];
        let sealed = pack_all_with("look", &[], &[a_preview()], &[], None, &no_preview).unwrap();
        assert!(embed_extras_of(&sealed).is_empty());

        let big = EmbedExtra { index: 0, image: Some(a_picture(PREVIEW_IMAGE_MAX_BYTES as u64 + 1)), theme: None };
        let sealed = pack_all_with("look", &[], &[a_preview()], &[], None, &[big]).unwrap();
        assert!(embed_extras_of(&sealed).is_empty(), "a picture over the auto-fetch cap is not kept");
    }

    #[test]
    fn an_unknown_extension_beside_the_preview_pictures_is_skipped() {
        let body = postcard::to_allocvec(&vec![EmbedExtra { index: 0, image: Some(a_picture(1000)), theme: None }]).unwrap();
        let mut bytes = postcard::to_allocvec(&Packed {
            text: "look".into(),
            files: Vec::new(),
            embeds: vec![a_preview()],
        })
        .unwrap();
        bytes.extend_from_slice(
            &postcard::to_allocvec(&Trailer { exts: vec![(200, vec![0xff; 4]), (EXT_EMBEDS, body)] }).unwrap(),
        );
        let sealed = format!("{MARK}{}", data_encoding::BASE64URL_NOPAD.encode(&bytes));
        assert_eq!(embed_extras_of(&sealed).len(), 1);
        assert_eq!(text_of(&sealed), "look");
    }
}
