//! OS integration: what Tauri's plugins did for the webview app, done natively for the Iced app.
//!
//! - [`instance`]: one copy of the default profile; a second launch hands its `dissent://` links to the first.
//! - [`scheme`]: registers this exe as the `dissent://` handler (Windows registry, Linux `.desktop` entry).
//! - [`tray`]: the tray icon and its menu, and what closing the window does.
//! - [`notify`]: desktop notifications, their clicks, and clearing the delivered ones.
//! - [`autostart`]: the "start at login" entry, under the names tauri-plugin-autostart used.
//! - [`hotkey`]: the global push-to-talk key.
//! - [`badge`]: the unread dot on the taskbar button, or the count on the dock icon.
//! - `apple_links` (macOS): `dissent://` links macOS sends the running app as Apple Events.
//!
//! Everything here is a value the app owns, a `Task`, or a `Subscription`; nothing is global except what the OS crates
//! keep themselves (their event channels). OS events reach the app as subscription items, never by polling. See
//! `README.md` beside this file for what `app.rs` calls and when.

#[cfg(target_os = "macos")]
pub mod apple_links;
pub mod autostart;
pub mod badge;
pub mod hotkey;
mod inbox;
pub mod instance;
pub mod notify;
pub mod scheme;
pub mod tray;

use std::path::{Path, PathBuf};

use iced::{window, Task};

pub use inbox::Inbox;

/// The product name the OS shows: tray tooltip, notification title, sign-in entry, link handler.
pub const PRODUCT: &str = "Dissent";

/// Brings a window back: shown, restored from the taskbar and focused. For a tray click, a notification click, a
/// second launch and a `dissent://` link.
pub fn show_window<T: Send + 'static>(id: window::Id) -> Task<T> {
    window::set_mode(id, window::Mode::Windowed)
        .chain(window::minimize(id, false))
        .chain(window::gain_focus(id))
}

/// Hides a window, leaving the app running in the tray.
pub fn hide_window<T: Send + 'static>(id: window::Id) -> Task<T> {
    window::set_mode(id, window::Mode::Hidden)
}

/// Stops a flashing taskbar button. Call it with [`notify::Notifier::clear_delivered`] when the window gains focus.
pub fn stop_attention<T: Send + 'static>(id: window::Id) -> Task<T> {
    window::request_user_attention(id, None)
}

/// This exe, when it may claim OS-wide entries (the `dissent://` handler, the sign-in entry at startup): a release
/// build outside a cargo `target/debug` or `target/release` folder. A dev build never takes the installed app's links.
pub fn installed_exe() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    is_installed_location(&exe).then_some(exe)
}

fn is_installed_location(exe: &Path) -> bool {
    exe.parent().is_some_and(|dir| !dissent_app::badge::in_build_dir(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exe_in_a_cargo_build_folder_is_not_the_installed_app() {
        let sep = std::path::MAIN_SEPARATOR;
        assert!(!is_installed_location(Path::new(&format!("x{sep}target{sep}debug{sep}dissent.exe"))));
        assert!(!is_installed_location(Path::new(&format!("x{sep}target{sep}release{sep}dissent.exe"))));
        assert!(is_installed_location(Path::new(&format!("x{sep}Programs{sep}Dissent{sep}dissent.exe"))));
    }

    #[test]
    fn a_debug_build_never_claims_os_entries() {
        if cfg!(debug_assertions) {
            assert_eq!(installed_exe(), None);
        }
    }
}
