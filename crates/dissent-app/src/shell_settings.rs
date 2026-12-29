//! Desktop shell settings: whether closing the window keeps Dissent running in the tray, whether it opens at sign-in,
//! and whether desktop notifications are muted. Saved as `shell.json` in the data folder, beside the network settings.
//! A missing or unreadable file gives the defaults, which are all off.
//!
//! [`ShellState`] is the shared copy the window's close handler, the tray and the settings page read. A change is
//! applied in one place: the sign-in entry first (by the caller's OS hook), then the saved file, then the engine.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Result};
use crate::profile::Mode;

const FILE: &str = "shell.json";
const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
/// The argument the sign-in entry passes, so a start at login stays in the tray when "keep running" is on.
pub const BACKGROUND_ARG: &str = "--background";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellSettings {
    /// Closing the window hides it, and the engine keeps running in the tray.
    pub keep_running: bool,
    /// Dissent opens when the user signs in. Only the installed app offers this.
    pub start_at_login: bool,
    /// Desktop notifications for new messages are off. Sounds are not affected.
    pub notifications_muted: bool,
    /// The "still running in the tray" notice has been shown once.
    pub tray_notice_shown: bool,
    /// Emoticons such as `:D` are sent as typed, not converted to emoji. Off by default, so they convert.
    pub emoticons_as_text: bool,
    /// Photos and videos are sent with their location and camera details. Off by default, so they are removed.
    pub keep_photo_metadata: bool,
    /// A website handle check the system resolver cannot answer is asked again of Cloudflare's public resolver.
    /// Off by default, so only the resolver the user already uses learns which domains are checked.
    pub dns_public_fallback: bool,
}

/// Why "start at login" is not offered in `mode`, for the settings page. `None` when it is offered. A portable build
/// runs from a folder that may be on a USB stick, so it never registers itself at sign-in. Dev and custom profiles run
/// from a build that is not installed, so they are not offered it either.
pub fn start_at_login_note(mode: Mode) -> Option<&'static str> {
    match mode {
        Mode::Default => None,
        Mode::Portable => Some("Portable builds don't open at sign-in. The app runs from a folder that may be on a USB stick."),
        _ => Some("Start at login is set up by the installed app."),
    }
}

/// The saved settings, or the defaults when the file is missing or cannot be read. A byte-order mark, which some
/// editors write, is skipped.
pub fn load(data_dir: &Path) -> ShellSettings {
    std::fs::read(data_dir.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(bytes.strip_prefix(BOM).unwrap_or(&bytes)).ok())
        .unwrap_or_default()
}

/// Writes the settings through a temporary file, so a crash never leaves half a file.
pub fn save(data_dir: &Path, settings: &ShellSettings) -> io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let bytes = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;
    let tmp = data_dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, data_dir.join(FILE))
}

/// Whether this launch came from the sign-in entry, which starts minimised to the tray.
pub fn launched_in_background() -> bool {
    std::env::args().any(|arg| arg == BACKGROUND_ARG)
}

/// The shell settings, shared by the window's close handler, the tray and the settings page.
pub struct ShellState {
    settings: Mutex<ShellSettings>,
    data_dir: PathBuf,
    login_note: Option<&'static str>,
}

/// What the settings page shows. `start_at_login_available` says whether the toggle can be used in this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ShellView {
    pub keep_running: bool,
    pub start_at_login: bool,
    pub start_at_login_available: bool,
    /// Why start at login is not offered, when it is not. `None` when it is.
    pub start_at_login_note: Option<&'static str>,
    pub notifications_muted: bool,
    pub emoticons_as_text: bool,
    pub keep_photo_metadata: bool,
    pub dns_public_fallback: bool,
}

/// A change from the settings page or the tray. `None` leaves a setting as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ShellSettingsInput {
    pub keep_running: bool,
    pub start_at_login: bool,
    pub notifications_muted: bool,
    #[serde(default)]
    pub emoticons_as_text: Option<bool>,
    #[serde(default)]
    pub keep_photo_metadata: Option<bool>,
    #[serde(default)]
    pub dns_public_fallback: Option<bool>,
}

