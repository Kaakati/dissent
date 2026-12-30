//! Avatar decorations: art drawn around a person's picture (`lib/decorations.ts`, `decoration-overlay.tsx`).
//!
//! What a person wears comes from the views (`DecorationView`): a built-in's id, matched against the art this build
//! ships ([`BUILTINS`]), or the paths of this device's checked copy of an upload and of the still frame the engine
//! made from it. [`Decorations`] keeps who wears what by root id (React's `decorationOf`), and the decoded art in two
//! LRUs under their own byte budgets (`limits`):
//!
//! - **stills**: one frame at the list size, for every decorated person on screen (rows, messages, the user panel);
//! - **moving**: every frame at the large size, only for the people the shell names as shown large (a profile card,
//!   the full profile, the DM panel, your own in Settings).
//!
//! Each piece is decoded once, on the blocking pool, at the size it is drawn, never per frame or per row. A moving
//! piece shrinks until all its frames fit [`limits::DECORATION_ART_BYTES`]. The atom draws the frames; how they move
//! is in `atoms::avatar` (no timers: the window's redraw requests, only while one is on screen).

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use dissent_core::{DecorationView, Engine};
use iced::widget::image::Handle;
use iced::Task;
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, Frames, ImageDecoder, Limits, RgbaImage};

use super::atoms::AvatarSize;
use super::images::ByteLru;
use super::limits;

/// A built-in decoration this build ships: its id (on the wire for good, so never reuse one), its label and its art.
pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    pub bytes: &'static [u8],
}

/// The built-in decorations this build ships, the native app's `decorations.json`. Only art with confirmed
/// redistribution rights may be listed: add it under `assets/decorations/` and list it here with
/// `include_bytes!("../../../../assets/decorations/<file>")`, so the art is inside the executable and every installer
/// ships it. None ship today (the Tauri app's list was empty too); `assets/avatar_animations/` is private and is never
/// listed. An id this build does not ship draws nothing.
pub const BUILTINS: &[Builtin] = &[];

/// The built-in named `id`, if this build ships it.
pub fn builtin(id: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.id == id)
}

/// Where a piece of art comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Builtin(&'static str),
    /// This device's sealed, checked copy of an upload.
    File(PathBuf),
}

/// What a person wears: the art, and for an upload the still frame the engine made (the first that shows anything).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Worn {
    pub art: Source,
    pub still: Option<PathBuf>,
}

impl Worn {
    /// What `view` draws; `None` for no decoration, a built-in this build does not ship, or an upload not here yet.
    pub fn of(view: &DecorationView) -> Option<Worn> {
        if let Some(id) = &view.builtin {
            return builtin(id).map(|b| Worn { art: Source::Builtin(b.id), still: None });
        }
        let art = view.decoration_image.as_ref()?;
        Some(Worn { art: Source::File(art.into()), still: view.decoration_poster.as_ref().map(PathBuf::from) })
    }
}

/// Whether art is drawn with every frame or as its still.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Motion {
    Still,
    Moving,
}

impl Motion {
    /// How an avatar of `size` draws its decoration (`decoration-overlay.tsx`): the large one loops, list sizes hold
    /// still, and the 16 px one draws none, where it would only be noise.
    pub fn of(size: AvatarSize) -> Option<Motion> {
        match size {
            AvatarSize::Xs => None,
            AvatarSize::Xl => Some(Motion::Moving),
            _ => Some(Motion::Still),
        }
    }

    /// The longest side art is decoded at: the drawn size on a 2x screen.
    pub fn side(self) -> u32 {
        match self {
            Motion::Still => limits::DECORATION_STILL_SIDE,
            Motion::Moving => limits::DECORATION_MOVING_SIDE,
        }
    }
}

/// One decoded frame and how long it shows.
#[derive(Clone, Debug)]
pub struct Frame {
    pub handle: Handle,
    pub delay_ms: u32,
}

/// Decoded art: one frame for a still, or the loop. Cheap to clone (the frames are shared).
#[derive(Clone, Debug)]
pub struct Art {
    frames: Arc<[Frame]>,
    loop_ms: u64,
    side: u32,
    bytes: usize,
}

