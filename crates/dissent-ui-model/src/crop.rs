//! Cropping a chosen picture to what the engine takes (`settings/avatar-editor.tsx`): a square for an avatar, 16:9
//! for a banner, centred, at the largest size the source allows. The editor's pan, zoom and rotation start from this
//! crop.

/// A crop in source pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// An avatar's side, in pixels.
pub const AVATAR_SIDE: u32 = 256;
/// A banner's size, in pixels.
pub const BANNER_W: u32 = 960;
pub const BANNER_H: u32 = 540;
/// What the engine takes: an avatar of at most 256 KB, a banner of 512 KB, an animated banner of 2 MB.
pub const AVATAR_MAX_BYTES: usize = 256 * 1024;
pub const BANNER_MAX_BYTES: usize = 512 * 1024;
pub const ANIMATED_BANNER_MAX_BYTES: usize = 2 * 1024 * 1024;
/// A decoration upload's limit.
pub const DECORATION_MAX_BYTES: usize = 2 * 1024 * 1024;

/// The largest centred crop of a `width` x `height` picture with the aspect `aw:ah`.
pub fn centred(width: u32, height: u32, aw: u32, ah: u32) -> Rect {
    if width == 0 || height == 0 || aw == 0 || ah == 0 {
        return Rect { x: 0, y: 0, w: width, h: height };
    }
    // Widest crop that fits: limited by the width or by the height.
    let (w, h) = if u64::from(width) * u64::from(ah) > u64::from(height) * u64::from(aw) {
        ((u64::from(height) * u64::from(aw) / u64::from(ah)) as u32, height)
    } else {
        (width, (u64::from(width) * u64::from(ah) / u64::from(aw)) as u32)
    };
    let (w, h) = (w.max(1), h.max(1));
    Rect { x: (width - w) / 2, y: (height - h) / 2, w, h }
}

/// The output sides to try, largest first, until the encoded picture is under the engine's limit.
pub fn sizes(full_w: u32, full_h: u32) -> [(u32, u32); 4] {
    [(full_w, full_h), (full_w * 3 / 4, full_h * 3 / 4), (full_w / 2, full_h / 2), (full_w / 4, full_h / 4)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_is_taken_from_the_middle_of_a_wide_or_tall_picture() {
        assert_eq!(centred(400, 200, 1, 1), Rect { x: 100, y: 0, w: 200, h: 200 });
        assert_eq!(centred(200, 500, 1, 1), Rect { x: 0, y: 150, w: 200, h: 200 });
        assert_eq!(centred(256, 256, 1, 1), Rect { x: 0, y: 0, w: 256, h: 256 });
    }

    #[test]
    fn a_banner_is_sixteen_by_nine() {
        assert_eq!(centred(1920, 1920, 16, 9), Rect { x: 0, y: 420, w: 1920, h: 1080 });
        assert_eq!(centred(3200, 900, 16, 9), Rect { x: 800, y: 0, w: 1600, h: 900 });
        assert_eq!(centred(0, 10, 16, 9), Rect { x: 0, y: 0, w: 0, h: 10 });
        assert_eq!(sizes(BANNER_W, BANNER_H)[2], (480, 270));
    }
}
