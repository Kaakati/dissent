//! Attachments: describing picked or dropped files, the default download folder, pasted files, the files to send with
//! their "Remove identifying details" choices, and the checks before a saved download is opened or revealed.
//!
//! Opening and revealing only work for files Dissent saved itself, in whichever download folder it used, and for files
//! this device shared, where they were shared from. Paths are resolved first (symlinks and `..` included), so a message
//! can never make the app open an arbitrary file. The UI opens the path [`openable`] or [`revealable`] returns.

use std::path::{Path, PathBuf};

use dissent_core::Engine;
use serde::Serialize;

use crate::error::{AppError, Result};
use crate::profile::Mode;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PickedFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub mime: String,
}

/// The MIME type from the file extension. Unknown extensions give `application/octet-stream`.
pub fn mime_for(path: &Path) -> String {
    mime_guess::from_path(path).first_or_octet_stream().essence_str().to_string()
}

/// Describes a regular file. Directories and missing files are errors.
pub fn describe(path: &Path) -> Result<PickedFile> {
    let meta = std::fs::metadata(path).map_err(|e| AppError::Message(format!("{}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(AppError::Message(format!("{} is not a file", path.display())));
    }
    Ok(PickedFile {
        path: path.to_string_lossy().into_owned(),
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        size: meta.len(),
        mime: mime_for(path),
    })
}

/// Resolves `candidate` to its real path and checks that Dissent saved it. `saved` holds the finished downloads as the
/// engine recorded them, in any folder it has used. Symlinks and `..` are resolved first, so a path passes only when
/// its real file is one Dissent saved. Another file in the same folder is refused.
pub fn validate_saved(saved: &[PathBuf], candidate: &Path) -> Result<PathBuf> {
    let real = std::fs::canonicalize(candidate).map_err(|e| AppError::Message(format!("cannot open that path: {e}")))?;
    if !saved.iter().any(|p| std::fs::canonicalize(p).is_ok_and(|s| s == real)) {
        return Err("that file was not saved by Dissent".into());
    }
    Ok(real)
}

/// The folder a download goes to unless the user picked one: the OS Downloads folder. A portable exe keeps its
/// profile's folder instead, so it does not write to the host's Downloads. `None` leaves the engine on that folder.
pub fn default_download_dir(mode: Mode) -> Option<PathBuf> {
    if mode == Mode::Portable {
        return None;
    }
    dirs::download_dir()
}

/// The files to send, with each one's "Remove identifying details" choice. `scrub` is one choice per path, in order;
/// without it every file follows the default for its kind.
pub fn outgoing_files(paths: Vec<PathBuf>, scrub: Option<Vec<bool>>) -> Result<Vec<dissent_core::OutgoingFile>> {
    if let Some(choices) = &scrub {
        if choices.len() != paths.len() {
            return Err("each file needs its own choice".into());
        }
    }
    let choices = scrub.map(|c| c.into_iter().map(Some).collect()).unwrap_or_else(|| vec![None; paths.len()]);
    Ok(paths.into_iter().zip(choices).map(|(path, scrub)| dissent_core::OutgoingFile { path, scrub }).collect())
}

/// The folder under the data dir that holds pasted files. They stay after the send, as a picked file stays where it
/// is: the sender's own message shows its picture from that file.
const PASTED_DIR: &str = "pasted";

/// The file name a paste is saved under: the last part of what the webview gave, without any folders.
fn pasted_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if base.is_empty() || base == "." || base == ".." {
        "pasted-file".into()
    } else {
        base.to_string()
    }
}

/// Writes pasted bytes to `<data dir>/pasted/<unique>/<name>` and describes the file, so it is staged and sent like a
/// picked one. Each paste gets its own folder, so two pastes with the same name stay apart.
pub fn save_pasted(data_dir: &Path, name: &str, bytes: &[u8]) -> Result<PickedFile> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(AppError::msg)?.as_nanos();
    let dir = data_dir.join(PASTED_DIR).join(format!("{nanos}"));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(pasted_name(name));
    std::fs::write(&path, bytes)?;
    describe(&path)
}

/// The real path of a saved download, to show in its folder. Refused unless Dissent saved it.
pub fn revealable(engine: &Engine, path: &Path) -> Result<PathBuf> {
    validate_saved(&engine.saved_files(), path)
}

/// The real path of a saved download, to open with the OS default application. Refused unless Dissent saved it, it is
/// a file, and it cannot run code. Reads the file, so call it off the UI thread.
pub fn openable(engine: &Engine, path: &Path) -> Result<PathBuf> {
    let real = validate_saved(&engine.saved_files(), path)?;
    if !real.is_file() {
        return Err("only files can be opened".into());
    }
    refuse_dangerous(&real)?;
    Ok(real)
}

