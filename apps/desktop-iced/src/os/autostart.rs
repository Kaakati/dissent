//! "Start at login", under the names tauri-plugin-autostart gave it, so a setting made in the Tauri app keeps working:
//! the app name is [`super::PRODUCT`] (`Dissent`), the argument is `--background`, and the entry is
//!
//! - Windows: the `Dissent` value under `HKCU` (or `HKLM` when allowed) `Software\Microsoft\Windows\CurrentVersion\Run`,
//!   `<exe> --background`, plus its `StartupApproved\Run` flag;
//! - macOS: `~/Library/LaunchAgents/Dissent.plist` (a launch agent, label `Dissent`) running the exe;
//! - Linux: `~/.config/autostart/Dissent.desktop`, running `$APPIMAGE` when set, else the exe.
//!
//! Only the default profile offers it (`dissent_app::shell_settings::start_at_login_note`).

use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use dissent_app::shell_settings::BACKGROUND_ARG;

/// The sign-in entry for this exe.
pub fn launcher() -> Result<AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let exe = exe.canonicalize().unwrap_or(exe);
    let appimage = std::env::var("APPIMAGE").ok();
    launcher_for(super::PRODUCT, &exe.display().to_string(), appimage.as_deref())
}

/// The entry for `name` starting `exe` (or, on Linux, `appimage` when the app runs from one) with `--background`.
fn launcher_for(name: &str, exe: &str, appimage: Option<&str>) -> Result<AutoLaunch, String> {
    let path = if cfg!(target_os = "linux") { appimage.unwrap_or(exe) } else { exe };
    let mut builder = AutoLaunchBuilder::new();
    builder
        .set_app_name(name)
        .set_app_path(path)
        .set_args(&[BACKGROUND_ARG])
        .set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent);
    builder.build().map_err(|e| e.to_string())
}

/// Adds or removes the sign-in entry. Pass it to `Services::apply_shell` as its `set_start_at_login`. It touches the
/// registry or a file, so call `apply_shell` off the UI thread.
pub fn set_start_at_login(on: bool) -> dissent_app::Result<()> {
    let entry = launcher().map_err(dissent_app::AppError::Message)?;
    let result = if on { entry.enable() } else { entry.disable() };
    result.map_err(|e| dissent_app::AppError::Message(e.to_string()))
}

/// At startup, with "start at login" saved as on: points the entry at this exe again, so it follows the app after an
/// update moved it (the Tauri build's exe, say). Only the installed app does this; a dev build leaves the entry alone.
/// Off the UI thread.
pub fn repoint(saved_on: bool) {
    if !saved_on || super::installed_exe().is_none() {
        return;
    }
    if let Err(e) = launcher().and_then(|entry| entry.enable().map_err(|e| e.to_string())) {
        tracing::warn!(error = %e, "could not update the start at login entry");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_uses_the_tauri_plugins_name_and_argument() {
        let entry = launcher_for("Dissent", "/opt/Dissent/dissent", None).unwrap();
        assert_eq!(entry.get_app_name(), "Dissent");
        assert_eq!(entry.get_app_path(), "/opt/Dissent/dissent");
        assert_eq!(entry.get_args(), ["--background"]);
        assert_eq!(super::super::PRODUCT, "Dissent", "renaming it would orphan existing sign-in entries");
    }

    #[test]
    fn an_appimage_is_started_instead_of_its_mounted_exe_on_linux() {
        let entry = launcher_for("Dissent", "/tmp/.mount_x/dissent", Some("/home/a/Dissent.AppImage")).unwrap();
        let want = if cfg!(target_os = "linux") { "/home/a/Dissent.AppImage" } else { "/tmp/.mount_x/dissent" };
        assert_eq!(entry.get_app_path(), want);
    }

    /// Adds and removes a real entry under a test name. Never touches `Dissent`.
    #[test]
    #[ignore = "writes a sign-in entry for this user"]
    fn a_test_entry_can_be_added_and_removed() {
        let entry = launcher_for(&format!("DissentOsTest{}", std::process::id()), "/nonexistent/dissent-test", None).unwrap();
        entry.enable().unwrap();
        assert!(entry.is_enabled().unwrap());
        entry.disable().unwrap();
        assert!(!entry.is_enabled().unwrap());
    }
}
