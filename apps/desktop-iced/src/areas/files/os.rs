//! The OS side of files: native file dialogs (`rfd`, async, off the UI thread) and opening a file, a folder or a web
//! link with the system's default app (`open`). Both are plain function pointers held in the areas' state, so tests
//! replace them and never open a real dialog, browser or file.
//!
//! Nothing here checks a path: callers pass only paths `dissent_app::attachments::openable` / `revealable` returned,
//! and only URLs `dissent_app::links::external_url` accepted.

use std::path::{Path, PathBuf};

use iced::futures::future::BoxFuture;

/// What a native dialog asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// One or more files to open (attach, add to a server).
    Files { title: String },
    /// One folder (the download folder).
    Folder { title: String },
    /// Pictures only (an avatar).
    Image { title: String },
    /// Where to save a file, starting with `name`.
    Save { title: String, name: String },
}

/// Shows the dialog and resolves with what was chosen: `None` when it was cancelled.
pub type PickFn = fn(Pick) -> BoxFuture<'static, Option<Vec<PathBuf>>>;

/// The real dialogs. On Linux rfd runs its gtk3 backend (the workspace pins it for the Tauri app's dialog plugin), so
/// see `WIRING.md` for the tray's GTK thread.
pub fn system_pick(pick: Pick) -> BoxFuture<'static, Option<Vec<PathBuf>>> {
    Box::pin(async move {
        let dialog = rfd::AsyncFileDialog::new();
        match pick {
            Pick::Files { title } => dialog.set_title(title).pick_files().await.map(|f| f.into_iter().map(|h| h.path().to_path_buf()).collect()),
            Pick::Folder { title } => dialog.set_title(title).pick_folder().await.map(|h| vec![h.path().to_path_buf()]),
            Pick::Image { title } => dialog
                .set_title(title)
                .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                .pick_file()
                .await
                .map(|h| vec![h.path().to_path_buf()]),
            Pick::Save { title, name } => dialog.set_title(title).set_file_name(name).save_file().await.map(|h| vec![h.path().to_path_buf()]),
        }
    })
}

/// How files, folders and links leave the app. Each call blocks briefly (it starts a process), so run it on the
/// blocking pool: [`Opener::run`].
#[derive(Clone, Copy)]
pub struct Opener {
    /// Opens a checked file with its default app.
    pub open_path: fn(&Path) -> Result<(), String>,
    /// Shows a checked file selected in its folder.
    pub reveal: fn(&Path) -> Result<(), String>,
    /// Opens a checked http(s) or mailto URL in the default browser or mail app.
    pub open_url: fn(&str) -> Result<(), String>,
}

impl std::fmt::Debug for Opener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opener")
    }
}

impl Default for Opener {
    fn default() -> Self {
        Self::system()
    }
}

/// One thing to hand to the OS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    Path(PathBuf),
    Reveal(PathBuf),
    Url(String),
}

impl Opener {
    pub fn system() -> Self {
        Self { open_path: open_path_system, reveal: reveal_system, open_url: open_url_system }
    }

    /// Hands `what` to the OS on the blocking pool.
    pub async fn run(self, what: Open) -> Result<(), String> {
        tokio::task::spawn_blocking(move || match &what {
            Open::Path(p) => (self.open_path)(p),
            Open::Reveal(p) => (self.reveal)(p),
            Open::Url(u) => (self.open_url)(u),
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

fn open_path_system(path: &Path) -> Result<(), String> {
    open::that_detached(path).map_err(|e| format!("Could not open {}: {e}", path.display()))
}

fn open_url_system(url: &str) -> Result<(), String> {
    open::that_detached(url).map_err(|e| format!("Could not open the link: {e}"))
}

#[cfg(windows)]
fn reveal_system(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer wants the path quoted after the comma; a Windows path cannot hold a quote itself.
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not show the file: {e}"))
}

#[cfg(target_os = "macos")]
fn reveal_system(path: &Path) -> Result<(), String> {
    std::process::Command::new("open").arg("-R").arg(path).spawn().map(drop).map_err(|e| format!("Could not show the file: {e}"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn reveal_system(path: &Path) -> Result<(), String> {
    // Most Linux file managers cannot select a file from the command line: open its folder.
    let folder = path.parent().unwrap_or(path);
    open::that_detached(folder).map_err(|e| format!("Could not show the file: {e}"))
}

#[cfg(test)]
pub mod fake {
    //! Openers and pickers for tests: they record what they were given in a per-test log, and open nothing.

    use std::sync::Mutex;

    use super::*;

    /// What the fake opener was asked to open, across the test binary. Tests filter by their own unique paths.
    pub static OPENED: Mutex<Vec<Open>> = Mutex::new(Vec::new());

    fn record(what: Open) -> Result<(), String> {
        OPENED.lock().unwrap_or_else(|e| e.into_inner()).push(what);
        Ok(())
    }

    pub fn opener() -> Opener {
        Opener {
            open_path: |p| record(Open::Path(p.to_path_buf())),
            reveal: |p| record(Open::Reveal(p.to_path_buf())),
            open_url: |u| record(Open::Url(u.to_string())),
        }
    }

    pub fn opened(f: impl Fn(&Open) -> bool) -> bool {
        OPENED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(f)
    }

    /// What [`next`] answers with, once.
    pub static NEXT_PICK: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

    /// A picker that answers with what a test put in [`NEXT_PICK`], or cancels.
    pub fn next(_: Pick) -> BoxFuture<'static, Option<Vec<PathBuf>>> {
        let answer = NEXT_PICK.lock().unwrap_or_else(|e| e.into_inner()).take();
        Box::pin(async move { answer })
    }

    /// A picker that always cancels.
    pub fn cancel(_: Pick) -> BoxFuture<'static, Option<Vec<PathBuf>>> {
        Box::pin(async { None })
    }
}
