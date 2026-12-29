//! The sealed file of the sidebar's own preferences (`dissent_ui_model::view_prefs`): `view-prefs.bin` in the
//! profile folder, sealed exactly as the engine seals its store files (`dissent-core/src/at_rest.rs`): the vault's
//! `dissent/store/v1` subkey, bound to `dissent/store-file/v1/<path in the profile>`, behind the `DSF\x01` magic. So
//! the engine's profile copy under a new vault (`reseal_tree`) seals this file again with the rest, and nothing is
//! ever written in plaintext. A file that does not open is set aside as `view-prefs.bin.bad` and the defaults are used.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use dissent_app::Services;
use dissent_ui_model::view_prefs::ViewPrefs;

/// The engine's store-file seal (`at_rest.rs`); kept in step with it.
const STORE_PURPOSE: &[u8] = b"dissent/store/v1";
const AAD_PREFIX: &[u8] = b"dissent/store-file/v1/";
const FILE_MAGIC: &[u8; 4] = b"DSF\x01";

/// The file's name in the profile folder.
pub const FILE: &str = "view-prefs.bin";

/// Where the file is, and what its seal is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefsPath {
    pub path: PathBuf,
    aad: Vec<u8>,
}

impl PrefsPath {
    /// The file of the running identity's profile.
    pub fn of(services: &Services) -> Self {
        let profile = dissent_app::storage::profile_dir(services.data_dir(), &services.identity());
        Self::in_profile(&profile)
    }

    pub fn in_profile(profile: &Path) -> Self {
        Self { path: profile.join(FILE), aad: [AAD_PREFIX, FILE.as_bytes()].concat() }
    }

    /// The saved prefs; `None` when there is no file yet, or it did not open (it is then set aside).
    pub fn load(&self, services: &Services) -> Result<Option<ViewPrefs>, String> {
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let opened = bytes
            .strip_prefix(FILE_MAGIC.as_slice())
            .ok_or_else(|| "not a sealed file".to_string())
            .and_then(|sealed| services.vault().subkey(STORE_PURPOSE).open_sealed(&self.aad, sealed).map_err(|e| e.to_string()))
            .and_then(|plain| ViewPrefs::decode(&plain).ok_or_else(|| "unreadable preferences".to_string()));
        match opened {
            Ok(p) => Ok(Some(p)),
            Err(e) => {
                let aside = self.path.with_extension("bin.bad");
                let moved = fs::rename(&self.path, &aside).is_ok();
                tracing::warn!(path = %self.path.display(), error = %e, moved, "the sidebar preferences do not read; set them aside");
                Ok(None)
            }
        }
    }

    /// Replaces the file with `plain`, sealed: a temp file, synced, then renamed over it.
    pub fn save(&self, services: &Services, plain: &[u8]) -> Result<(), String> {
        let sealed = [FILE_MAGIC.as_slice(), &services.vault().subkey(STORE_PURPOSE).seal(&self.aad, plain)].concat();
        write_atomic(&self.path, &sealed).map_err(|e| e.to_string())
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seal_is_bound_to_the_files_path_in_the_profile() {
        let p = PrefsPath::in_profile(Path::new("profiles/abc"));
        assert_eq!(p.path, Path::new("profiles/abc").join("view-prefs.bin"));
        assert_eq!(p.aad, b"dissent/store-file/v1/view-prefs.bin");
    }
}
