//! Screenshots of the chat pane on made-up conversations, for comparing with the shipped design by eye. No engine: the
//! pane is rendered alone at the size the shipped app gives it at 1600x900 (978x870, between the sidebar and the member
//! list). PNGs go to `target/ui-shots/chat/` (written at 2x with `-wgpu` appended). Run with
//! `cargo test -p dissent-desktop-iced --lib chat::shots -- --ignored`.

use std::path::PathBuf;
use std::sync::Arc;

use dissent_core::{AttachmentView, MentionView, ReactionView, ReplyPreview};

use super::item::{Item, Preview};
use super::target::Target;
use super::timeline::Timeline;
use super::{PlaceInfo, State};
use crate::store::query::Query;
use crate::ui::Kit;

const W: f32 = 978.0;
const H: f32 = 870.0;
pub(super) const ME: &str = "sami0000000000000000000000000000000000000000000000000";
pub(super) const MAYA: &str = "maya0000000000000000000000000000000000000000000000000";
pub(super) const JONAS: &str = "jonas000000000000000000000000000000000000000000000000";
pub(super) const OMAR: &str = "omar0000000000000000000000000000000000000000000000000";

pub(super) fn out(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots/chat");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.png"))
}

fn handle() -> iced::task::Handle {
    iced::Task::<()>::none().abortable().1
}

/// Today at `h:m` local time, in ms.
pub(super) fn today(h: u32, m: u32) -> u64 {
    let at = chrono::Local::now().date_naive().and_hms_opt(h, m, 0).expect("a time");
    at.and_local_timezone(chrono::Local).earliest().expect("a local time").timestamp_millis() as u64
}

pub(super) fn msg(id: &str, author: &str, name: &str, ms: u64, text: &str) -> Item {
    let mut m = Item::sending(0, author, text.into(), ms, None);
    m.id = id.into();
    m.author_name = name.into();
    m.local = None;
    m.pending = false;
    m.delivery.clear();
    m
}