impl ShellState {
    pub fn new(data_dir: &Path, mode: Mode) -> Self {
        Self {
            settings: Mutex::new(load(data_dir)),
            data_dir: data_dir.to_path_buf(),
            login_note: start_at_login_note(mode),
        }
    }

    pub fn get(&self) -> ShellSettings {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn view(&self) -> ShellView {
        let settings = self.get();
        ShellView {
            keep_running: settings.keep_running,
            start_at_login: settings.start_at_login,
            start_at_login_available: self.login_note.is_none(),
            start_at_login_note: self.login_note,
            notifications_muted: settings.notifications_muted,
            emoticons_as_text: settings.emoticons_as_text,
            keep_photo_metadata: settings.keep_photo_metadata,
            dns_public_fallback: settings.dns_public_fallback,
        }
    }

    /// Records that the "still running in the tray" notice has been shown, so it is shown only once.
    pub fn mark_tray_notice_shown(&self) -> Result<()> {
        self.update(|s| s.tray_notice_shown = true).map(|_| ())
    }

    /// Changes the settings and saves them. Returns the new settings. The memory copy changes only when the save does.
    fn update(&self, change: impl FnOnce(&mut ShellSettings)) -> Result<ShellSettings> {
        let mut guard = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = *guard;
        change(&mut next);
        save(&self.data_dir, &next).map_err(|e| AppError::Message(format!("could not save the desktop settings: {e}")))?;
        *guard = next;
        Ok(next)
    }

    /// Applies a whole change. `set_start_at_login` registers or removes the OS sign-in entry (with
    /// [`BACKGROUND_ARG`]); it runs first and only when that setting changes, and a refusal leaves the saved settings
    /// as they were. The caller then tells the engine (see [`crate::Services::apply_shell`]) and updates the tray.
    pub fn apply(
        &self,
        input: ShellSettingsInput,
        set_start_at_login: impl FnOnce(bool) -> Result<()>,
    ) -> Result<ShellView> {
        if input.start_at_login && self.login_note.is_some() {
            return Err("start at login is not available in this build".into());
        }
        if input.start_at_login != self.get().start_at_login {
            set_start_at_login(input.start_at_login)
                .map_err(|e| AppError::Message(format!("could not change start at login: {e}")))?;
        }
        self.update(|s| {
            s.keep_running = input.keep_running;
            s.start_at_login = input.start_at_login;
            s.notifications_muted = input.notifications_muted;
            if let Some(as_text) = input.emoticons_as_text {
                s.emoticons_as_text = as_text;
            }
            if let Some(keep) = input.keep_photo_metadata {
                s.keep_photo_metadata = keep;
            }
            if let Some(public) = input.dns_public_fallback {
                s.dns_public_fallback = public;
            }
        })?;
        Ok(self.view())
    }

    /// The input that changes only notification muting, as the tray's toggle does.
    pub fn muted_input(&self, muted: bool) -> ShellSettingsInput {
        let current = self.get();
        ShellSettingsInput {
            keep_running: current.keep_running,
            start_at_login: current.start_at_login,
            notifications_muted: muted,
            ..ShellSettingsInput::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dissent-shell-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn everything_is_off_until_the_user_turns_it_on() {
        let dir = scratch("defaults");
        assert_eq!(load(&dir), ShellSettings::default());
        assert!(!load(&dir).keep_photo_metadata, "photo details are removed unless the user keeps them");
        assert!(!load(&dir).dns_public_fallback, "handle checks ask only the system resolver unless turned on");
        assert!(!load(&dir).keep_running && !load(&dir).start_at_login && !load(&dir).notifications_muted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_from_before_the_photo_setting_removes_photo_details() {
        let dir = scratch("older");
        std::fs::write(dir.join(FILE), br#"{"keep_running":true,"emoticons_as_text":true}"#).unwrap();
        let loaded = load(&dir);
        assert!(loaded.keep_running && loaded.emoticons_as_text && !loaded.keep_photo_metadata);
        assert!(!loaded.dns_public_fallback);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_settings_come_back_unchanged() {
        let dir = scratch("roundtrip");
        let saved = ShellSettings {
            keep_running: true,
            start_at_login: true,
            notifications_muted: true,
            tray_notice_shown: true,
            emoticons_as_text: true,
            keep_photo_metadata: true,
            dns_public_fallback: true,
        };
        save(&dir, &saved).unwrap();
        assert_eq!(load(&dir), saved);
        assert!(!dir.join("shell.json.tmp").exists(), "the temporary file is renamed away");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_from_before_the_emoticon_setting_converts_emoticons() {
        let dir = scratch("emoticons");
        std::fs::write(dir.join(FILE), br#"{"keep_running": true, "start_at_login": false, "notifications_muted": false, "tray_notice_shown": true}"#).unwrap();
        let loaded = load(&dir);
        assert!(loaded.keep_running && !loaded.emoticons_as_text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_gives_the_defaults_rather_than_an_error() {
        let dir = scratch("damaged");
        std::fs::write(dir.join(FILE), b"{ not json").unwrap();
        assert_eq!(load(&dir), ShellSettings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_byte_order_mark_from_an_editor_is_skipped() {
        let dir = scratch("bom");
        std::fs::write(dir.join(FILE), b"\xEF\xBB\xBF{\"keep_running\": true}").unwrap();
        assert!(load(&dir).keep_running);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_from_before_a_field_existed_keeps_the_rest() {
        let dir = scratch("partial");
        std::fs::write(dir.join(FILE), br#"{"keep_running": true}"#).unwrap();
        let loaded = load(&dir);
        assert!(loaded.keep_running);
        assert!(!loaded.start_at_login && !loaded.notifications_muted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_saves_and_a_refused_sign_in_entry_leaves_the_settings_as_they_were() {
        let dir = scratch("apply");
        let state = ShellState::new(&dir, Mode::Default);
        let on = ShellSettingsInput { keep_running: true, start_at_login: true, keep_photo_metadata: Some(true), ..Default::default() };
        let refused = state.apply(on, |_| Err("denied".into())).unwrap_err().to_string();
        assert!(refused.contains("could not change start at login") && refused.contains("denied"), "{refused}");
        assert_eq!(load(&dir), ShellSettings::default(), "nothing was saved");
        let mut asked = None;
        let view = state.apply(on, |want| { asked = Some(want); Ok(()) }).unwrap();
        assert_eq!(asked, Some(true));
        assert!(view.keep_running && view.start_at_login && view.keep_photo_metadata);
        assert_eq!(load(&dir), state.get());
        // The tray's mute keeps everything else, and the sign-in entry is not touched when it does not change.
        let muted = state.apply(state.muted_input(true), |_| panic!("not asked")).unwrap();
        assert!(muted.notifications_muted && muted.keep_photo_metadata && muted.start_at_login);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_build_without_start_at_login_refuses_it() {
        let dir = scratch("nologin");
        let state = ShellState::new(&dir, Mode::Portable);
        let input = ShellSettingsInput { start_at_login: true, ..Default::default() };
        assert!(state.apply(input, |_| Ok(())).is_err());
        assert!(!state.view().start_at_login_available && state.view().start_at_login_note.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_at_login_is_offered_only_by_the_installed_app() {
        assert_eq!(start_at_login_note(Mode::Default), None);
        assert!(start_at_login_note(Mode::Portable).is_some_and(|note| note.contains("USB stick")));
        assert!(start_at_login_note(Mode::Custom).is_some());
        assert!(start_at_login_note(Mode::Installed).is_some());
    }
}
