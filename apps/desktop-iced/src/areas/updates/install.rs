//! Installs a downloaded, verified update the way its kind installs, and starts the new version once this one quit.
//!
//! - **NSIS** (Windows): runs `setup.exe /P /UPDATE /R /ARGS <args>`, the command Tauri's updater used: passive, keeps
//!   shortcuts, the sign-in entry and the data, and starts the app again when done. The installer waits for this app
//!   to quit (Restart Manager) before it replaces the exe.
//! - **MSI** (Windows): `msiexec /i <msi> /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS="<args>"`, as Tauri.
//! - **App** (macOS): unpacks the `.app.tar.gz` next to the installed bundle and swaps the two (asking for an admin
//!   password when the folder needs one), then reopens the bundle once this app quit.
//! - **AppImage** (Linux): writes the new AppImage beside the old one and renames it over it, then starts it.
//! - **deb / rpm** (Linux): `pkexec dpkg -i` / `pkexec rpm -U` (a password prompt), then starts the new exe.
//!
//! [`apply`] runs before the engine shuts down (the swaps), [`launch`] after it (the Windows installers replace the
//! built-in Tor's exe, which Windows does not allow while it runs; the others wait for this process to end). Both
//! block: call them off the UI thread.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::kind::{Install, Kind};

/// The arguments the new version starts with: this run's options (`--background`), never its links, which were
/// handled already.
pub fn relaunch_args() -> Vec<String> {
    std::env::args().skip(1).filter(|a| a.starts_with("--")).collect()
}

/// Puts the update at `file` in place where that can happen while the app runs. Nothing on Windows.
pub fn apply(install: &Install, file: &Path) -> Result<(), String> {
    match install.kind {
        Kind::Nsis | Kind::Msi => Ok(()),
        Kind::App => replace_bundle(&install.path, file),
        Kind::AppImage => replace_appimage(&install.path, file),
        Kind::Deb => package(&["dpkg", "-i"], file),
        Kind::Rpm => package(&["rpm", "-U"], file),
    }
}

/// Starts what finishes the update once this process quits: the Windows installer, or the new version. The app must
/// quit right after.
pub fn launch(install: &Install, file: &Path, args: &[String]) -> Result<(), String> {
    match install.kind {
        Kind::Nsis => windows_installer(file, &nsis_args(args)),
        Kind::Msi => windows_installer(Path::new(&msiexec()), &msi_args(file, args)),
        Kind::App => {
            let mut open = vec!["-n".to_owned(), install.path.display().to_string(), "--args".to_owned()];
            open.extend_from_slice(args);
            after_exit(Path::new("/usr/bin/open"), &open)
        }
        Kind::AppImage | Kind::Deb | Kind::Rpm => after_exit(&install.path, args),
    }
}

/// The NSIS installer's command line, as Tauri's updater wrote it. `/ARGS` takes the rest of the line.
pub fn nsis_args(args: &[String]) -> String {
    let mut line = String::from("/P /UPDATE /R /ARGS");
    for arg in args {
        line.push(' ');
        line.push_str(&quote(arg));
    }
    line
}

/// msiexec's command line, as Tauri's updater wrote it.
pub fn msi_args(file: &Path, args: &[String]) -> String {
    let launch_args: Vec<String> = args.iter().map(|a| a.replace('"', "\"\"")).collect();
    format!("/i \"{}\" /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS=\"{}\"", file.display(), launch_args.join(" "))
}

/// An argument quoted for a Windows command line when it needs it (and always when it has a `/`, which NSIS would read
/// as the start of an option).
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '/', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

fn msiexec() -> String {
    std::env::var("SYSTEMROOT").map_or_else(|_| "msiexec.exe".to_owned(), |root| format!("{root}\\System32\\msiexec.exe"))
}

#[cfg(windows)]
fn windows_installer(program: &Path, line: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    tracing::info!(program = %program.display(), args = line, "starting the update's installer");
    Command::new(program)
        .raw_arg(line)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not start the installer: {e}"))
}

#[cfg(not(windows))]
fn windows_installer(_program: &Path, _line: &str) -> Result<(), String> {
    Err("Windows installers run on Windows only".into())
}

/// Starts `program args` once this process has ended (at most 30 s from now), through `/bin/sh`, so the new copy does
/// not meet this one's single-instance socket or profile lock.
fn after_exit(program: &Path, args: &[String]) -> Result<(), String> {
    const WAIT: &str = r#"pid="$1"; shift; i=0; while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 150 ]; do sleep 0.2; i=$((i+1)); done; exec "$@""#;
    tracing::info!(program = %program.display(), "starting the new version once this one quits");
    Command::new("/bin/sh")
        .arg("-c")
        .arg(WAIT)
        .arg("dissent-update")
        .arg(std::process::id().to_string())
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not start the new version: {e}"))
}