pub(super) fn file(id: &str, name: &str, size: u64, mime: &str, state: &str) -> AttachmentView {
    AttachmentView {
        id: id.into(),
        name: name.into(),
        size,
        mime: mime.into(),
        state: state.into(),
        progress: 0.0,
        local_path: None,
        error: None,
        needed: true,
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

fn place(target: &Target, title: &str) -> PlaceInfo {
    let mut p = PlaceInfo { me: ME.into(), my_name: "Sami".into(), title: title.into(), upload_limit: 100 << 20, max_download: 1 << 30, ..Default::default() };
    for (id, name) in [(ME, "Sami"), (MAYA, "Maya"), (JONAS, "Jonas"), (OMAR, "Omar")] {
        p.names.insert(id.into(), name.into());
    }
    // Maya and Omar have profile pictures; Sami and Jonas show initials.
    p.avatars.insert(MAYA.into(), "maya.png".into());
    p.avatars.insert(OMAR.into(), "omar.png".into());
    match target {
        Target::Dm { peer } => p.peer = Some(peer.clone()),
        Target::Group { .. } => p.group = vec![(MAYA.into(), "Maya".into()), (JONAS.into(), "Jonas".into()), (ME.into(), "Sami".into()), (OMAR.into(), "Omar".into())],
        Target::Channel { .. } => p.moderator = true,
    }
    p
}

pub(super) fn state(target: Target, title: &str, items: Vec<Item>, history_start: bool) -> State {
    let mut s = State { open: Some(target.clone()), ..State::default() };
    let tl = s.timelines.touch(target.clone(), Timeline::default);
    let g = tl.newest.begin(handle());
    tl.land_newest(g, items, target.is_channel());
    tl.history_start = history_start;
    let mut q = Query::default();
    let g = q.begin(handle());
    q.finish(g, Arc::new(place(&target, title)));
    s.place = q;
    s
}

/// A picture cache holding Maya's and Omar's avatars: two gradients, so a picture is told apart from initials.
pub(super) fn avatar_cache() -> crate::ui::ImageCache {
    use crate::ui::images::{Decoded, Loaded};
    let mut cache = crate::ui::ImageCache::default();
    for (path, (r, g, b)) in [("maya.png", (230u8, 120u8, 60u8)), ("omar.png", (60, 160, 220))] {
        let side = 64u32;
        let mut rgba = Vec::with_capacity((side * side * 4) as usize);
        for y in 0..side {
            for x in 0..side {
                let t = (x + y) as f32 / (2 * side) as f32;
                rgba.extend([(r as f32 * (1.0 - t)) as u8, (g as f32 * (0.5 + t)) as u8, b.saturating_add((t * 60.0) as u8), 255]);
            }
        }
        let handle = iced::widget::image::Handle::from_rgba(side, side, rgba);
        let decoded = Decoded { handle, width: side, height: side };
        cache.on_loaded(Loaded { kind: crate::ui::ImageKind::Avatar, path: path.into(), result: Ok(decoded) });
    }
    cache
}

pub(super) fn channel() -> Target {
    Target::Channel { community: "c".into(), channel: "general".into() }
}

pub(super) fn shot(s: &State, name: &str) {
    shot_with(s, name)
}

/// The header as the app draws it: the member toggle (open) beside a channel or group.
fn shot_with(s: &State, name: &str) {
    let members = s.open().is_some_and(|t| !matches!(t, Target::Dm { .. })).then_some(true);
    let chrome = super::Chrome { members_open: members, calls: true, ..Default::default() };
    shot_in(s, name, chrome, &avatar_cache());
}

/// The pane in `chrome` with the pictures in `images`, written to `target/ui-shots/chat/<name>.png`.
pub(super) fn shot_in(s: &State, name: &str, chrome: super::Chrome<'_>, images: &crate::ui::ImageCache) {
    let kit = Kit::default();
    let chrome = super::Chrome { images: Some(images), ..chrome };
    let settings = iced_test::core::Settings {
        fonts: crate::ui::fonts::ALL.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: crate::ui::fonts::SANS,
        ..Default::default()
    };
    let mut ui = iced_test::Simulator::with_size(settings, (W, H), super::view::pane(s, &kit, chrome));
    let snap = ui.snapshot(&kit.theme).expect("snapshot");
    let path = out(name);
    // matches_image keeps an existing file (it compares instead) and adds the renderer's name: "<name>-wgpu.png".
    let stem = path.with_extension("");
    for renderer in ["", "-wgpu", "-tiny-skia"] {
        let _ = std::fs::remove_file(format!("{}{renderer}.png", stem.display()));
    }
    snap.matches_image(&path).expect("write");
}

/// `ref-bc.png`: Book Club #general, the start of the channel and one message.
#[test]
#[ignore = "writes screenshots"]
fn general() {
    let s = state(channel(), "general", vec![msg("a", MAYA, "Maya", today(9, 27), "Saturday walk along the ridge, anyone?")], true);
    shot(&s, "iced-general");
}

/// Every piece of Discord markdown, and fenced code in several languages, with and without a language word.
#[test]
#[ignore = "writes screenshots"]
fn markdown() {
    let a = msg("a", OMAR, "Omar", today(11, 0), "**Bold** *italic* __under__ ~~strike~~ ***both*** __*under italic*__ ||spoiler|| `code`\n# Heading one\n## Heading two\n### Heading three\n-# subtext\n> quote line one\n> quote line two\n>>> block quote\nstill quoted\n- item\n  - nested item\n* star item\n1. first\n2. second\n[masked link](https://example.com) and https://example.com/raw and \\*escaped\\*");
    let b = msg("b", MAYA, "Maya", today(11, 1), "```rust\n// Reads a config file\nfn load(path: &str) -> Result<Config, Error> {\n    let text = std::fs::read_to_string(path)?;\n    let n: u32 = 42;\n    Ok(toml::from_str(&text)?)\n}\n```\n```python\ndef greet(name):\n    # say hello\n    return f\"Hello, {name}!\" if name else None\n```\n```json\n{\"name\": \"dissent\", \"version\": 1, \"ok\": true}\n```");
    let c = msg("c", JONAS, "Jonas", today(11, 2), "```\nconst x = await fetch(\"/api\"); // no language word\nif (x.ok) { return 1; }\n```\n```ts\ninterface User { id: number; name?: string }\nexport const admin: User = { id: 1 };\n```\n```diff\n- old line\n+ new line\n```");
    let s = state(channel(), "general", vec![a, b, c], true);
    shot(&s, "iced-markdown");
}

/// `ref-rm.png`: a busy channel: reactions, a file, the "New messages" line, markdown, a reply and a queued send.
#[test]
#[ignore = "writes screenshots"]
fn busy() {
    let mut a = msg("a", MAYA, "Maya", today(10, 2), "Here's the enclosure:");
    a.attachments.push(file("f1", "enclosure.png", 1_150_000, "image/png", "available"));
    a.reactions.push(ReactionView { emoji: "🙏".into(), count: 4, me: true, names: vec!["Sami".into()] });
    let b = msg("b", ME, "Sami", today(10, 11), "Thanks. The enclosure photos are in the attachments.");
    let mut c = msg("c", MAYA, "Maya", today(10, 27), "Thanks all. The walkthrough video is in the attachments.");
    c.reactions.push(ReactionView { emoji: "👍".into(), count: 2, me: false, names: vec!["Jonas".into(), "Omar".into()] });
    let d = msg(
        "d",
        OMAR,
        "Omar",
        today(10, 30),
        "**Bold**, *italic*, __underlined__, ~~struck~~, ***both*** and ||a spoiler||.\n# Heading one\n## Heading two\n-# a subtext line\n> a quoted line\n- first item\n1. ordered one\n`inline *code*` and [the docs](https://example.com/docs) and https://example.com/page\n```rust\nfn main() {}\n```",
    );
    let mut e = msg("e", ME, "Sami", today(10, 31), "Counting me in. I will bring the soldering kits.");
    e.reply_to = Some(ReplyPreview { id: "c".into(), author: MAYA.into(), author_name: "Maya".into(), text: Some("Thanks all. The walkthrough video is in the attachments.".into()), locked: false });
    let f = msg("f", ME, "Sami", today(10, 32), "And the spare flux.");
    let mut g = msg("g", JONAS, "Jonas", today(10, 40), "@Sami can you open the shop at 9?");
    g.mentions_me = true;
    g.mentions = vec![MentionView { id: ME.into(), display_name: "Sami".into() }];
    g.edited = true;
    let mut h = msg("h", JONAS, "Jonas", today(10, 41), "");
    h.deleted = true;
    let mut s = state(channel(), "general", vec![a, b, c, d, e, f, g, h], false);
    s.timeline_mut().unwrap().new_from = Some("d".into());
    shot_with(&s, "iced-busy");
    s.hovered = Some("f".into());
    shot(&s, "iced-busy-hover");
}

/// `ref-maya.png`: a direct conversation with files, a transfer and a link preview.
#[test]
#[ignore = "writes screenshots"]
fn dm() {
    let peer = Target::Dm { peer: MAYA.into() };
    let mut a = msg("a", MAYA, "", today(10, 1), "Bring the ply on Saturday?");
    let mut failed = file("f2", "notes.md", 12 * 1024, "text/markdown", "failed");
    failed.error = Some("Download failed".into());
    a.attachments = vec![file("f1", "booking-sheet.png", 640 * 1024, "image/png", "available"), failed, file("f3", "laser-rates.pdf", 2_400_000, "application/pdf", "available")];
    let mut b = msg("b", ME, "", today(10, 26), "All the photos from Saturday.");
    let mut zip = file("f4", "saturday-photos.zip", 62_300_000, "application/zip", "downloading");
    zip.progress = 0.58;
    b.attachments = vec![zip];
    let mut c = msg("c", MAYA, "", today(10, 30), "The failover notes are in the issue: https://github.com/Kaakati/dissent/issues");
    c.embeds.push(Preview {
        url: "https://github.com/Kaakati/dissent/issues".into(),
        site: "GitHub".into(),
        title: "Peer-forwarded call: failover".into(),
        description: Some("Issues for Dissent: failover notes for peer-forwarded calls, with the 20 participants and 3 speakers of the last test.".into()),
        image: None,
        theme: None,
    });
    let s = state(peer.clone(), "Maya", vec![a, b, c], false);
    shot(&s, "iced-dm");
    let s = state(peer, "Maya", vec![msg("x", MAYA, "", today(9, 0), "hi!")], true);
    shot(&s, "iced-dm-start");
}

/// A group at its start, and its composer replying with someone typing.
#[test]
#[ignore = "writes screenshots"]
fn group() {
    let t = Target::Group { id: "g".into() };
    let items = vec![msg("a", MAYA, "", today(8, 41), "Group for Saturday logistics so #general stays quiet."), msg("b", OMAR, "", today(8, 55), "Thanks! I can cover the 3D printers.")];
    let mut s = state(t, "Book club organisers", items, true);
    s.composer.reply = Some(super::composer::Reply { id: "b".into(), author_name: "Omar".into() });
    let mut q = Query::default();
    let g = q.begin(handle());
    q.finish(g, Arc::new(vec!["Maya".to_string()]));
    s.typers = q;
    shot(&s, "iced-group");
}

/// A channel with no messages yet, and a search with no match.
#[test]
#[ignore = "writes screenshots"]
fn empty() {
    let s = state(channel(), "general", Vec::new(), true);
    shot(&s, "iced-empty");
    let mut s = state(channel(), "general", vec![msg("a", MAYA, "Maya", today(9, 27), "Saturday walk")], true);
    s.filter = "zebra".into();
    shot(&s, "iced-no-match");
}

/// Four pictures in a box and Download all.
#[test]
#[ignore = "writes screenshots"]
fn pictures() {
    let mut a = msg("a", MAYA, "Maya", today(9, 27), "Photos from the build day");
    a.attachments = (0..4).map(|i| file(&format!("p{i}"), &format!("photo-{i}.jpg"), 2_000_000, "image/jpeg", "available")).collect();
    let mut b = msg("b", JONAS, "Jonas", today(9, 40), "");
    b.attachments = vec![file("z", "schematics.zip", 8_000_000, "application/zip", "available"), file("y", "bom.csv", 4_000, "text/csv", "available")];
    let s = state(channel(), "general", vec![a, b], false);
    shot(&s, "iced-pictures");
}

/// A file in every transfer state: moving with its speed and time left, stalled, paused, looking for a source,
/// failed with its reason, saved; and a box of pictures with one moving and one stalled.
#[test]
#[ignore = "writes screenshots"]
fn transfers() {
    let now = 1_000_000u64;
    let moving_file = |id: &str, name: &str, size: u64, mime: &str, state: &str, p: f64| {
        let mut f = file(id, name, size, mime, state);
        f.progress = p;
        f.transfer_id = Some(id.into());
        f
    };
    let mut a = msg("a", MAYA, "Maya", today(10, 1), "Walkthrough and the raw footage:");
    a.attachments = vec![
        moving_file("m1", "workshop-walkthrough.mp4", 86_400_000, "video/mp4", "downloading", 0.41),
        moving_file("m2", "raw-footage.mov", 420_000_000, "video/quicktime", "downloading", 0.63),
        moving_file("m3", "laser-rates.pdf", 2_400_000, "application/pdf", "paused", 0.3),
        moving_file("m4", "shop-inventory.xlsx", 1_100_000, "application/vnd.ms-excel", "waiting", 0.0),
    ];
    let mut failed = file("m5", "notes.md", 12 * 1024, "text/markdown", "failed");
    failed.error = Some("Could not reach a device that has this file. Try again when the sender is online.".into());
    let mut saved = file("m6", "printer-profiles.zip", 4_000_000, "application/zip", "downloaded");
    saved.local_path = Some("C:/Users/me/Downloads/printer-profiles.zip".into());
    let mut b = msg("b", JONAS, "Jonas", today(10, 5), "");
    b.attachments = vec![failed, saved];
    let mut c = msg("c", OMAR, "Omar", today(10, 9), "Build day photos");
    c.attachments = vec![
        moving_file("p0", "photo-0.jpg", 2_000_000, "image/jpeg", "downloading", 0.72),
        moving_file("p1", "photo-1.jpg", 2_000_000, "image/jpeg", "downloading", 0.18),
        file("p2", "photo-2.jpg", 2_000_000, "image/jpeg", "available"),
        moving_file("p3", "photo-3.jpg", 2_000_000, "image/jpeg", "paused", 0.5),
    ];
    c.ms = today(9, 50);
    let mut s = state(channel(), "general", vec![c, a, b], false);
    // m1 and p0 move at a steady pace; m2 and p1 have had no bytes for 42 seconds.
    for (id, size, p) in [("m1", 86_400_000u64, 0.41), ("p0", 2_000_000, 0.72)] {
        let done = (size as f64 * p) as u64;
        s.meters.note(id, now - 4_000, done - 4 * 1_300_000.min(done / 8));
        s.meters.note(id, now, done);
    }
    for (id, size, p) in [("m2", 420_000_000u64, 0.63), ("p1", 2_000_000, 0.18)] {
        s.meters.note(id, now - 42_000, (size as f64 * p) as u64);
    }
    s.meter_now = now;
    shot(&s, "iced-transfers-chat");
}

/// The sender's side: a file it is sending to two devices, one delivered, one nobody fetched yet, a picture going out,
/// and a send on its way whose files are being prepared (encrypted before the message goes out).
#[test]
#[ignore = "writes screenshots"]
fn uploads() {
    use dissent_core::UploadView;
    let own = |id: &str, name: &str, size: u64, mime: &str, upload: UploadView| {
        let mut f = file(id, name, size, mime, "downloaded");
        f.local_path = Some(format!("C:/Users/me/Videos/{name}"));
        f.needed = false;
        f.upload = Some(upload);
        f
    };
    let mut a = msg("a", ME, "Sami", today(10, 1), "Walkthrough and the raw footage:");
    a.attachments = vec![
        own("u1", "workshop-walkthrough.mp4", 86_400_000, "video/mp4", UploadView { sending_to: 2, progress: 0.45, rate_bps: 2_200_000, delivered: 0 }),
        own("u2", "laser-rates.pdf", 2_400_000, "application/pdf", UploadView { sending_to: 0, progress: 0.0, rate_bps: 0, delivered: 2 }),
        own("u3", "shop-inventory.xlsx", 1_100_000, "application/vnd.ms-excel", UploadView { sending_to: 0, progress: 0.0, rate_bps: 0, delivered: 0 }),
    ];
    let mut b = msg("b", ME, "Sami", today(10, 4), "Build day photos");
    b.attachments = vec![
        own("p0", "photo-0.jpg", 2_000_000, "image/jpeg", UploadView { sending_to: 1, progress: 0.6, rate_bps: 900_000, delivered: 0 }),
        own("p1", "photo-1.jpg", 2_000_000, "image/jpeg", UploadView { sending_to: 0, progress: 0.0, rate_bps: 0, delivered: 1 }),
    ];
    let mut s = state(channel(), "general", vec![a, b], false);
    let staged = [
        super::target::Staged { path: "C:/Users/me/Videos/raw-footage.mov".into(), name: "raw-footage.mov".into(), size: Some(420_000_000), mime: "video/quicktime".into() },
        super::target::Staged { path: "C:/Users/me/notes.md".into(), name: "notes.md".into(), size: Some(12 * 1024), mime: "text/markdown".into() },
    ];
    let tl = s.timeline_mut().expect("open");
    tl.push_sending(7, ME, super::item::files_label(staged.len()), today(10, 6), None);
    tl.stage_sending_files(7, staged.iter().enumerate().map(|(i, f)| super::attachments::preparing(f, format!("local-7-{i}"))).collect());
    tl.preparing("C:/Users/me/Videos/raw-footage.mov", 0.37);
    shot(&s, "iced-uploads-chat");
}

/// A `w` x `h` diagonal gradient from `rgb`, decoded into `cache` as `path` (a stand-in for a loaded picture).
fn put_gradient(cache: &mut crate::ui::ImageCache, kind: crate::ui::ImageKind, path: &str, (w, h): (u32, u32), (r, g, b): (u8, u8, u8)) {
    use crate::ui::images::{Decoded, Loaded};
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let t = (x + y) as f32 / (w + h) as f32;
            rgba.extend([(r as f32 * (1.0 - t * 0.6)) as u8, (g as f32 * (1.0 - t * 0.4)) as u8, (b as f32 * (0.6 + t * 0.4)) as u8, 255]);
        }
    }
    let decoded = Decoded { handle: iced::widget::image::Handle::from_rgba(w, h, rgba), width: w, height: h };
    cache.on_loaded(Loaded { kind, path: path.into(), result: Ok(decoded) });
}

