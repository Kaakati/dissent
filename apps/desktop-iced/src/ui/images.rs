//! Decoded pictures and avatars, cached by path under a byte budget.
//!
//! The engine keeps pictures sealed; [`ImageCache::load`] opens one through `dissent_app::pictures::open_picture`,
//! decodes it on the blocking pool (scaled down to the kind's longest side, a GIF to its first frame), and hands back
//! an `image::Handle` over RGBA bytes, which [`ImageCache::on_loaded`] keeps. Views read with [`ImageCache::get`]; that
//! marks the entry used, so what is on screen is evicted last. Each kind has its own budget (`limits`).

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::path::{Path, PathBuf};

use dissent_core::Engine;
use iced::widget::image::Handle;
use iced::Task;

use super::atoms::AvatarSize;
use super::decorations::{Art, Decorations};
use super::limits;

/// What a picture is for: each kind has its own budget and decode size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageKind {
    /// Attachments, thumbnails, banners, link previews.
    Picture,
    /// Avatars and server icons.
    Avatar,
}

impl ImageKind {
    pub fn max_side(self) -> u32 {
        match self {
            ImageKind::Picture => limits::PICTURE_MAX_SIDE,
            ImageKind::Avatar => limits::AVATAR_MAX_SIDE,
        }
    }

    pub fn budget(self) -> usize {
        match self {
            ImageKind::Picture => limits::PICTURE_BYTES,
            ImageKind::Avatar => limits::AVATAR_BYTES,
        }
    }
}

/// An LRU of image handles (or other decoded art, `V`) bounded by the bytes they hold. Reads take `&self` (views are
/// `&self`) and record use in a per-entry `Cell`, so eviction drops the least recently drawn entry first.
pub struct ByteLru<K, V = Handle> {
    entries: HashMap<K, Slot<V>>,
    used: usize,
    budget: usize,
    clock: Cell<u64>,
}

struct Slot<V> {
    handle: V,
    bytes: usize,
    last: Cell<u64>,
}

impl<K: Hash + Eq + Clone, V> ByteLru<K, V> {
    pub fn new(budget: usize) -> Self {
        Self { entries: HashMap::new(), used: 0, budget, clock: Cell::new(0) }
    }

    fn tick(&self) -> u64 {
        let t = self.clock.get() + 1;
        self.clock.set(t);
        t
    }

