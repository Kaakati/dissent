//! The `dissent://` handler, registered the way tauri-plugin-deep-link's `register_all` did, so the entries the Tauri
//! app wrote are the same ones this app rewrites:
//!
//! - Windows: `HKCU\Software\Classes\dissent` with `(default) = "URL:chat.dissent.desktop protocol"`,
//!   `URL Protocol = ""`, `DefaultIcon = "<exe>,0"` and `shell\open\command = "\"<exe>\" \"%1\""`. Written only when the
//!   command does not already start this exe.
//! - Linux: `<XDG data dir>/applications/<exe name>-handler.desktop` with `MimeType=x-scheme-handler/dissent;` and
//!   `Exec="<exe or $APPIMAGE>" %u`, then `update-desktop-database` and `xdg-mime default`.
//! - macOS: nothing at run time. The bundle's `Info.plist` declares `CFBundleURLTypes`; links reach the app as an
//!   Apple Event, which [`super::apple_links`] handles (winit 0.30 does not pass it on).
//!
//! Only the installed default profile registers ([`super::installed_exe`]); a dev build never takes the installed
//! app's links. The OS starts the app with the link as an argument, which [`super::instance::claim`] reads.

use dissent_app::deep_link::SCHEME;

/// What [`register`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Registration {
    /// This exe was already the handler.
    Unchanged,
    /// The handler now starts this exe.
    Registered,
    /// A dev build, or a platform that registers at install time: nothing was touched.
    Skipped,
}

/// Makes this exe the `dissent://` handler. Call it once after startup, for the default profile only; it runs
/// commands and touches the registry, so run it off the UI thread (`Task::perform` over `spawn_blocking`).
pub fn register() -> Result<Registration, String> {
    let Some(exe) = super::installed_exe() else {
        return Ok(Registration::Skipped);
    };
    register_exe(SCHEME, &exe)
}

#[cfg(windows)]
fn register_exe(scheme: &str, exe: &std::path::Path) -> Result<Registration, String> {
    windows_impl::register(scheme, &strip_verbatim(&exe.display().to_string())).map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
fn register_exe(scheme: &str, exe: &std::path::Path) -> Result<Registration, String> {
    linux_impl::register(scheme, exe).map_err(|e| e.to_string())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn register_exe(_scheme: &str, _exe: &std::path::Path) -> Result<Registration, String> {
    Ok(Registration::Skipped)
}

/// `\\?\C:\x` as `C:\x`, as `dunce::simplified` gave the plugin. Explorer cannot start a verbatim path.
#[cfg(any(windows, test))]
fn strip_verbatim(path: &str) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        _ => path.to_string(),
    }
}

/// The `shell\open\command` value: the exe, quoted, with the link as its one argument.
#[cfg(any(windows, test))]
fn open_command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

#[cfg(windows)]
mod windows_impl {
    use super::{open_command, Registration};
    use dissent_app::profile::IDENTIFIER;
    use windows_registry::CURRENT_USER;

    pub(super) fn key(scheme: &str) -> String {
        format!("Software\\Classes\\{scheme}")
    }

    pub(super) fn register(scheme: &str, exe: &str) -> windows_registry::Result<Registration> {
        let base = key(scheme);
        let command = open_command(exe);
        let current = CURRENT_USER.open(format!("{base}\\shell\\open\\command")).and_then(|k| k.get_string(""));
        if current.as_deref() == Ok(command.as_str()) {
            return Ok(Registration::Unchanged);
        }
        let root = CURRENT_USER.create(&base)?;
        root.set_string("", format!("URL:{IDENTIFIER} protocol"))?;
        root.set_string("URL Protocol", "")?;
        CURRENT_USER.create(format!("{base}\\DefaultIcon"))?.set_string("", format!("{exe},0"))?;
        CURRENT_USER.create(format!("{base}\\shell\\open\\command"))?.set_string("", command)?;
        Ok(Registration::Registered)
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use std::io;
    use std::path::Path;
    use std::process::Command;

    use super::{desktop_entry, Registration};

    pub(super) fn register(scheme: &str, exe: &Path) -> io::Result<Registration> {
        let file_name = format!(
            "{}-handler.desktop",
            exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "dissent".into())
        );
        let exec = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).unwrap_or_else(|| exe.to_path_buf());
        let exec = format!("\"{}\" %u", exec.display());
        let mime = format!("x-scheme-handler/{scheme}");
        let dir = dirs::data_dir().ok_or_else(|| io::Error::other("no XDG data folder"))?.join("applications");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(&file_name);
        let existing = std::fs::read_to_string(&path).ok();
        let Some(content) = desktop_entry(existing.as_deref(), super::super::PRODUCT, &exec, &mime) else {
            return Ok(Registration::Unchanged);
        };
        std::fs::write(&path, content)?;
        run(Command::new("update-desktop-database").arg(&dir))?;
        run(Command::new("xdg-mime").args(["default", &file_name, &mime]))?;
        Ok(Registration::Registered)
    }

    fn run(command: &mut Command) -> io::Result<()> {
        let name = command.get_program().to_string_lossy().into_owned();
        let status = command.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("{name} failed: {status}")))
        }
    }
}