/// The invite card (`invite-card.tsx`) in its states: closed (Show preview), loading, failed, resolved with an icon and
/// a banner (Join), and a server this device is in (Joined).
#[test]
#[ignore = "writes screenshots"]
fn invites() {
    use dissent_core::InviteStatus;
    let link = |k: &str| format!("dissent://invite/{k}");
    let items = vec![
        msg("a", MAYA, "Maya", today(9, 27), &format!("Join ECLIPSE: {}", link("eclipse"))),
        msg("b", JONAS, "Jonas", today(9, 28), &link("loading")),
        msg("c", OMAR, "Omar", today(9, 29), &link("gone")),
        msg("d", MAYA, "Maya", today(9, 30), &format!("Join Rustaceans: {}", link("rust"))),
        msg("e", JONAS, "Jonas", today(9, 31), &format!("Our server: {}", link("official"))),
    ];
    let mut s = state(channel(), "general", items, false);
    s.invites.show(link("loading"));
    s.invites.loaded(link("gone"), Err("no member answered the invite preview; the invite may be expired or revoked".into()));
    let mut rust = super::invite::sample(false, InviteStatus::Live);
    rust.name = "Rustaceans".into();
    rust.community = "rustaceans0000000000000000000000000000000000000000000".into();
    rust.description = "Systems programmers sharing crates, questions and the occasional crab.".into();
    rust.traits = vec![dissent_core::Trait { emoji: String::new(), label: "Rust".into() }, dissent_core::Trait { emoji: String::new(), label: "Tooling".into() }];
    rust.member_count = 12;
    rust.online_count = 3;
    rust.created_ms = 1_767_300_000_000;
    s.invites.loaded(link("rust"), Ok(Arc::new(rust)));
    let mut official = super::invite::sample(true, InviteStatus::Live);
    (official.icon, official.banner, official.banner_preset) = (None, None, Some(6));
    s.invites.loaded(link("official"), Ok(Arc::new(official)));
    let mut images = avatar_cache();
    put_gradient(&mut images, crate::ui::ImageKind::Avatar, "icon.png", (96, 96), (240, 160, 60));
    put_gradient(&mut images, crate::ui::ImageKind::Picture, "banner.png", (720, 128), (120, 80, 220));
    let chrome = || super::Chrome { members_open: Some(true), calls: true, ..Default::default() };
    shot_in(&s, "iced-invites-resolved", chrome(), &images);
    // The first three alone, so the closed, loading and failed cards are in view.
    let mut early = state(channel(), "general", s.timeline().map(|t| t.items[..3].to_vec()).unwrap_or_default(), false);
    early.invites = std::mem::take(&mut s.invites);
    shot_in(&early, "iced-invites", chrome(), &images);
}

/// The read-only row the Saved Messages page draws: the head and the text, nothing to click into.
#[test]
fn a_saved_row_shows_the_author_time_and_text() {
    let kit = Kit::default();
    let m = super::item::Item::saved("m1", MAYA, "Maya", "see you at the meetup", today(9, 27));
    let mut ui = iced_test::simulator(super::saved_row(&m, "Maya", &kit, None, None));
    assert!(ui.find("Maya").is_ok() && ui.find("see you at the meetup").is_ok());
}