    /// The handle, marking it used.
    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let slot = self.entries.get(key)?;
        slot.last.set(self.tick());
        Some(&slot.handle)
    }

    pub fn contains<Q>(&self, key: &Q) -> bool
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.contains_key(key)
    }

    /// Keeps `handle` (`bytes` large), evicting the least recently used entries until it fits. Returns false, keeping
    /// nothing, when it is larger than the whole budget.
    pub fn insert(&mut self, key: K, handle: V, bytes: usize) -> bool {
        self.remove(&key);
        if bytes > self.budget {
            return false;
        }
        while self.used + bytes > self.budget {
            let Some(oldest) = self.entries.iter().min_by_key(|(_, s)| s.last.get()).map(|(k, _)| k.clone()) else { break };
            self.remove(&oldest);
        }
        let last = Cell::new(self.tick());
        self.used += bytes;
        self.entries.insert(key, Slot { handle, bytes, last });
        true
    }

    pub fn remove<Q>(&mut self, key: &Q)
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        if let Some(slot) = self.entries.remove(key) {
            self.used -= slot.bytes;
        }
    }

    pub fn used(&self) -> usize {
        self.used
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A finished load, for [`ImageCache::on_loaded`].
#[derive(Clone, Debug)]
pub struct Loaded {
    pub kind: ImageKind,
    pub path: PathBuf,
    pub result: Result<Decoded, String>,
}

/// A decoded picture: a handle over its RGBA bytes.
#[derive(Clone, Debug)]
pub struct Decoded {
    pub handle: Handle,
    pub width: u32,
    pub height: u32,
}

impl Decoded {
    pub fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// Pictures and avatars, each kind under its own budget, plus what is loading and what failed, and people's avatar
/// decorations (`decorations`: the shell notes who wears what and loads the art; views read it by root id).
pub struct ImageCache {
    pub decorations: Decorations,
    pictures: ByteLru<PathBuf>,
    avatars: ByteLru<PathBuf>,
    pending: HashSet<(ImageKind, PathBuf)>,
    failed: VecDeque<(ImageKind, PathBuf)>,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageCache {
    pub fn new() -> Self {
        Self::with_budgets(limits::PICTURE_BYTES, limits::AVATAR_BYTES)
    }

    pub fn with_budgets(pictures: usize, avatars: usize) -> Self {
        Self {
            decorations: Decorations::default(),
            pictures: ByteLru::new(pictures),
            avatars: ByteLru::new(avatars),
            pending: HashSet::new(),
            failed: VecDeque::new(),
        }
    }

    /// The decoration to draw around `root`'s avatar of `size`, once decoded (`Avatar::decoration`). Pass
    /// `AvatarSize::Xl` when the size is not known yet: it gives the best art there is, and the atom picks the motion.
    pub fn decoration_of(&self, root: &str, size: AvatarSize) -> Option<&Art> {
        self.decorations.of(root, size)
    }

    fn lru(&self, kind: ImageKind) -> &ByteLru<PathBuf> {
        match kind {
            ImageKind::Picture => &self.pictures,
            ImageKind::Avatar => &self.avatars,
        }
    }

    fn lru_mut(&mut self, kind: ImageKind) -> &mut ByteLru<PathBuf> {
        match kind {
            ImageKind::Picture => &mut self.pictures,
            ImageKind::Avatar => &mut self.avatars,
        }
    }

    /// The decoded picture, if it is cached. Marks it used.
    pub fn get(&self, kind: ImageKind, path: &Path) -> Option<&Handle> {
        self.lru(kind).get(path)
    }

    /// Bytes held by `kind`.
    pub fn used(&self, kind: ImageKind) -> usize {
        self.lru(kind).used()
    }

    pub fn len(&self, kind: ImageKind) -> usize {
        self.lru(kind).len()
    }

    /// Whether `load` would start work for this path: not cached, not loading, not failed before.
    pub fn wants(&self, kind: ImageKind, path: &Path) -> bool {
        let key = (kind, path.to_path_buf());
        !self.lru(kind).contains(path) && !self.pending.contains(&key) && !self.failed.contains(&key)
    }

    /// Starts opening and decoding `path` unless it is cached, loading or failed. Map the task's output to your
    /// message and hand it to [`ImageCache::on_loaded`].
    pub fn load(&mut self, engine: &Engine, kind: ImageKind, path: impl Into<PathBuf>) -> Task<Loaded> {
        let path = path.into();
        if !self.wants(kind, &path) {
            return Task::none();
        }
        self.pending.insert((kind, path.clone()));
        let engine = engine.clone();
        Task::future(async move {
            let result = match dissent_app::pictures::open_picture(&engine, path.clone()).await {
                Ok(picture) => tokio::task::spawn_blocking(move || decode(&picture.bytes, kind.max_side()))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string())),
                Err(e) => Err(e.to_string()),
            };
            Loaded { kind, path, result }
        })
    }

    /// Like [`ImageCache::load`], with the bytes from `read` (on the blocking pool) instead of the engine's sealed store,
    /// decoded at most `max_side` px on the longest side. For files the caller must check before reading, such as a
    /// downloaded attachment the engine has to confirm it saved.
    pub fn load_from(
        &mut self,
        kind: ImageKind,
        path: impl Into<PathBuf>,
        max_side: u32,
        read: impl FnOnce(&Path) -> Result<Vec<u8>, String> + Send + 'static,
    ) -> Task<Loaded> {
        let path = path.into();
        if !self.wants(kind, &path) {
            return Task::none();
        }
        self.pending.insert((kind, path.clone()));
        Task::future(async move {
            let at = path.clone();
            let result = tokio::task::spawn_blocking(move || read(&at).and_then(|bytes| decode(&bytes, max_side.min(kind.max_side()))))
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
            Loaded { kind, path, result }
        })
    }

    /// Whether `path` failed to load before (it is not asked for again until [`ImageCache::forget`]).
    pub fn failed(&self, kind: ImageKind, path: &Path) -> bool {
        self.failed.iter().any(|(k, p)| *k == kind && p == path)
    }

    /// Keeps a finished load (or remembers that it failed).
    pub fn on_loaded(&mut self, loaded: Loaded) {
        let key = (loaded.kind, loaded.path);
        self.pending.remove(&key);
        match loaded.result {
            Ok(decoded) => {
                let bytes = decoded.bytes();
                self.lru_mut(key.0).insert(key.1, decoded.handle, bytes);
            }
            Err(e) => {
                tracing::debug!(path = %key.1.display(), error = %e, "picture did not load");
                if self.failed.len() == limits::FAILED_IMAGES {
                    self.failed.pop_front();
                }
                self.failed.push_back(key);
            }
        }
    }

    /// Drops a path (its file changed): the next `load` reads it again.
    pub fn forget(&mut self, path: &Path) {
        for kind in [ImageKind::Picture, ImageKind::Avatar] {
            self.lru_mut(kind).remove(path);
        }
        self.decorations.forget(path);
        self.failed.retain(|(_, p)| p != path);
    }
}

/// Decodes `bytes` to RGBA, scaled down so the longest side is at most `max_side`. A GIF decodes to its first frame.
pub fn decode(bytes: &[u8], max_side: u32) -> Result<Decoded, String> {
    let mut img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    if img.width() > max_side || img.height() > max_side {
        img = img.thumbnail(max_side, max_side);
    }
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(Decoded { handle: Handle::from_rgba(width, height, rgba.into_raw()), width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle() -> Handle {
        Handle::from_rgba(1, 1, vec![0; 4])
    }

    #[test]
    fn the_budget_is_never_exceeded_and_the_oldest_go_first() {
        let mut lru = ByteLru::new(100);
        for i in 0..10 {
            assert!(lru.insert(i, handle(), 30));
            assert!(lru.used() <= 100, "used {} after {i}", lru.used());
        }
        assert_eq!(lru.len(), 3);
        assert!(lru.contains(&9) && lru.contains(&8) && lru.contains(&7) && !lru.contains(&6));
    }

    #[test]
    fn drawing_an_entry_keeps_it() {
        let mut lru = ByteLru::new(90);
        lru.insert("a", handle(), 30);
        lru.insert("b", handle(), 30);
        lru.insert("c", handle(), 30);
        assert!(lru.get("a").is_some(), "a is on screen");
        lru.insert("d", handle(), 30);
        assert!(lru.contains("a") && !lru.contains("b"), "b, the least recently drawn, is evicted");
    }

    #[test]
    fn one_large_insert_evicts_as_many_as_it_needs_and_an_oversized_one_is_refused() {
        let mut lru = ByteLru::new(100);
        for k in 0..5 {
            lru.insert(k, handle(), 20);
        }
        assert!(lru.insert(99, handle(), 70));
        assert_eq!((lru.len(), lru.used()), (2, 90));
        assert!(!lru.insert(100, handle(), 101), "larger than the whole budget");
        assert!(!lru.contains(&100) && lru.used() == 90);
    }

    #[test]
    fn replacing_a_key_does_not_count_it_twice() {
        let mut lru = ByteLru::new(100);
        lru.insert("a", handle(), 60);
        lru.insert("a", handle(), 60);
        assert_eq!((lru.len(), lru.used()), (1, 60));
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn decoding_scales_down_to_the_kind_and_keeps_the_aspect() {
        let d = decode(&png(640, 320), ImageKind::Avatar.max_side()).unwrap();
        assert_eq!((d.width, d.height), (160, 80));
        assert_eq!(d.bytes(), 160 * 80 * 4);
        let small = decode(&png(20, 10), ImageKind::Picture.max_side()).unwrap();
        assert_eq!((small.width, small.height), (20, 10), "small pictures are not scaled up");
        assert!(decode(b"not a picture", 100).is_err());
    }

    #[test]
    fn kinds_are_budgeted_apart_and_failures_are_remembered() {
        let mut cache = ImageCache::with_budgets(1000, 100);
        let ok = |kind, path: &str, side| Loaded {
            kind,
            path: path.into(),
            result: decode(&png(side, side), u32::MAX),
        };
        cache.on_loaded(ok(ImageKind::Avatar, "a1", 4)); // 64 bytes
        cache.on_loaded(ok(ImageKind::Avatar, "a2", 4)); // evicts a1
        cache.on_loaded(ok(ImageKind::Picture, "p1", 10)); // 400 bytes, its own budget
        assert!(cache.get(ImageKind::Avatar, Path::new("a2")).is_some());
        assert!(cache.get(ImageKind::Avatar, Path::new("a1")).is_none());
        assert!(cache.get(ImageKind::Picture, Path::new("p1")).is_some());
        assert_eq!((cache.used(ImageKind::Avatar), cache.used(ImageKind::Picture)), (64, 400));

        cache.on_loaded(Loaded { kind: ImageKind::Picture, path: "bad".into(), result: Err("nope".into()) });
        assert!(!cache.wants(ImageKind::Picture, Path::new("bad")), "a failed path is not retried");
        assert!(!cache.wants(ImageKind::Picture, Path::new("p1")), "a cached path is not reloaded");
        assert!(cache.wants(ImageKind::Picture, Path::new("new")));
        cache.forget(Path::new("bad"));
        assert!(cache.wants(ImageKind::Picture, Path::new("bad")), "forget clears the failure");
    }

    #[test]
    fn failures_are_bounded() {
        let mut cache = ImageCache::new();
        for i in 0..(limits::FAILED_IMAGES + 50) {
            cache.on_loaded(Loaded { kind: ImageKind::Avatar, path: format!("f{i}").into(), result: Err(String::new()) });
        }
        assert_eq!(cache.failed.len(), limits::FAILED_IMAGES);
        assert!(cache.wants(ImageKind::Avatar, Path::new("f0")), "the oldest failure was dropped");
    }
}
