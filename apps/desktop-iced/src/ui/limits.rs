//! Every memory and count budget of the UI kit, in one place. A test pins them, so a change is a deliberate one.
//! (The store's budgets live in `store::limits`; these are the kit's own.)

/// Decoded pictures (attachments, thumbnails, banners, link previews) kept as GPU-ready RGBA.
pub const PICTURE_BYTES: usize = 64 * 1024 * 1024;
/// Decoded avatars and server icons.
pub const AVATAR_BYTES: usize = 16 * 1024 * 1024;
/// Longest side a picture is decoded at; larger ones are scaled down on the blocking pool.
pub const PICTURE_MAX_SIDE: u32 = 2048;
/// Longest side an avatar or icon is decoded at: an 80 px avatar on a 2x screen.
pub const AVATAR_MAX_SIDE: u32 = 160;
/// Decoded avatar-decoration stills (one frame each, for every decorated person in a list).
pub const DECORATION_STILL_BYTES: usize = 4 * 1024 * 1024;
/// Decoded moving decorations (every frame, only for people shown large).
pub const DECORATION_MOVING_BYTES: usize = 24 * 1024 * 1024;
/// Most one moving decoration may hold; longer art is decoded smaller until it fits.
pub const DECORATION_ART_BYTES: usize = 8 * 1024 * 1024;
/// Longest side a still is decoded at: a 40 px avatar's 48 px overlay on a 2x screen.
pub const DECORATION_STILL_SIDE: u32 = 96;
/// Longest side moving art is decoded at: an 80 px avatar's 96 px overlay on a 2x screen.
pub const DECORATION_MOVING_SIDE: u32 = 192;
/// The smallest side moving art shrinks to before frames are dropped.
pub const DECORATION_MIN_SIDE: u32 = 64;
/// Most frames kept of one decoration (the engine refuses uploads with more).
pub const DECORATION_FRAMES: usize = 300;
/// Largest source side read (the engine's uploads are at most 512).
pub const DECORATION_SOURCE_SIDE: u32 = 1024;
/// Most memory one source frame may take while it is decoded.
pub const DECORATION_FRAME_ALLOC: u64 = 64 * 1024 * 1024;
// A still fits its budget about a hundred times; three capped loops fit theirs.
const _: () = assert!((DECORATION_STILL_SIDE as usize).pow(2) * 4 * 100 <= DECORATION_STILL_BYTES);
const _: () = assert!(DECORATION_ART_BYTES * 3 <= DECORATION_MOVING_BYTES);
/// Paths that failed to open, remembered so a view does not retry them every frame.
pub const FAILED_IMAGES: usize = 256;
/// Toasts on screen at once; a new one past this drops the oldest.
pub const TOASTS: usize = 8;
/// How long a toast stays (`lib/toasts.ts`: 4.5 s).
pub const TOAST_MS: u64 = 4_500;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_are_pinned() {
        assert_eq!((PICTURE_BYTES, AVATAR_BYTES), (64 << 20, 16 << 20));
        assert_eq!((PICTURE_MAX_SIDE, AVATAR_MAX_SIDE, FAILED_IMAGES), (2048, 160, 256));
        assert_eq!((TOASTS, TOAST_MS), (8, 4_500));
        assert_eq!((DECORATION_STILL_BYTES, DECORATION_MOVING_BYTES, DECORATION_ART_BYTES), (4 << 20, 24 << 20, 8 << 20));
        assert_eq!((DECORATION_STILL_SIDE, DECORATION_MOVING_SIDE, DECORATION_MIN_SIDE, DECORATION_FRAMES), (96, 192, 64, 300));
        // The largest decode of each kind fits its budget many times over.
        assert!((PICTURE_MAX_SIDE as usize).pow(2) * 4 * 3 <= PICTURE_BYTES);
        assert!((AVATAR_MAX_SIDE as usize).pow(2) * 4 * 100 <= AVATAR_BYTES);
    }
}
