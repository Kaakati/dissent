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
        // The largest decode of each kind fits its budget many times over.
        assert!((PICTURE_MAX_SIDE as usize).pow(2) * 4 * 3 <= PICTURE_BYTES);
        assert!((AVATAR_MAX_SIDE as usize).pow(2) * 4 * 100 <= AVATAR_BYTES);
    }
}