/// The handler's `.desktop` file: `existing` with `mime` added to `MimeType` and `Exec` set to `exec`, or a new file
/// when there is none. `None` when `existing` already says so. Other lines are kept as they are.
#[cfg(any(target_os = "linux", test))]
fn desktop_entry(existing: Option<&str>, name: &str, exec: &str, mime: &str) -> Option<String> {
    let Some(existing) = existing.filter(|text| text.lines().any(|l| l.trim() == "[Desktop Entry]")) else {
        return Some(format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\nTerminal=false\nMimeType={mime};\nNoDisplay=true\n"
        ));
    };
    let mut lines: Vec<String> = Vec::new();
    let (mut in_entry, mut changed, mut saw_mime, mut saw_exec) = (false, false, false, false);
    let mut entry_end = None;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_entry {
                entry_end = Some(lines.len());
            }
            in_entry = trimmed == "[Desktop Entry]";
        } else if in_entry {
            if let Some(value) = trimmed.strip_prefix("MimeType=") {
                saw_mime = true;
                if !value.split(';').any(|m| m == mime) {
                    let rest: Vec<&str> = value.split(';').filter(|m| !m.is_empty()).collect();
                    lines.push(format!("MimeType={}", std::iter::once(mime).chain(rest).map(|m| format!("{m};")).collect::<String>()));
                    changed = true;
                    continue;
                }
            } else if let Some(value) = trimmed.strip_prefix("Exec=") {
                saw_exec = true;
                if value != exec {
                    lines.push(format!("Exec={exec}"));
                    changed = true;
                    continue;
                }
            }
        }
        lines.push(line.to_string());
    }
    let at = entry_end.unwrap_or(lines.len());
    if !saw_exec {
        lines.insert(at, format!("Exec={exec}"));
        changed = true;
    }
    if !saw_mime {
        lines.insert(at, format!("MimeType={mime};"));
        changed = true;
    }
    changed.then(|| lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIME: &str = "x-scheme-handler/dissent";
    const EXEC: &str = "\"/opt/Dissent/dissent\" %u";

    #[test]
    fn the_windows_command_quotes_the_exe_and_the_link() {
        assert_eq!(open_command(r"C:\Program Files\Dissent\dissent.exe"), r#""C:\Program Files\Dissent\dissent.exe" "%1""#);
        assert_eq!(strip_verbatim(r"\\?\C:\Apps\dissent.exe"), r"C:\Apps\dissent.exe");
        assert_eq!(strip_verbatim(r"\\?\UNC\server\share\d.exe"), r"\\?\UNC\server\share\d.exe", "UNC paths stay");
        assert_eq!(strip_verbatim(r"C:\Apps\dissent.exe"), r"C:\Apps\dissent.exe");
    }

    #[test]
    fn a_missing_desktop_file_is_written_from_the_plugins_template() {
        let text = desktop_entry(None, "Dissent", EXEC, MIME).unwrap();
        assert!(text.contains("Name=Dissent\n") && text.contains(&format!("Exec={EXEC}\n")));
        assert!(text.contains("MimeType=x-scheme-handler/dissent;\n") && text.contains("NoDisplay=true"));
        assert_eq!(desktop_entry(Some(&text), "Dissent", EXEC, MIME), None, "an up-to-date file is left alone");
    }

    #[test]
    fn an_existing_desktop_file_gets_our_scheme_and_exe_and_keeps_the_rest() {
        let old = "[Desktop Entry]\nType=Application\nName=Dissent\nExec=\"/old/dissent-desktop\" %u\nMimeType=x-scheme-handler/other;\nIcon=dissent\n[Desktop Action x]\nExec=nope\n";
        let new = desktop_entry(Some(old), "Dissent", EXEC, MIME).unwrap();
        assert!(new.contains(&format!("\nExec={EXEC}\n")));
        assert!(new.contains("MimeType=x-scheme-handler/dissent;x-scheme-handler/other;"));
        assert!(new.contains("Icon=dissent") && new.contains("[Desktop Action x]\nExec=nope"), "other lines and sections stay");
    }

    #[test]
    fn missing_keys_are_added_inside_the_entry_section() {
        let old = "[Desktop Entry]\nName=Dissent\n[Other]\nKey=1\n";
        let new = desktop_entry(Some(old), "Dissent", EXEC, MIME).unwrap();
        let entry = new.split("[Other]").next().unwrap();
        assert!(entry.contains("MimeType=x-scheme-handler/dissent;") && entry.contains(&format!("Exec={EXEC}")));
    }

    /// Writes and checks a handler under a test scheme in HKCU, then removes it. Never touches `dissent`.
    #[cfg(windows)]
    #[test]
    fn the_registry_entry_is_written_once_and_then_left_alone() {
        let scheme = format!("dissent-os-test-{}", std::process::id());
        let key = windows_impl::key(&scheme);
        let exe = r"C:\Test Folder\dissent-test.exe";
        let first = windows_impl::register(&scheme, exe);
        let second = windows_impl::register(&scheme, exe);
        let other = windows_impl::register(&scheme, r"C:\Other\dissent-test.exe");
        let read = |sub: &str| windows_registry::CURRENT_USER.open(format!("{key}{sub}")).and_then(|k| k.get_string(""));
        let command = read("\\shell\\open\\command");
        let icon = read("\\DefaultIcon");
        let _ = windows_registry::CURRENT_USER.remove_tree(&key);
        assert_eq!(first.unwrap(), Registration::Registered);
        assert_eq!(second.unwrap(), Registration::Unchanged);
        assert_eq!(other.unwrap(), Registration::Registered, "another exe of ours takes the handler over");
        assert_eq!(command.unwrap(), r#""C:\Other\dissent-test.exe" "%1""#);
        assert_eq!(icon.unwrap(), r"C:\Other\dissent-test.exe,0");
    }
}
