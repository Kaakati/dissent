//! Copying a secret (the recovery phrase) with the OS clipboard's own privacy marks: on Windows the entry is kept out of
//! clipboard history (Win+V) and cloud clipboard sync, on macOS it carries the `org.nspasteboard.ConcealedType` marker
//! that clipboard managers skip, and on Linux the `x-kde-passwordManagerHint` that desktop clipboard managers skip.
//! [`SecretClipboard::copy_secret_for`] clears it again after a while (60 s in the app, [`CLEAR_AFTER`]), unless
//! something else was copied since.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use arboard::Clipboard;

use crate::error::{AppError, Result};

/// How long a copied secret stays on the clipboard.
pub const CLEAR_AFTER: Duration = Duration::from_secs(60);

/// The clipboard handle. On Linux (X11) the copied text is served by this process for as long as the handle lives, so
/// it is kept rather than dropped after each copy. Clone it freely: clones share the handle.
#[derive(Clone, Default)]
pub struct SecretClipboard(Arc<Mutex<Option<Clipboard>>>);

impl SecretClipboard {
    fn with<T>(&self, run: impl FnOnce(&mut Clipboard) -> std::result::Result<T, arboard::Error>) -> Result<T> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(Clipboard::new().map_err(|e| AppError::Message(format!("the clipboard is not available: {e}")))?);
        }
        let clipboard = guard.as_mut().expect("set above");
        run(clipboard).map_err(|e| AppError::Message(format!("could not use the clipboard: {e}")))
    }

    /// Copies `text` with the platform's "do not keep" marks.
    pub fn copy_secret(&self, text: &str) -> Result<()> {
        if text.is_empty() {
            return Err("nothing to copy".into());
        }
        self.with(|c| write_secret(c, text))
    }

    /// Clears the clipboard if it still holds `text`. Returns whether it did.
    pub fn clear_secret(&self, text: &str) -> Result<bool> {
        self.with(|c| {
            let current = c.get_text().ok();
            if !still_holds(current.as_deref(), text) {
                return Ok(false);
            }
            c.clear().map(|()| true)
        })
    }

    /// Copies `text`, then clears it after `after` if the clipboard still holds it. The timer runs on the tokio runtime
    /// this is called from; the clear itself runs off it. Returns the timer's handle; dropping it does not cancel it.
    pub fn copy_secret_for(&self, text: String, after: Duration) -> Result<tokio::task::JoinHandle<()>> {
        self.copy_secret(&text)?;
        let clipboard = self.clone();
        Ok(tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let cleared = tokio::task::spawn_blocking(move || clipboard.clear_secret(&text)).await;
            match cleared {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => tracing::warn!(error = %e, "could not clear the copied secret"),
                Err(e) => tracing::warn!(error = %e, "the clipboard clear did not run"),
            }
        }))
    }
}

/// Writes `text` with the platform's "do not keep" marks.
fn write_secret(clipboard: &mut Clipboard, text: &str) -> std::result::Result<(), arboard::Error> {
    let set = clipboard.set();
    #[cfg(windows)]
    let set = {
        use arboard::SetExtWindows;
        set.exclude_from_history().exclude_from_cloud()
    };
    #[cfg(target_os = "macos")]
    let set = {
        use arboard::SetExtApple;
        set.exclude_from_history()
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let set = {
        use arboard::SetExtLinux;
        set.exclude_from_history()
    };
    set.text(text)
}

/// Whether the clipboard, holding `current`, still holds the secret and so should be cleared. Something copied since,
/// or a clipboard that cannot be read, is left alone.
fn still_holds(current: Option<&str>, secret: &str) -> bool {
    !secret.is_empty() && current == Some(secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_secret_itself_is_cleared() {
        assert!(still_holds(Some("harbor velvet ocean"), "harbor velvet ocean"));
        assert!(!still_holds(Some("something else"), "harbor velvet ocean"), "a later copy is left alone");
        assert!(!still_holds(None, "harbor velvet ocean"), "an unreadable or empty clipboard is left alone");
        assert!(!still_holds(Some(""), ""), "an empty secret never clears");
    }

    #[test]
    fn nothing_is_copied_for_an_empty_secret() {
        assert!(SecretClipboard::default().copy_secret("").is_err());
    }

    // Uses the real OS clipboard, which CI runners and headless sessions lack, and overwrites what the user copied.
    #[test]
    #[ignore]
    fn a_copied_secret_reads_back_and_clears() {
        let clipboard = SecretClipboard::default();
        clipboard.copy_secret("dissent clipboard test").unwrap();
        assert_eq!(clipboard.with(|c| c.get_text()).unwrap(), "dissent clipboard test");
        assert!(!clipboard.clear_secret("another text").unwrap(), "another text is not cleared");
        assert!(clipboard.clear_secret("dissent clipboard test").unwrap());
        assert!(clipboard.with(|c| c.get_text()).map_or(true, |t| t.is_empty()), "the clipboard is empty after the clear");
    }

    // The real OS clipboard, as above.
    #[tokio::test]
    #[ignore]
    async fn the_timer_clears_the_secret() {
        let clipboard = SecretClipboard::default();
        clipboard.copy_secret_for("dissent timer test".into(), Duration::from_millis(50)).unwrap().await.unwrap();
        assert!(clipboard.with(|c| c.get_text()).map_or(true, |t| t.is_empty()));
    }
}