/// Checks the file as it is now, whatever the UI was told. A file that can run code is never started from the app.
fn refuse_dangerous(path: &Path) -> Result<()> {
    match dissent_core::danger_of_path(path) {
        Some(_) => Err("This file can run code on this computer, so Dissent does not open it. Use Show in folder if you trust it.".into()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dissent-att-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file(path: &Path, body: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    #[test]
    fn mime_comes_from_the_extension() {
        assert_eq!(mime_for(Path::new("photo.png")), "image/png");
        assert_eq!(mime_for(Path::new("notes.PDF")), "application/pdf");
        assert_eq!(mime_for(Path::new("archive.unknownext")), "application/octet-stream");
        assert_eq!(mime_for(Path::new("no-extension")), "application/octet-stream");
    }

    #[test]
    fn a_paste_is_saved_under_its_own_name_and_folder() {
        let data = scratch("pasted");
        let a = save_pasted(&data, "pasted-image-20261029-120000.png", b"png").unwrap();
        let b = save_pasted(&data, "pasted-image-20261029-120000.png", b"png2").unwrap();
        assert_eq!(a.name, "pasted-image-20261029-120000.png");
        assert_eq!((a.size, a.mime.as_str()), (3, "image/png"));
        assert_ne!(a.path, b.path);
        assert!(Path::new(&a.path).starts_with(data.join(PASTED_DIR)));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn each_file_gets_its_own_scrub_choice_or_the_default() {
        let paths = vec![PathBuf::from("a.jpg"), PathBuf::from("b.mp4")];
        let files = outgoing_files(paths.clone(), Some(vec![true, false])).unwrap();
        assert_eq!(files.iter().map(|f| f.scrub).collect::<Vec<_>>(), [Some(true), Some(false)]);
        assert!(outgoing_files(paths.clone(), None).unwrap().iter().all(|f| f.scrub.is_none()));
        assert!(outgoing_files(paths, Some(vec![true])).is_err());
    }

    #[test]
    fn a_portable_profile_keeps_downloads_in_its_own_folder() {
        assert_eq!(default_download_dir(Mode::Portable), None);
    }

    #[test]
    fn a_pasted_name_cannot_leave_its_folder() {
        assert_eq!(pasted_name("..\\..\\evil.exe"), "evil.exe");
        assert_eq!(pasted_name("../a/b.png"), "b.png");
        assert_eq!(pasted_name(".."), "pasted-file");
        assert_eq!(pasted_name(""), "pasted-file");
    }

    #[test]
    fn a_saved_file_is_accepted_in_any_folder_it_was_saved_to() {
        let data = scratch("saved");
        let old = data.join("old-downloads");
        let new = data.join("Downloads");
        file(&old.join("a.txt"), b"a");
        file(&new.join("b.txt"), b"b");
        let saved = vec![old.join("a.txt"), new.join("b.txt")];
        assert!(validate_saved(&saved, &old.join("a.txt")).is_ok());
        assert!(validate_saved(&saved, &new.join("..").join("Downloads").join("b.txt")).is_ok());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_file_dissent_did_not_save_is_refused_even_inside_a_download_folder() {
        let data = scratch("unsaved");
        let downloads = data.join("Downloads");
        file(&downloads.join("saved.txt"), b"a");
        file(&downloads.join("other.txt"), b"b");
        let saved = vec![downloads.join("saved.txt")];
        assert!(validate_saved(&saved, &downloads.join("other.txt")).is_err());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn dot_dot_out_of_a_download_folder_to_an_unsaved_file_is_refused() {
        let data = scratch("dotdot");
        let downloads = data.join("Downloads");
        file(&downloads.join("a.txt"), b"a");
        file(&data.join("secret.txt"), b"x");
        let saved = vec![downloads.join("a.txt")];
        assert!(validate_saved(&saved, &downloads.join("..").join("secret.txt")).is_err());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn opening_is_refused_for_a_file_that_can_run_code_whatever_it_is_called() {
        let data = scratch("open-danger");
        file(&data.join("setup.exe"), b"anything");
        file(&data.join("holiday.png"), b"MZ\x90\0renamed program");
        file(&data.join("notes.txt"), b"just notes");
        assert!(refuse_dangerous(&data.join("setup.exe")).is_err());
        assert!(refuse_dangerous(&data.join("holiday.png")).is_err());
        assert!(refuse_dangerous(&data.join("notes.txt")).is_ok());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_saved_file_that_was_moved_away_is_refused() {
        let data = scratch("moved");
        let downloads = data.join("Downloads");
        file(&downloads.join("a.txt"), b"a");
        let saved = vec![downloads.join("a.txt")];
        std::fs::remove_file(downloads.join("a.txt")).unwrap();
        assert!(validate_saved(&saved, &downloads.join("a.txt")).is_err());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_symlink_to_an_unsaved_file_is_refused() {
        let data = scratch("symlink");
        let downloads = data.join("Downloads");
        file(&downloads.join("ok.txt"), b"a");
        let outside = data.join("outside.txt");
        file(&outside, b"x");
        let link = downloads.join("link.txt");
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&outside, &link);
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&outside, &link);
        if made.is_err() {
            // Creating symlinks on Windows needs Developer Mode or admin rights. Skip rather than fail there.
            eprintln!("skipped: cannot create a symlink in this environment");
        } else {
            let saved = vec![downloads.join("ok.txt")];
            assert!(validate_saved(&saved, &link).is_err());
        }
        let _ = std::fs::remove_dir_all(&data);
    }
}
