//! Pictures in messages: downloaded image attachments, sealed thumbnails and link-preview pictures, through the kit's
//! [`ImageCache`] (blocking pool, byte budget, least recently drawn first out). What the chat adds is where the bytes
//! come from: a sealed picture opens through the engine, and a saved file is read only after the engine confirms it
//! saved that file (`dissent_app::attachments::validate_saved`), so a message cannot make the app read any path.

use std::path::{Path, PathBuf};

use dissent_core::Engine;
use iced::widget::image::Handle;
use iced::Task;

pub use crate::ui::images::Loaded;
use crate::ui::{ImageCache, ImageKind};

/// Decoded message pictures kept in memory.
pub const BUDGET_BYTES: usize = crate::ui::limits::PICTURE_BYTES;
/// The longest side a picture is decoded at: the widest a message shows one.
pub const MAX_SIDE: u32 = 800;

/// Where a picture comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A sealed picture the engine keeps (a thumbnail, a link preview's picture): opened through the engine.
    Sealed(PathBuf),
    /// A file Dissent saved (a downloaded attachment, or one this device shared): read only after the engine confirms
    /// it saved that file.
    Saved(PathBuf),
}

impl Source {
    pub fn path(&self) -> &Path {
        match self {
            Self::Sealed(p) | Self::Saved(p) => p,
        }
    }
}

pub struct Pictures {
    cache: ImageCache,
}

impl Default for Pictures {
    fn default() -> Self {
        Self { cache: ImageCache::with_budgets(BUDGET_BYTES, 0) }
    }
}

impl Pictures {
    pub fn get(&self, source: &Source) -> Option<&Handle> {
        self.cache.get(ImageKind::Picture, source.path())
    }

    /// Pictures that could not be opened: the card shows instead, and they are not asked for again.
    pub fn is_broken(&self, source: &Source) -> bool {
        self.cache.failed(ImageKind::Picture, source.path())
    }

    pub fn used(&self) -> usize {
        self.cache.used(ImageKind::Picture)
    }

    /// Starts reading `source` unless it is here, coming, or broken.
    pub fn load(&mut self, engine: &Engine, source: Source) -> Option<Task<Loaded>> {
        if !self.cache.wants(ImageKind::Picture, source.path()) {
            return None;
        }
        let engine = engine.clone();
        let sealed = matches!(source, Source::Sealed(_));
        Some(self.cache.load_from(ImageKind::Picture, source.path(), MAX_SIDE, move |path| read(&engine, path, sealed)))
    }

    pub fn on_loaded(&mut self, loaded: Loaded) {
        self.cache.on_loaded(loaded);
    }
}

fn read(engine: &Engine, path: &Path, sealed: bool) -> Result<Vec<u8>, String> {
    if sealed {
        return Ok(dissent_app::pictures::open_picture_blocking(engine, path).map_err(|e| e.to_string())?.bytes);
    }
    let real = dissent_app::attachments::validate_saved(&engine.saved_files(), path).map_err(|e| e.to_string())?;
    std::fs::read(real).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn pictures_decode_at_display_size() {
        let d = crate::ui::images::decode(&png(2000, 1000), MAX_SIDE).unwrap();
        assert_eq!(d.bytes(), (MAX_SIDE * MAX_SIDE / 2 * 4) as usize);
        assert!(crate::ui::images::decode(b"not a picture", MAX_SIDE).is_err());
    }

    #[test]
    fn a_picture_that_fails_is_broken_and_not_asked_for_again() {
        let mut p = Pictures::default();
        let s = Source::Saved(PathBuf::from("gone.png"));
        p.on_loaded(Loaded { kind: ImageKind::Picture, path: s.path().to_path_buf(), result: Err("no".into()) });
        assert!(p.is_broken(&s));
        assert!(p.get(&s).is_none());
    }
}
