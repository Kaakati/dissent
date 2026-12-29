//! The UI's own preferences, which the web UI kept in `localStorage` (`lib/appearance.ts` `dissent.appearance.v1`,
//! `lib/sound-settings.ts` `dissent.sounds.v1`, `lib/webcodecs.ts` `dissent.hardwareVideo`), plus the native app's
//! light or dark look. The native app keeps them in one sealed file (`apps/desktop-iced/src/areas/settings/prefs.rs`);
//! this is the value and its encoding.
//!
//! Encoding: postcard of [`UiPrefs`] after a version byte. Postcard is not self-describing, so a new field means a new
//! [`VERSION`] and a branch in [`decode`] that reads the old shape; an unknown version or damaged bytes read as the
//! defaults, as a missing `localStorage` entry did.

use serde::{Deserialize, Serialize};

/// The encoding's version byte.
pub const VERSION: u8 = 1;

/// Dark (the web UI's only look) or light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    #[default]
    Dark,
    Light,
}

/// Message density.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Density {
    #[default]
    Cozy,
    Compact,
}

/// What a desktop notification shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotifyContent {
    /// Sender and message.
    Both,
    /// Sender only: the default, since a notification shows on the lock screen and stays in the OS history.
    #[default]
    Sender,
    /// Just "New message".
    Nothing,
}

impl NotifyContent {
    pub const ALL: [NotifyContent; 3] = [NotifyContent::Both, NotifyContent::Sender, NotifyContent::Nothing];

    pub fn label(self) -> &'static str {
        match self {
            NotifyContent::Both => "Sender and message",
            NotifyContent::Sender => "Sender only",
            NotifyContent::Nothing => "Nothing (just “New message”)",
        }
    }
}

/// The message and call sounds (`lib/sound-settings.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sounds {
    /// Play sounds at all.
    pub enabled: bool,
    pub messages: bool,
    pub calls: bool,
    pub ringtone: bool,
    /// 0 to 100.
    pub volume: u8,
    pub content: NotifyContent,
}

impl Default for Sounds {
    fn default() -> Self {
        Self { enabled: true, messages: true, calls: true, ringtone: true, volume: 80, content: NotifyContent::Sender }
    }
}

/// The font scales offered, in percent.
pub const FONT_SCALES: [u16; 3] = [90, 100, 110];
/// The sound volume slider's step.
pub const VOLUME_STEP: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiPrefs {
    pub look: Look,
    pub density: Density,
    /// One of [`FONT_SCALES`].
    pub font_scale: u16,
    pub sounds: Sounds,
    /// Cameras decoded on the GPU (the web UI's WebCodecs opt-in). Off by default.
    pub hardware_video: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self { look: Look::Dark, density: Density::Cozy, font_scale: 100, sounds: Sounds::default(), hardware_video: false }
    }
}

impl UiPrefs {
    /// Values from a file or a page brought into range: a scale that is not offered is 100 %, a volume over 100 is 100.
    pub fn normalized(mut self) -> Self {
        if !FONT_SCALES.contains(&self.font_scale) {
            self.font_scale = 100;
        }
        self.sounds.volume = self.sounds.volume.min(100);
        self
    }

    /// The font scale as the window's scale factor.
    pub fn scale_factor(&self) -> f32 {
        f32::from(self.normalized().font_scale) / 100.0
    }
}

/// The bytes stored for `prefs`.
pub fn encode(prefs: &UiPrefs) -> Vec<u8> {
    let mut out = vec![VERSION];
    // Serialising a plain struct of enums, bools and integers into a Vec cannot fail.
    out.extend(postcard::to_allocvec(&prefs.normalized()).unwrap_or_default());
    out
}

/// The preferences in `bytes`, or the defaults for an unknown version or damaged bytes.
pub fn decode(bytes: &[u8]) -> UiPrefs {
    match bytes.split_first() {
        Some((&VERSION, body)) => postcard::from_bytes::<UiPrefs>(body).map(UiPrefs::normalized).unwrap_or_default(),
        _ => UiPrefs::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_web_uis() {
        let p = UiPrefs::default();
        assert_eq!((p.look, p.density, p.font_scale, p.hardware_video), (Look::Dark, Density::Cozy, 100, false));
        assert_eq!(p.sounds, Sounds { enabled: true, messages: true, calls: true, ringtone: true, volume: 80, content: NotifyContent::Sender });
    }

    #[test]
    fn prefs_round_trip_and_damage_reads_as_defaults() {
        let p = UiPrefs {
            look: Look::Light,
            density: Density::Compact,
            font_scale: 110,
            sounds: Sounds { enabled: false, volume: 35, content: NotifyContent::Both, ..Sounds::default() },
            hardware_video: true,
        };
        let bytes = encode(&p);
        assert_eq!(bytes[0], VERSION);
        assert_eq!(decode(&bytes), p);
        assert_eq!(decode(&[]), UiPrefs::default());
        assert_eq!(decode(&[VERSION, 9, 9]), UiPrefs::default());
        assert_eq!(decode(&[VERSION + 1]), UiPrefs::default(), "a newer version reads as the defaults");
    }

    #[test]
    fn out_of_range_values_are_brought_back() {
        let p = UiPrefs { font_scale: 75, sounds: Sounds { volume: 250, ..Sounds::default() }, ..UiPrefs::default() };
        let n = decode(&encode(&p));
        assert_eq!((n.font_scale, n.sounds.volume), (100, 100));
        assert!((UiPrefs { font_scale: 90, ..UiPrefs::default() }.scale_factor() - 0.9).abs() < 1e-6);
    }
}
