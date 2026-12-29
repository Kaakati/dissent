//! The screen share dialog's model (`call/share-dialog.tsx`, `lib/share-settings.ts`): the source list with its
//! thumbnails, and the quality the share goes out at.

use dissent_core::{ShareSource, ShareTarget};
use iced::widget::image;

pub const BITRATE_MIN: u32 = 1500;
pub const BITRATE_MAX: u32 = 6000;
pub const BITRATE_STEP: u32 = 250;
/// Thumbnails read at once; the rest wait, so a desktop with many windows does not grab them all together.
pub const THUMBS_AT_ONCE: usize = 6;
/// Sources listed at most. A window list longer than this is cut.
pub const MAX_SOURCES: usize = 64;
/// A running share follows the sliders this long after they stop.
pub const SEND_AFTER_MS: u64 = 250;

pub const HEIGHTS: [(u32, &str); 4] = [(720, "720"), (1080, "1080"), (1440, "1440"), (0, "SOURCE")];
pub const RATES: [(u32, &str); 3] = [(15, "15"), (30, "30"), (60, "60")];

/// The tallest picture (0 is the source's own size), the highest frame rate, and the bitrate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { height: 0, fps: 30, kbps: 3000 }
    }
}

/// Better Readability keeps every pixel; Smoother Video gives some up for frame rate.
pub const PRESETS: [(&str, u32, u32); 2] = [("Better Readability", 0, 30), ("Smoother Video", 1080, 60)];

impl Settings {
    pub fn preset(&self) -> &'static str {
        PRESETS.iter().find(|(_, h, f)| *h == self.height && *f == self.fps).map_or("Custom", |p| p.0)
    }

    pub fn with_preset(self, name: &str) -> Self {
        match PRESETS.iter().find(|p| p.0 == name) {
            Some((_, height, fps)) => Self { height: *height, fps: *fps, ..self },
            None => self,
        }
    }

    /// The bitrate held to the engine's range and the slider's steps.
    pub fn with_kbps(self, kbps: u32) -> Self {
        let stepped = (kbps.clamp(BITRATE_MIN, BITRATE_MAX) - BITRATE_MIN + BITRATE_STEP / 2) / BITRATE_STEP * BITRATE_STEP + BITRATE_MIN;
        Self { kbps: stepped.min(BITRATE_MAX), ..self }
    }

    /// "3.0 Mbps", "2.25 Mbps".
    pub fn bitrate_label(&self) -> String {
        let mbps = self.kbps as f64 / 1000.0;
        if self.kbps.is_multiple_of(100) {
            format!("{mbps:.1} Mbps")
        } else {
            format!("{mbps:.2} Mbps")
        }
    }

    /// The engine's arguments: the tallest picture (`None` for the source's size) and the frame rate.
    pub fn quality(&self) -> (Option<u32>, Option<u32>) {
        ((self.height > 0).then_some(self.height), Some(self.fps))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Windows,
    Screens,
}

impl Tab {
    pub fn holds(self, target: &ShareTarget) -> bool {
        matches!((self, target), (Tab::Screens, ShareTarget::Display { .. }) | (Tab::Windows, ShareTarget::Window { .. }))
    }
}

/// The dialog while it is open.
#[derive(Debug)]
pub struct Dialog {
    /// Opened during a share ("Stream settings"): changes apply to the running share.
    pub live: bool,
    pub choosing: bool,
    pub tab: Tab,
    /// `None` while the list is read.
    pub sources: Option<Result<Vec<ShareSource>, String>>,
    /// One per source, in the same order, once read.
    pub thumbs: Vec<Option<image::Handle>>,
    /// Thumbnails asked for so far (they are read in order).
    pub thumbs_asked: usize,
    pub source: Option<ShareSource>,
    pub sound: bool,
    pub sound_available: Option<bool>,
    pub sound_failed: Option<String>,
    /// Bumped on each slider change, so only the last one's delayed send goes out.
    pub send_generation: u64,
}

impl Dialog {
    pub fn new(live: bool, streaming: Option<ShareSource>, sound: bool) -> Self {
        Self {
            live,
            choosing: !live,
            tab: Tab::Screens,
            sources: None,
            thumbs: Vec::new(),
            thumbs_asked: 0,
            source: if live { streaming } else { None },
            sound: live && sound,
            sound_available: None,
            sound_failed: None,
            send_generation: 0,
        }
    }

    pub fn shown(&self) -> Vec<(usize, &ShareSource)> {
        match &self.sources {
            Some(Ok(list)) => list.iter().enumerate().filter(|(_, s)| self.tab.holds(&s.target)).collect(),
            _ => Vec::new(),
        }
    }

    /// The label of a source: the primary display says so.
    pub fn label(source: &ShareSource) -> String {
        if source.primary {
            format!("{} (primary)", source.name)
        } else {
            source.name.clone()
        }
    }
}

/// Decodes standard or URL-safe base64, padded or not; `None` on anything else. The engine sends its own camera's
/// preview this way.
pub fn base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in input.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b'\r' | b'\n' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_better_readability_at_three_mbps() {
        let s = Settings::default();
        assert_eq!(s.preset(), "Better Readability");
        assert_eq!(s.bitrate_label(), "3.0 Mbps");
        assert_eq!(s.quality(), (None, Some(30)));
    }

    #[test]
    fn presets_and_custom() {
        let s = Settings::default().with_preset("Smoother Video");
        assert_eq!((s.height, s.fps), (1080, 60));
        assert_eq!(s.quality(), (Some(1080), Some(60)));
        assert_eq!(Settings { fps: 15, ..s }.preset(), "Custom");
    }

    #[test]
    fn the_bitrate_stays_in_range_and_on_steps() {
        assert_eq!(Settings::default().with_kbps(100).kbps, BITRATE_MIN);
        assert_eq!(Settings::default().with_kbps(9000).kbps, BITRATE_MAX);
        assert_eq!(Settings::default().with_kbps(2260).kbps, 2250);
        assert_eq!(Settings::default().with_kbps(2250).bitrate_label(), "2.25 Mbps");
    }

    #[test]
    fn tabs_split_displays_from_windows() {
        assert!(Tab::Screens.holds(&ShareTarget::Display { id: 1 }));
        assert!(!Tab::Screens.holds(&ShareTarget::Window { id: 1 }));
        assert!(Tab::Windows.holds(&ShareTarget::Window { id: 1 }));
    }

    #[test]
    fn base64_decodes_what_the_engine_sends() {
        assert_eq!(base64("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64("aGVsbG8").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64("/9j/").as_deref(), Some(&[0xff, 0xd8, 0xff][..]));
        assert_eq!(base64("a b"), None);
    }
}