/// Runs a package manager on `file` through pkexec, which asks for the password.
fn package(cmd: &[&str], file: &Path) -> Result<(), String> {
    tracing::info!(command = ?cmd, file = %file.display(), "installing the update's package");
    let status = Command::new("pkexec").args(cmd).arg(file).status().map_err(|e| format!("Could not ask for permission to install (pkexec): {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("The package was not installed ({}). Install {} with your package manager.", cmd[0], file.display()))
    }
}

/// The sibling `name` of `path`: the same folder, so a rename stays on one file system.
fn sibling(path: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = path.parent().ok_or("The app's folder is not known")?;
    let base = path.file_name().ok_or("The app's file name is not known")?.to_string_lossy();
    Ok(dir.join(format!(".{base}.{name}")))
}

/// Writes the AppImage beside the installed one, then renames it over it, keeping its permissions.
fn replace_appimage(installed: &Path, file: &Path) -> Result<(), String> {
    let bytes = std::fs::read(file).map_err(|e| format!("Could not read the download: {e}"))?;
    if !bytes.starts_with(b"\x7fELF") {
        return Err("The download is not an AppImage.".into());
    }
    let staged = sibling(installed, "update")?;
    let mode = std::fs::metadata(installed).map(|m| m.permissions()).map_err(|e| format!("Could not read the installed AppImage: {e}"))?;
    let written = std::fs::write(&staged, &bytes)
        .and_then(|()| std::fs::set_permissions(&staged, mode))
        .and_then(|()| std::fs::File::open(&staged)?.sync_all())
        .and_then(|()| std::fs::rename(&staged, installed));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        format!("Could not replace {}: {e}", installed.display())
    })
}

/// Unpacks the `.app.tar.gz` beside the installed bundle and swaps the two.
fn replace_bundle(bundle: &Path, file: &Path) -> Result<(), String> {
    let staging = sibling(bundle, "update")?;
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("Could not unpack the update next to {}: {e}", bundle.display()))?;
    let unpacked = Command::new("/usr/bin/tar").arg("-xzf").arg(file).arg("-C").arg(&staging).status();
    if !unpacked.is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("Could not unpack the update.".into());
    }
    let new = std::fs::read_dir(&staging)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "app") && p.join("Contents/MacOS/dissent-desktop").is_file());
    let Some(new) = new else {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("The update holds no Dissent.app.".into());
    };
    let old = sibling(bundle, "previous")?;
    let _ = std::fs::remove_dir_all(&old);
    let swapped = std::fs::rename(bundle, &old).and_then(|()| {
        std::fs::rename(&new, bundle).inspect_err(|_| {
            let _ = std::fs::rename(&old, bundle);
        })
    });
    match swapped {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => admin_swap(bundle, &new, &old)?,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("Could not replace {}: {e}", bundle.display()));
        }
    }
    // The running copy's files stay readable until it quits (the old bundle is only renamed); it is removed then.
    let _ = std::fs::remove_dir_all(&staging);
    let _ = Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"pid="$1"; while kill -0 "$pid" 2>/dev/null; do sleep 1; done; rm -rf "$2""#)
        .arg("dissent-update")
        .arg(std::process::id().to_string())
        .arg(&old)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    Ok(())
}

/// The bundle swap with an administrator's password, for an Applications folder this user cannot write.
fn admin_swap(bundle: &Path, new: &Path, old: &Path) -> Result<(), String> {
    let sh = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"));
    let script = format!("mv -f {b} {o} && {{ mv -f {n} {b} || {{ mv -f {o} {b}; exit 1; }}; }}", b = sh(bundle), o = sh(old), n = sh(new));
    let apple = format!("do shell script \"{}\" with administrator privileges", script.replace('\\', r"\\").replace('"', "\\\""));
    let status = Command::new("/usr/bin/osascript").arg("-e").arg(apple).status().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Dissent could not replace itself in {}.", bundle.parent().unwrap_or(bundle).display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nsis_line_is_tauri_s() {
        assert_eq!(nsis_args(&[]), "/P /UPDATE /R /ARGS");
        assert_eq!(nsis_args(&["--background".into()]), "/P /UPDATE /R /ARGS --background");
        assert_eq!(nsis_args(&["--profile=a b".into(), "--x=/y".into()]), r#"/P /UPDATE /R /ARGS "--profile=a b" "--x=/y""#);
    }

    #[test]
    fn the_msi_line_is_tauri_s() {
        let line = msi_args(Path::new(r"C:\Temp\dissent-update\Dissent_0.2.0_x64_en-US.msi"), &["--background".into()]);
        assert_eq!(line, r#"/i "C:\Temp\dissent-update\Dissent_0.2.0_x64_en-US.msi" /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS="--background""#);
    }

    #[test]
    fn quoting_follows_the_windows_rules() {
        assert_eq!(quote("plain"), "plain");
        assert_eq!(quote(""), r#""""#);
        assert_eq!(quote(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote(r"C:\a b\"), r#""C:\a b\\""#);
    }

    #[test]
    fn links_are_not_passed_on() {
        // The test runner's own arguments stand in for the app's: only options pass.
        assert!(relaunch_args().iter().all(|a| a.starts_with("--")));
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_is_replaced_in_place() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("dissent-appimage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let installed = dir.join("Dissent.AppImage");
        std::fs::write(&installed, b"\x7fELF old").unwrap();
        std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o755)).unwrap();
        let download = dir.join("new.AppImage");
        std::fs::write(&download, b"not elf").unwrap();
        assert!(replace_appimage(&installed, &download).is_err());
        std::fs::write(&download, b"\x7fELF new").unwrap();
        replace_appimage(&installed, &download).unwrap();
        assert_eq!(std::fs::read(&installed).unwrap(), b"\x7fELF new");
        assert_eq!(std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777, 0o755);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
