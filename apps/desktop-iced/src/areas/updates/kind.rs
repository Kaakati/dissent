//! How this copy of Dissent was installed. It picks the file the updater installs: an update must come through the
//! same installer as the install, or it would leave a second copy beside the first.
//!
//! The names are the bundle types of Tauri's updater, so `latest.json` keeps one entry per kind,
//! `<os>-<arch>-<kind>`, read by old Tauri installs and by this app alike.

use std::path::{Path, PathBuf};

/// The installer a copy came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The NSIS `setup.exe` (Windows, per user).
    Nsis,
    /// The MSI (Windows, per machine).
    Msi,
    /// The `.app` bundle, from the DMG or an update (macOS).
    App,
    /// The AppImage (Linux).
    AppImage,
    /// The `.deb` package (Linux).
    Deb,
    /// The `.rpm` package (Linux).
    Rpm,
}

/// The file the Windows installers and the Linux packages put beside the app (Windows) or in
/// [`LINUX_MARKER_DIR`] (Linux), naming the installer: `nsis`, `msi`, `deb` or `rpm`.
pub const MARKER: &str = "bundle-kind";
/// Where the Linux packages keep [`MARKER`], relative to the folder of the exe (`/usr/bin`).
pub const LINUX_MARKER_DIR: &str = "../lib/dissent-desktop";

impl Kind {
    /// The name in `latest.json`'s platform keys.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Nsis => "nsis",
            Kind::Msi => "msi",
            Kind::App => "app",
            Kind::AppImage => "appimage",
            Kind::Deb => "deb",
            Kind::Rpm => "rpm",
        }
    }

    /// The kind a marker file names, for this OS.
    pub fn from_marker(text: &str, os: &str) -> Option<Kind> {
        match (os, text.trim()) {
            ("windows", "nsis") => Some(Kind::Nsis),
            ("windows", "msi") => Some(Kind::Msi),
            ("linux", "deb") => Some(Kind::Deb),
            ("linux", "rpm") => Some(Kind::Rpm),
            _ => None,
        }
    }
}

/// Where a copy runs from, as far as installing an update goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub kind: Kind,
    /// What the update replaces: the exe (Windows, deb, rpm), the `.app` bundle (macOS) or the AppImage file.
    pub path: PathBuf,
}

/// This running copy's install, or `None` when no installer put it there (a build from source, a portable copy, an
/// unpacked AppImage), so it cannot update itself.
pub fn current() -> Option<Install> {
    let exe = std::env::current_exe().ok()?;
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    detect(std::env::consts::OS, &exe, appimage.as_deref(), |p| std::fs::read_to_string(p).ok())
}

/// [`current`] for an exe at `exe` on `os`, with `APPIMAGE` set to `appimage`, reading marker files with `read`.
pub fn detect(os: &str, exe: &Path, appimage: Option<&Path>, read: impl Fn(&Path) -> Option<String>) -> Option<Install> {
    let dir = exe.parent()?;
    match os {
        "windows" => {
            let kind = Kind::from_marker(&read(&dir.join(MARKER))?, os)?;
            Some(Install { kind, path: exe.to_path_buf() })
        }
        "macos" => {
            // <bundle>.app/Contents/MacOS/<exe>
            let contents = dir.parent().filter(|_| dir.file_name().is_some_and(|n| n == "MacOS"))?;
            let bundle = contents.parent().filter(|_| contents.file_name().is_some_and(|n| n == "Contents"))?;
            bundle.extension().is_some_and(|e| e == "app").then(|| Install { kind: Kind::App, path: bundle.to_path_buf() })
        }
        "linux" => {
            // The AppImage runtime sets APPIMAGE to the file it runs from, and mounts it, so the exe is elsewhere.
            if let Some(file) = appimage.filter(|p| p.has_root()) {
                return Some(Install { kind: Kind::AppImage, path: file.to_path_buf() });
            }
            let kind = Kind::from_marker(&read(&dir.join(LINUX_MARKER_DIR).join(MARKER))?, os)?;
            Some(Install { kind, path: exe.to_path_buf() })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markers<'a>(files: &'a [(&'a str, &'a str)]) -> impl Fn(&Path) -> Option<String> + 'a {
        move |p: &Path| {
            let p = p.to_string_lossy().replace('\\', "/");
            files.iter().find(|(name, _)| p.ends_with(name)).map(|(_, text)| text.to_string())
        }
    }

    #[test]
    fn windows_reads_the_installer_s_marker_beside_the_exe() {
        // Forward slashes, so the path splits the same way on every OS the tests run on.
        let exe = Path::new("C:/Users/a/AppData/Local/Dissent/dissent-desktop.exe");
        let nsis = detect("windows", exe, None, markers(&[("Dissent/bundle-kind", "nsis")])).unwrap();
        assert_eq!((nsis.kind, nsis.path.as_path()), (Kind::Nsis, exe));
        let msi = detect("windows", exe, None, markers(&[("Dissent/bundle-kind", "msi\r\n")])).unwrap();
        assert_eq!(msi.kind, Kind::Msi);
        assert_eq!(detect("windows", exe, None, markers(&[])), None, "a portable or source build");
        assert_eq!(detect("windows", exe, None, markers(&[("Dissent/bundle-kind", "deb")])), None);
    }

    #[test]
    fn macos_replaces_the_bundle_the_exe_is_in() {
        let exe = Path::new("/Applications/Dissent.app/Contents/MacOS/dissent-desktop");
        let app = detect("macos", exe, None, markers(&[])).unwrap();
        assert_eq!((app.kind, app.path.as_path()), (Kind::App, Path::new("/Applications/Dissent.app")));
        assert_eq!(detect("macos", Path::new("/Users/a/dissent/target/release/dissent-iced"), None, markers(&[])), None);
    }

    #[test]
    fn linux_tells_the_appimage_and_the_packages_apart() {
        let mounted = Path::new("/tmp/.mount_DissenXYZ/usr/bin/dissent-desktop");
        let file = Path::new("/home/a/Apps/Dissent_0.1.41_amd64.AppImage");
        let image = detect("linux", mounted, Some(file), markers(&[])).unwrap();
        assert_eq!((image.kind, image.path.as_path()), (Kind::AppImage, file));
        let exe = Path::new("/usr/bin/dissent-desktop");
        let deb = detect("linux", exe, None, markers(&[("lib/dissent-desktop/bundle-kind", "deb\n")])).unwrap();
        assert_eq!((deb.kind, deb.path.as_path()), (Kind::Deb, exe));
        let rpm = detect("linux", exe, None, markers(&[("lib/dissent-desktop/bundle-kind", "rpm")])).unwrap();
        assert_eq!(rpm.kind, Kind::Rpm);
        assert_eq!(detect("linux", exe, None, markers(&[])), None, "built from source");
        assert_eq!(detect("linux", exe, Some(Path::new("relative.AppImage")), markers(&[])), None);
    }

    #[test]
    fn the_names_are_tauri_s_bundle_types() {
        let names: Vec<_> = [Kind::Nsis, Kind::Msi, Kind::App, Kind::AppImage, Kind::Deb, Kind::Rpm].map(Kind::name).into();
        assert_eq!(names, ["nsis", "msi", "app", "appimage", "deb", "rpm"]);
    }
}