impl Art {
    /// The first frame, drawn when the art holds still.
    pub fn still(&self) -> &Handle {
        &self.frames[0].handle
    }

    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    /// More than one frame, with time between them.
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1 && self.loop_ms > 0
    }

    /// The frame shown `ms` after the loop started, and how many ms until the next one.
    pub fn frame_at(&self, ms: u64) -> (usize, u64) {
        if !self.is_animated() {
            return (0, u64::MAX);
        }
        let mut t = ms % self.loop_ms;
        for (i, f) in self.frames.iter().enumerate() {
            let d = u64::from(f.delay_ms);
            if t < d {
                return (i, d - t);
            }
            t -= d;
        }
        (0, u64::from(self.frames[0].delay_ms))
    }

    /// The longest side the frames were decoded at.
    pub fn side(&self) -> u32 {
        self.side
    }

    /// RGBA bytes all the frames hold.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

/// A frame's delay as browsers play it: 10 ms or less (often written as 0) is 100 ms.
pub fn delay_ms(numer: u32, denom: u32) -> u32 {
    let ms = numer.checked_div(denom).unwrap_or(0);
    if ms <= 10 {
        100
    } else {
        ms
    }
}

/// Decodes a WebP, GIF or PNG (animated or not) into art at most `motion.side()` px on its longest side. A still
/// takes the first frame. Moving art keeps at most [`limits::DECORATION_FRAMES`] frames and shrinks, down to
/// [`limits::DECORATION_MIN_SIDE`], until they fit [`limits::DECORATION_ART_BYTES`]; frames are scaled as they are
/// decoded, so only one full-size frame is ever held.
pub fn decode(bytes: &[u8], motion: Motion) -> Result<Art, String> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(limits::DECORATION_SOURCE_SIDE);
    limits.max_image_height = Some(limits::DECORATION_SOURCE_SIDE);
    limits.max_alloc = Some(limits::DECORATION_FRAME_ALLOC);
    let e = |e: image::ImageError| e.to_string();
    let source = Cursor::new(bytes);
    let still = |img: DynamicImage| frames_to_art(vec![(fit(img.to_rgba8(), motion.side()), 100)], motion.side());
    if bytes.starts_with(b"GIF8") {
        let mut decoder = GifDecoder::new(source).map_err(e)?;
        decoder.set_limits(limits).map_err(e)?;
        walk(decoder.into_frames(), motion)
    } else if bytes.starts_with(b"\x89PNG") {
        let decoder = PngDecoder::with_limits(source, limits).map_err(e)?;
        if decoder.is_apng().map_err(e)? {
            walk(decoder.apng().map_err(e)?.into_frames(), motion)
        } else {
            still(DynamicImage::from_decoder(decoder).map_err(e)?)
        }
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        let mut decoder = WebPDecoder::new(source).map_err(e)?;
        decoder.set_limits(limits).map_err(e)?;
        if decoder.has_animation() {
            walk(decoder.into_frames(), motion)
        } else {
            still(DynamicImage::from_decoder(decoder).map_err(e)?)
        }
    } else {
        Err("not a WebP, GIF or PNG".into())
    }
}

