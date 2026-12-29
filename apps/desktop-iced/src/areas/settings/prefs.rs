//! The UI's own preferences on disk: one file, `ui-prefs.bin`, in the running identity's profile folder (beside the
//! engine's store files, so a vault change reseals it with them), sealed under the vault
//! as every store file is (CLAUDE.md, "Every store file is sealed under the vault"). It holds what the web UI kept in
//! `localStorage` and the Settings area owns (appearance, sounds, hardware video) plus the light or dark look; the
//! value and its encoding are `dissent_ui_model::ui_prefs`.
//!
//! The sealing matches `dissent-core`'s `at_rest` files: the `DSF\x01` magic, then the data key's `dissent/store/v1`
//! subkey sealing the bytes with the AAD `dissent/store-file/v1/<path from the data folder>`, so the file cannot be
//! swapped for another sealed file. A write goes to a temp file beside it, then is renamed over it; the temp file
//! holds the sealed bytes, never plaintext. A missing, foreign or damaged file reads as the defaults.

use std::path::Path;

use dissent_app::Services;
use dissent_ui_model::ui_prefs::{self, UiPrefs};

/// The file's name in the data folder.
pub const FILE: &str = "ui-prefs.bin";
const MAGIC: &[u8; 4] = b"DSF\x01";
const PURPOSE: &[u8] = b"dissent/store/v1";
const AAD_PREFIX: &[u8] = b"dissent/store-file/v1/";

fn aad() -> Vec<u8> {
    [AAD_PREFIX, FILE.as_bytes()].concat()
}

/// The sealed bytes of `prefs`, as written to disk.
pub fn seal(services: &Services, prefs: &UiPrefs) -> Vec<u8> {
    let sealed = services.vault().subkey(PURPOSE).seal(&aad(), &ui_prefs::encode(prefs));
    [MAGIC.as_slice(), &sealed].concat()
}

/// The preferences in sealed `bytes`, or `None` when they do not open.
pub fn open(services: &Services, bytes: &[u8]) -> Option<UiPrefs> {
    let body = bytes.strip_prefix(MAGIC.as_slice())?;
    let plain = services.vault().subkey(PURPOSE).open_sealed(&aad(), body).ok()?;
    Some(ui_prefs::decode(&plain))
}

/// Where the file is: the running identity's profile folder.
pub fn path(services: &Services) -> std::path::PathBuf {
    dissent_app::storage::profile_dir(services.data_dir(), &services.identity()).join(FILE)
}

/// Reads the preferences. Blocking: run it off the UI thread.
pub fn load(services: &Services) -> UiPrefs {
    let path = path(services);
    match std::fs::read(&path) {
        Ok(bytes) => open(services, &bytes).unwrap_or_else(|| {
            tracing::warn!(path = %path.display(), "the UI preferences did not open; using the defaults");
            UiPrefs::default()
        }),
        Err(_) => UiPrefs::default(),
    }
}

/// Writes the preferences, sealed. Blocking: run it off the UI thread.
pub fn save(services: &Services, prefs: &UiPrefs) -> Result<(), String> {
    write(&path(services), &seal(services, prefs)).map_err(|e| format!("could not save the settings: {e}"))
}

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_name_and_the_aad_bind_it_to_its_place() {
        assert_eq!(aad(), b"dissent/store-file/v1/ui-prefs.bin".to_vec());
        assert_eq!(MAGIC, b"DSF\x01");
    }
}