/// Scales `img` down so its longest side is at most `side` (never up).
fn fit(img: RgbaImage, side: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w <= side && h <= side {
        return img;
    }
    let scale = side as f32 / w.max(h) as f32;
    let (nw, nh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
    image::imageops::resize(&img, nw, nh, FilterType::Triangle)
}

fn rgba_bytes(img: &RgbaImage) -> usize {
    img.width() as usize * img.height() as usize * 4
}

fn walk(frames: Frames<'_>, motion: Motion) -> Result<Art, String> {
    let mut side = motion.side();
    let mut kept: Vec<(RgbaImage, u32)> = Vec::new();
    let mut total = 0usize;
    for frame in frames {
        let frame = frame.map_err(|e| e.to_string())?;
        let (n, d) = frame.delay().numer_denom_ms();
        let img = fit(frame.into_buffer(), side);
        total += rgba_bytes(&img);
        kept.push((img, delay_ms(n, d)));
        if motion == Motion::Still || kept.len() == limits::DECORATION_FRAMES {
            break;
        }
        // Over the per-art cap: shrink what is kept, and what comes, by a quarter, until it fits or is at the floor.
        while total > limits::DECORATION_ART_BYTES && side > limits::DECORATION_MIN_SIDE {
            side = (side * 3 / 4).max(limits::DECORATION_MIN_SIDE);
            total = 0;
            for (img, _) in kept.iter_mut() {
                *img = fit(std::mem::take(img), side);
                total += rgba_bytes(img);
            }
        }
        if total > limits::DECORATION_ART_BYTES {
            // At the floor and still too large: keep the frames that fit and loop over those.
            kept.pop();
            break;
        }
    }
    if kept.is_empty() {
        return Err("no frames".into());
    }
    frames_to_art(kept, side)
}

fn frames_to_art(kept: Vec<(RgbaImage, u32)>, side: u32) -> Result<Art, String> {
    let mut bytes = 0;
    let mut loop_ms = 0u64;
    let frames: Vec<Frame> = kept
        .into_iter()
        .map(|(img, delay_ms)| {
            bytes += rgba_bytes(&img);
            loop_ms += u64::from(delay_ms);
            let (w, h) = img.dimensions();
            Frame { handle: Handle::from_rgba(w, h, img.into_raw()), delay_ms }
        })
        .collect();
    Ok(Art { frames: frames.into(), loop_ms, side, bytes })
}

/// A finished decode, for [`Decorations::on_loaded`].
#[derive(Clone, Debug)]
pub struct Loaded {
    pub motion: Motion,
    pub art: Source,
    pub result: Result<Art, String>,
}

/// Who wears what, and the decoded art (see the module docs).
pub struct Decorations {
    worn: HashMap<String, Worn>,
    still: ByteLru<Source, Art>,
    moving: ByteLru<Source, Art>,
    pending: HashSet<(Motion, Source)>,
    failed: VecDeque<(Motion, Source)>,
}

impl Default for Decorations {
    fn default() -> Self {
        Self::with_budgets(limits::DECORATION_STILL_BYTES, limits::DECORATION_MOVING_BYTES)
    }
}

impl Decorations {
    pub fn with_budgets(still: usize, moving: usize) -> Self {
        Self { worn: HashMap::new(), still: ByteLru::new(still), moving: ByteLru::new(moving), pending: HashSet::new(), failed: VecDeque::new() }
    }

    fn lru(&self, motion: Motion) -> &ByteLru<Source, Art> {
        match motion {
            Motion::Still => &self.still,
            Motion::Moving => &self.moving,
        }
    }

    /// Notes what `root` wears (`None`: nothing). Returns whether it changed.
    pub fn wear(&mut self, root: &str, view: Option<&DecorationView>) -> bool {
        match view.and_then(Worn::of) {
            Some(w) if self.worn.get(root) == Some(&w) => false,
            Some(w) => {
                self.worn.insert(root.to_string(), w);
                true
            }
            None => self.worn.remove(root).is_some(),
        }
    }

    /// What `root` wears, if anything this build can draw.
    pub fn worn(&self, root: &str) -> Option<&Worn> {
        self.worn.get(root)
    }

    /// The art to draw around `root`'s avatar of `size`: the loop once it is decoded for a large avatar, else the
    /// still. Marks it used. `None` while nothing is decoded yet, or at a size that draws none.
    pub fn of(&self, root: &str, size: AvatarSize) -> Option<&Art> {
        let motion = Motion::of(size)?;
        let worn = self.worn.get(root)?;
        match motion {
            Motion::Moving => self.moving.get(&worn.art).or_else(|| self.still.get(&worn.art)),
            Motion::Still => self.still.get(&worn.art),
        }
    }

    /// Bytes held by `motion`'s art.
    pub fn used(&self, motion: Motion) -> usize {
        self.lru(motion).used()
    }

    /// Whether `load` would start work: the art is not decoded, not loading, and did not fail before.
    pub fn wants(&self, root: &str, motion: Motion) -> bool {
        let Some(w) = self.worn.get(root) else { return false };
        let key = (motion, w.art.clone());
        !self.lru(motion).contains(&w.art) && !self.pending.contains(&key) && !self.failed.contains(&key)
    }

    /// Starts decoding what `root` wears for `motion`, unless it is decoded, loading or failed. A still of an upload
    /// reads the engine's still frame; everything else reads the art itself.
    pub fn load(&mut self, engine: &Engine, root: &str, motion: Motion) -> Task<Loaded> {
        if !self.wants(root, motion) {
            return Task::none();
        }
        let Some(worn) = self.worn.get(root).cloned() else { return Task::none() };
        self.pending.insert((motion, worn.art.clone()));
        let engine = engine.clone();
        Task::future(async move {
            let read = match (&worn.art, motion, &worn.still) {
                (Source::Builtin(id), _, _) => Ok(builtin(id).map(|b| b.bytes.to_vec()).unwrap_or_default()),
                (Source::File(_), Motion::Still, Some(still)) => open(&engine, still.clone()).await,
                (Source::File(path), _, _) => open(&engine, path.clone()).await,
            };
            let result = match read {
                Ok(bytes) => tokio::task::spawn_blocking(move || decode(&bytes, motion)).await.unwrap_or_else(|e| Err(e.to_string())),
                Err(e) => Err(e),
            };
            Loaded { motion, art: worn.art, result }
        })
    }

    /// Keeps a finished decode (or remembers that it failed).
    pub fn on_loaded(&mut self, loaded: Loaded) {
        let key = (loaded.motion, loaded.art);
        self.pending.remove(&key);
        match loaded.result {
            Ok(art) => {
                let bytes = art.bytes();
                match key.0 {
                    Motion::Still => self.still.insert(key.1, art, bytes),
                    Motion::Moving => self.moving.insert(key.1, art, bytes),
                };
            }
            Err(e) => {
                tracing::debug!(art = ?key.1, error = %e, "decoration did not load");
                if self.failed.len() == limits::FAILED_IMAGES {
                    self.failed.pop_front();
                }
                self.failed.push_back(key);
            }
        }
    }

    /// Drops what was decoded from `path` (its file changed).
    pub fn forget(&mut self, path: &std::path::Path) {
        let source = Source::File(path.to_path_buf());
        self.still.remove(&source);
        self.moving.remove(&source);
        self.failed.retain(|(_, s)| s != &source);
    }
}

async fn open(engine: &Engine, path: PathBuf) -> Result<Vec<u8>, String> {
    dissent_app::pictures::open_picture(engine, path).await.map(|p| p.bytes).map_err(|e| e.to_string())
}

/// Test art: an animated GIF of `n` frames, `side` px square, each `ms` long, frame i red i*10.
#[cfg(test)]
pub fn test_gif(n: u32, side: u32, ms: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
        enc.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        for i in 0..n {
            let img = RgbaImage::from_pixel(side, side, image::Rgba([(i * 10) as u8, 0, 0, 255]));
            enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(ms, 1))).unwrap();
        }
    }
    out
}

/// Test art that looks like a decoration: a ring with a clear middle and a bright spark that travels round it, `n`
/// frames of `ms` each, `side` px square.
#[cfg(test)]
pub fn test_ring_gif(n: u32, side: u32, ms: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
        enc.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        let c = side as f32 / 2.0;
        for i in 0..n {
            let spark = i as f32 / n as f32 * std::f32::consts::TAU;
            let img = RgbaImage::from_fn(side, side, |x, y| {
                let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
                let r = (dx * dx + dy * dy).sqrt() / c;
                if !(0.80..=0.98).contains(&r) {
                    return image::Rgba([0, 0, 0, 0]);
                }
                let mut gap = (dy.atan2(dx) - spark).rem_euclid(std::f32::consts::TAU);
                gap = gap.min(std::f32::consts::TAU - gap);
                if gap < 0.5 {
                    image::Rgba([255, 230, 120, 255])
                } else {
                    image::Rgba([170, 60, 230, 255])
                }
            });
            enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(ms, 1))).unwrap();
        }
    }
    out
}

#[cfg(test)]
#[path = "decorations_shots.rs"]
mod shots;

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn png(side: u32) -> Vec<u8> {
        let mut out = Vec::new();
        RgbaImage::from_pixel(side, side, Rgba([1, 2, 3, 255])).write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn a_gif_decodes_every_frame_at_the_drawn_size_with_its_delays() {
        let art = decode(&test_gif(4, 300, 50), Motion::Moving).unwrap();
        assert_eq!(art.frames().len(), 4);
        assert!(art.is_animated());
        assert_eq!(art.side(), limits::DECORATION_MOVING_SIDE);
        let side = limits::DECORATION_MOVING_SIDE as usize;
        assert_eq!(art.bytes(), 4 * side * side * 4);
        assert!(art.frames().iter().all(|f| f.delay_ms == 50));
    }

    #[test]
    fn a_still_takes_only_the_first_frame_at_the_list_size() {
        let art = decode(&test_gif(10, 300, 50), Motion::Still).unwrap();
        assert_eq!(art.frames().len(), 1);
        assert!(!art.is_animated());
        let side = limits::DECORATION_STILL_SIDE as usize;
        assert_eq!(art.bytes(), side * side * 4);
        let small = decode(&png(40), Motion::Still).unwrap();
        assert_eq!(small.bytes(), 40 * 40 * 4, "small art is not scaled up");
        assert!(decode(b"not art", Motion::Still).is_err());
    }

    #[test]
    fn long_art_shrinks_to_fit_its_cap() {
        let art = decode(&test_gif(120, 256, 30), Motion::Moving).unwrap();
        assert_eq!(art.frames().len(), 120);
        assert!(art.bytes() <= limits::DECORATION_ART_BYTES, "{} bytes", art.bytes());
        assert!(art.side() < limits::DECORATION_MOVING_SIDE && art.side() >= limits::DECORATION_MIN_SIDE);
    }

    #[test]
    fn frame_timing_loops_and_says_when_the_next_frame_is_due() {
        let mut frames = Vec::new();
        for d in [100, 200, 300] {
            frames.push((RgbaImage::new(1, 1), d));
        }
        let art = frames_to_art(frames, 1).unwrap();
        assert_eq!(art.frame_at(0), (0, 100));
        assert_eq!(art.frame_at(99), (0, 1));
        assert_eq!(art.frame_at(100), (1, 200));
        assert_eq!(art.frame_at(450), (2, 150));
        assert_eq!(art.frame_at(600), (0, 100), "the loop starts again");
        assert_eq!(art.frame_at(600 * 1000 + 350), (2, 250));
        let one = frames_to_art(vec![(RgbaImage::new(1, 1), 100)], 1).unwrap();
        assert_eq!(one.frame_at(12345), (0, u64::MAX), "a still never asks for another frame");
    }

    #[test]
    fn tiny_delays_play_as_browsers_play_them() {
        assert_eq!(delay_ms(0, 1), 100);
        assert_eq!(delay_ms(10, 1), 100);
        assert_eq!(delay_ms(20, 1), 20);
        assert_eq!(delay_ms(1, 0), 100);
    }

    fn upload(path: &str) -> DecorationView {
        DecorationView { builtin: None, decoration_image: Some(path.into()), decoration_poster: Some(format!("{path}.still")) }
    }

    fn loaded(motion: Motion, path: &str, art: Art) -> Loaded {
        Loaded { motion, art: Source::File(path.into()), result: Ok(art) }
    }

    #[test]
    fn the_lrus_stay_under_their_budgets_and_keep_what_is_drawn() {
        let still = decode(&test_gif(1, 96, 50), Motion::Still).unwrap(); // 36 864 bytes
        let mut d = Decorations::with_budgets(still.bytes() * 3, still.bytes() * 2);
        for i in 0..6 {
            d.wear(&format!("r{i}"), Some(&upload(&format!("p{i}"))));
        }
        for i in 0..3 {
            d.on_loaded(loaded(Motion::Still, &format!("p{i}"), still.clone()));
        }
        assert!(d.of("r0", AvatarSize::Md).is_some(), "r0 is drawn, so it is the most recently used");
        d.on_loaded(loaded(Motion::Still, "p3", still.clone()));
        assert!(d.used(Motion::Still) <= still.bytes() * 3);
        assert!(d.of("r0", AvatarSize::Md).is_some() && d.of("r1", AvatarSize::Md).is_none(), "r1, the least recently drawn, went");
        for i in 0..5 {
            d.on_loaded(loaded(Motion::Moving, &format!("p{i}"), still.clone()));
            assert!(d.used(Motion::Moving) <= still.bytes() * 2);
        }
    }

    #[test]
    fn sizes_pick_their_motion_and_a_large_avatar_falls_back_to_the_still() {
        let mut d = Decorations::default();
        d.wear("r", Some(&upload("p")));
        assert!(d.wants("r", Motion::Still) && d.wants("r", Motion::Moving));
        let still = decode(&png(8), Motion::Still).unwrap();
        d.on_loaded(loaded(Motion::Still, "p", still));
        assert!(d.of("r", AvatarSize::Xs).is_none(), "16 px avatars draw none");
        assert!(d.of("r", AvatarSize::Xl).is_some(), "the still stands in until the loop is decoded");
        let moving = decode(&test_gif(3, 16, 50), Motion::Moving).unwrap();
        d.on_loaded(loaded(Motion::Moving, "p", moving));
        assert_eq!(d.of("r", AvatarSize::Xl).unwrap().frames().len(), 3);
        assert_eq!(d.of("r", AvatarSize::Lg).unwrap().frames().len(), 1);
        assert!(!d.wants("r", Motion::Moving));
        assert!(d.wear("r", None) && d.of("r", AvatarSize::Lg).is_none(), "taking it off draws nothing");
    }

    #[test]
    fn unknown_builtins_draw_nothing_and_failures_are_not_retried() {
        let mut d = Decorations::default();
        let view = DecorationView { builtin: Some("not-shipped".into()), decoration_image: None, decoration_poster: None };
        assert!(!d.wear("r", Some(&view)) && d.worn("r").is_none());
        d.wear("r", Some(&upload("p")));
        d.on_loaded(Loaded { motion: Motion::Still, art: Source::File("p".into()), result: Err("bad".into()) });
        assert!(!d.wants("r", Motion::Still));
        d.forget(std::path::Path::new("p"));
        assert!(d.wants("r", Motion::Still), "a changed file is read again");
    }
}
