//! Which profile this process opens, and whether it may open it.
//!
//! Profiles:
//! - the default profile: the app data folder (`<OS data dir>/chat.dissent.desktop`, the folder the Tauri app's
//!   `app_data_dir` resolved to), keyed by the OS credential store;
//! - a `DISSENT_DATA_DIR` profile (dev and tests), also keyed by the credential store;
//! - the installed profile, opened by a portable exe whose choice is `installed`. It is the installed app's
//!   own folder and key, so the two share one profile and the lock keeps them from running together;
//! - a portable profile: `DissentData` next to the exe, when the exe folder holds a `portable` or
//!   `dissent-portable` marker. Its data key comes from a passphrase, because the OS credential store
//!   belongs to the machine, not the folder.
//!
//! A portable exe's first run has no `portable-choice` file. The chooser asks how to use profiles, saves the
//! answer ([`choose`]), and the app restarts. See [`Choice`].
//!
//! One process per profile: [`lock`] holds `<data dir>/.lock` for the life of the process.
//!
//! Nothing here shows UI. [`crate::Services::startup`] says what the UI must show ([`crate::Startup`]), and the
//! portable flows ([`unlock_portable`], [`PortableLink`]) return values the UI renders.

use std::ffi::OsString;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use dissent_core::{copy_profile, CoreError, PendingDevice};
use dissent_identity::{keystore, Identity, IdentityError, Vault};

use crate::error::{now_ms, AppError, Result};
use crate::{EngineOptions, Services};

/// The identifier Tauri used for the app data folder. The installed app's profile lives under it.
pub const IDENTIFIER: &str = "chat.dissent.desktop";
/// The environment variable that names a custom profile folder. It wins over everything.
pub const DATA_DIR_ENV: &str = "DISSENT_DATA_DIR";
/// The file that records how a portable exe uses profiles: `installed`, `link`, `copy` or `fresh`.
const CHOICE_FILE: &str = "portable-choice";
const PORTABLE_MARKERS: [&str; 2] = ["portable", "dissent-portable"];
const PORTABLE_DIR: &str = "DissentData";
const LOCK_FILE: &str = ".lock";
const IDENTITY_FILE: &str = "identity.bin";
const SALT_FILE: &str = "vault.salt";
/// The credential-store entry the installed app keeps its data key under.
const INSTALLED_KEY_ENTRY: &str = "identity";
/// The shortest passphrase a new portable profile accepts.
pub const MIN_PASSPHRASE: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The app data folder. The data key is in the OS credential store.
    Default,
    /// `DISSENT_DATA_DIR`. The data key is in the OS credential store, under a per-dir entry.
    Custom,
    /// A portable exe that shares the installed app's profile. Same folder and key as `Default`.
    Installed,
    /// `DissentData` next to the exe. The data key comes from a passphrase.
    Portable,
    /// A portable exe on its first run. No profile is opened until the chooser has saved a choice.
    Undecided,
}

/// How a portable exe uses profiles, as chosen on its first run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Open the profile the installed app uses on this computer. Nothing is copied.
    Installed,
    /// A new device of the user's identity, approved from the installed app.
    Link,
    /// A copy of the installed profile, re-sealed under a passphrase.
    Copy,
    /// A new identity under a passphrase, or one restored from a recovery phrase.
    Fresh,
}

impl Choice {
    /// The word saved in the choice file: "installed", "link", "copy" or "fresh".
    pub fn word(self) -> &'static str {
        match self {
            Choice::Installed => "installed",
            Choice::Link => "link",
            Choice::Copy => "copy",
            Choice::Fresh => "fresh",
        }
    }

    pub fn parse(text: &str) -> Option<Choice> {
        match text.trim() {
            "installed" => Some(Choice::Installed),
            "link" => Some(Choice::Link),
            "copy" => Some(Choice::Copy),
            "fresh" => Some(Choice::Fresh),
            _ => None,
        }
    }
}

/// The folder holding the running exe, when it can be found.
fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

fn has_marker(dir: &Path) -> bool {
    PORTABLE_MARKERS.iter().any(|m| dir.join(m).is_file())
}

/// Whether the running exe is a portable build, whichever profile it uses.
pub fn is_portable_exe() -> bool {
    exe_dir().is_some_and(|dir| has_marker(&dir))
}

fn read_choice_in(dir: &Path) -> Option<Choice> {
    std::fs::read_to_string(dir.join(CHOICE_FILE)).ok().and_then(|text| Choice::parse(&text))
}

fn write_choice_in(dir: &Path, choice: Choice) -> io::Result<()> {
    let tmp = dir.join(format!("{CHOICE_FILE}.tmp"));
    std::fs::write(&tmp, choice.word())?;
    std::fs::rename(&tmp, dir.join(CHOICE_FILE))
}

/// The choice saved next to the exe, if any.
pub fn choice() -> Option<Choice> {
    exe_dir().and_then(|dir| read_choice_in(&dir))
}

/// The default and installed profile's folder: `<OS data dir>/chat.dissent.desktop`. On Windows that is
/// `%APPDATA%\chat.dissent.desktop`, as Tauri resolved it.
pub fn default_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|dir| dir.join(IDENTIFIER))
}

/// The folder of the installed app's profile on this computer. Only Windows builds have one here.
pub fn installed_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(IDENTIFIER))
    } else {
        None
    }
}

/// Whether the installed app's profile exists, so the options that use it can be offered.
pub fn installed_profile_exists() -> bool {
    installed_dir().is_some_and(|dir| dir.join(IDENTITY_FILE).is_file())
}

/// Whether a custom profile folder is set.
fn custom_dir_set() -> bool {
    std::env::var_os(DATA_DIR_ENV).is_some_and(|d| !d.is_empty())
}

/// The profile this process uses. `DISSENT_DATA_DIR` wins over everything. A portable exe follows its choice.
pub fn mode() -> Mode {
    let exe = exe_dir();
    mode_for(
        std::env::var_os(DATA_DIR_ENV),
        exe.as_deref().is_some_and(has_marker),
        exe.as_deref().and_then(read_choice_in),
        exe.as_deref().is_some_and(|dir| dir.join(PORTABLE_DIR).exists()),
        installed_profile_exists(),
    )
}

fn mode_for(custom: Option<OsString>, marker: bool, choice: Option<Choice>, portable_data: bool, installed: bool) -> Mode {
    if custom.is_some_and(|d| !d.is_empty()) {
        return Mode::Custom;
    }
    if !marker {
        return Mode::Default;
    }
    match choice {
        Some(Choice::Installed) if installed => Mode::Installed,
        // The installed profile has gone, so the choice can't be honoured. Ask again.
        Some(Choice::Installed) => Mode::Undecided,
        Some(Choice::Link | Choice::Copy | Choice::Fresh) => Mode::Portable,
        // A portable folder from before choices existed keeps working as it did.
        None if portable_data => Mode::Portable,
        None => Mode::Undecided,
    }
}

/// The folder that holds the profile for `mode`. The default and installed profiles use the app data folder
/// (the installed choice is only taken on Windows, where it is `%APPDATA%`, the same folder).
pub fn data_dir(mode: Mode) -> io::Result<PathBuf> {
    match mode {
        Mode::Default | Mode::Installed => default_dir().ok_or_else(|| io::Error::other("cannot find the app data folder")),
        Mode::Custom => Ok(PathBuf::from(std::env::var_os(DATA_DIR_ENV).unwrap_or_default())),
        Mode::Portable | Mode::Undecided => {
            Ok(exe_dir().ok_or_else(|| io::Error::other("cannot find the folder of the exe"))?.join(PORTABLE_DIR))
        }
    }
}

/// A portable profile that is still waiting for its copy. Its folder is created only when the copy succeeds.
pub fn copy_pending(mode: Mode) -> bool {
    mode == Mode::Portable && choice() == Some(Choice::Copy) && data_dir(mode).is_ok_and(|dir| !dir.exists())
}

/// Whether the profile in `data_dir` has no identity yet, so the passphrase screen asks for a new passphrase.
pub fn is_new_profile(data_dir: &Path) -> bool {
    !data_dir.join(IDENTITY_FILE).exists()
}

/// What the chooser shows: the saved choice, and whether the options that use the installed profile can be offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChooserInfo {
    pub choice: Option<Choice>,
    pub installed_profile: bool,
}

pub fn chooser_info() -> ChooserInfo {
    ChooserInfo { choice: choice(), installed_profile: installed_profile_exists() }
}

/// Saves the choice made on a portable exe's first run. The UI then restarts the app, so it starts in that mode.
pub fn choose(choice: Choice) -> Result<()> {
    if choice == Choice::Installed && !installed_profile_exists() {
        return Err("No Dissent profile was found on this computer.".into());
    }
    let dir = exe_dir().ok_or("Cannot find the folder of Dissent.exe.")?;
    write_choice_in(&dir, choice).map_err(|e| AppError::Message(format!("Cannot save the choice: {e}")))
}

/// The credential-store app name for the profile key.
const KEYCHAIN_APP: &str = "dissent";
/// The sealed identity file in the data dir. Its presence means a key must already exist for the folder.
const SEALED_IDENTITY: &str = "identity.bin";

/// Credential-store entry name for this data dir. The default dir uses "identity". A `DISSENT_DATA_DIR`
/// gets its own entry, named from the folder as `normal_dir` spells it, so the same folder typed another way
/// (slashes, case, a trailing slash, relative or absolute) finds the same key.
pub fn vault_profile(data_dir: &Path) -> String {
    if custom_dir_set() {
        keyed_name(&dissent_identity::vault::normal_dir(data_dir))
    } else {
        "identity".to_string()
    }
}

/// The entry names a folder's key may have had under an older build, from every spelling of the folder that
/// build could have been given: the path as typed, with either kind of slash, with and without a trailing slash, and
/// with the drive letter in either case. The key that sealed the data is one of these.
pub fn legacy_names(data_dir: &Path) -> Vec<String> {
    if !custom_dir_set() {
        return Vec::new();
    }
    dissent_identity::vault::spellings(data_dir).iter().map(|t| keyed_name(t)).collect()
}

fn keyed_name(text: &str) -> String {
    let hash = blake3::hash(text.as_bytes()).to_hex();
    format!("identity-{}", &hash.as_str()[..16])
}

/// The data key for this data dir. With no sealed identity yet, a new key is made under `vault_profile`'s name.
/// With one, the key is the entry that opens it: the normalised name first, then each legacy name. The key that
/// opens the data is never replaced by another, so a stray entry cannot take its place. When none opens the data,
/// this refuses and creates nothing.
pub fn open_vault(data_dir: &Path) -> Result<Vault> {
    open_vault_in(KEYCHAIN_APP, data_dir, &vault_profile(data_dir), &legacy_names(data_dir))
}

/// `open_vault` for one credential-store app and the names it should use. Tests pass their own.
fn open_vault_in(app: &str, data_dir: &Path, name: &str, legacy: &[String]) -> Result<Vault> {
    let identity = data_dir.join(SEALED_IDENTITY);
    if !identity.exists() {
        // A new key beside sealed data would leave that data unreadable, so it is refused before any key is made.
        if dissent_core::sealed_data_present(data_dir) {
            return Err(dissent_core::SEALED_WITHOUT_IDENTITY.into());
        }
        return Vault::open(app, name).map_err(AppError::msg);
    }
    // The normalised entry stays as it is when it opens the data.
    if let Some(vault) = opens(app, name, &identity)? {
        return Ok(vault);
    }
    for candidate in legacy.iter().filter(|c| c.as_str() != name) {
        if let Some(vault) = opens(app, candidate, &identity)? {
            // Copied to the normalised name, which did not open the data. The old entry is kept. A copy that fails
            // is an error: the normalised name must hold the key before the profile opens.
            Vault::replace_key(app, candidate, name)
                .map_err(|e| AppError::Message(format!("could not copy the profile key to its new name: {e}")))?;
            return Ok(vault);
        }
    }
    Err("This profile's key isn't in this computer's credential store. Open the profile on the computer that made it, or restore its key there.".into())
}

/// The key in the entry `profile`, when it opens the identity file. `None` when the entry is missing or does not open it.
/// A credential store that cannot be read (locked, access denied, or not available) is an error, not a missing key, so
/// the message says that instead.
fn opens(app: &str, profile: &str, identity: &Path) -> Result<Option<Vault>> {
    opens_read(Vault::open_existing(app, profile), identity)
}

/// `opens` once the store has answered: a key, no entry, or a read error. A read error is not a missing key.
fn opens_read(read: std::result::Result<Option<Vault>, IdentityError>, identity: &Path) -> Result<Option<Vault>> {
    let vault = match read {
        Ok(Some(vault)) => vault,
        Ok(None) => return Ok(None),
        Err(e) => {
            return Err(AppError::Message(format!(
                "This computer's credential store couldn't be read ({e}). It may be locked, or Dissent may not be allowed to use it. \
                 Unlock it or allow access, then start Dissent again. Nothing was changed."
            )))
        }
    };
    Ok(keystore::load(identity, &vault).ok().map(|_| vault))
}

/// The lock a running profile holds. The OS releases it when the process exits.
#[derive(Debug)]
pub struct ProfileLock(#[allow(dead_code)] File);

/// Takes the lock on `data_dir`. `None` means another process has this profile open.
pub fn lock(data_dir: &Path) -> io::Result<Option<ProfileLock>> {
    let file = OpenOptions::new().create(true).write(true).truncate(false).open(data_dir.join(LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(ProfileLock(file))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// What a passphrase opened.
pub enum Unlock {
    /// The profile is open. Start its engine with [`Services::start_engine`].
    Open(Arc<Services>),
    /// This portable profile is a new device of the user's identity: show [`PortableLink::code`], have the installed
    /// app approve it, then [`PortableLink::finish`] with the grant it gives.
    Link(Box<PortableLink>),
}

/// A linked portable profile waiting for its grant. Holds the passphrase vault and the new device's secret key, in
/// memory only.
pub struct PortableLink {
    data_dir: PathBuf,
    vault: Arc<Vault>,
    request: Mutex<Option<PendingDevice>>,
    options: EngineOptions,
}

impl PortableLink {
    /// A new link code to show or paste on a device that holds the root key. Each call starts a new link.
    pub fn code(&self) -> Result<String> {
        let request = dissent_core::start_device_link(&crate::identity::default_device_name())?;
        let link = request.link()?;
        *self.request.lock().unwrap_or_else(|e| e.into_inner()) = Some(request);
        Ok(link)
    }

    /// Takes the grant, saves the identity under the passphrase vault, and opens the profile. A grant for another
    /// code is refused; get a new code then.
    pub fn finish(&self, grant: &str) -> Result<Arc<Services>> {
        let request = self
            .request
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or("No device link is in progress. Get a new link code.")?;
        let identity = request.finish(grant).map_err(|e| AppError::Message(format!("That grant does not match this link: {e}")))?;
        keystore::save(&identity, &self.data_dir.join(IDENTITY_FILE), &self.vault)?;
        Ok(Services::ready(
            Mode::Portable,
            self.data_dir.clone(),
            self.vault.clone(),
            identity,
            None,
            self.options.clone(),
        ))
    }
}

/// Opens a portable profile with its passphrase. A wrong passphrase is refused and nothing starts. A new profile needs
/// [`MIN_PASSPHRASE`] characters; with the `copy` choice it is copied from the installed profile (which must be closed),
/// with `link` it waits for a device grant. The profile folder's lock is held by the process from
/// [`Services::startup`] on.
pub async fn unlock_portable(data_dir: &Path, passphrase: String) -> Result<Unlock> {
    unlock_portable_with(data_dir, passphrase, choice(), EngineOptions::from_env()).await
}

pub(crate) async fn unlock_portable_with(data_dir: &Path, passphrase: String, choice: Option<Choice>, options: EngineOptions) -> Result<Unlock> {
    let data_dir = data_dir.to_path_buf();
    let creating = is_new_profile(&data_dir);
    if creating && passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(AppError::Message(format!("Use at least {MIN_PASSPHRASE} characters.")));
    }
    match (creating, choice) {
        (true, Some(Choice::Copy)) => {
            let salt: [u8; 16] = rand::random();
            let vault = derive(passphrase, salt).await?;
            copy_installed(&data_dir, vault, salt, options).await.map(Unlock::Open)
        }
        (true, Some(Choice::Link)) => {
            let salt = salt(&data_dir, true)?;
            let vault = derive(passphrase, salt).await?;
            Ok(Unlock::Link(Box::new(PortableLink { data_dir, vault: Arc::new(vault), request: Mutex::new(None), options })))
        }
        _ => {
            let salt = salt(&data_dir, creating)?;
            let vault = derive(passphrase, salt).await?;
            let identity = keystore::load_or_create(&data_dir.join(IDENTITY_FILE), now_ms()?, &vault).map_err(|e| match e {
                IdentityError::Crypto(_) => AppError::from("That passphrase is wrong."),
                other => other.into(),
            })?;
            Ok(Unlock::Open(Services::ready(Mode::Portable, data_dir, Arc::new(vault), identity, None, options)))
        }
    }
}

/// Copies the installed profile into this portable folder under the passphrase vault. The installed app must be
/// closed. Nothing is written into the folder until the copy has been verified, and the installed profile is
/// only read.
async fn copy_installed(data_dir: &Path, vault: Vault, salt: [u8; 16], options: EngineOptions) -> Result<Arc<Services>> {
    let source = installed_dir()
        .filter(|dir| dir.join(IDENTITY_FILE).is_file())
        .ok_or("No Dissent profile was found on this computer.")?;
    // The installed app holds this lock while it runs, so the copy never reads a profile that is changing.
    let installed = lock(&source)?.ok_or("Close Dissent on this computer first, then try again.")?;
    let dest = data_dir.to_path_buf();
    let (vault, identity) = tokio::task::spawn_blocking(move || -> Result<(Vault, Identity)> {
        // Held until the copy is finished, then released.
        let _installed = installed;
        let from = Vault::open("dissent", INSTALLED_KEY_ENTRY).map_err(AppError::msg)?;
        copy_profile(&source, &from, &dest, &vault, |staged| {
            std::fs::write(staged.join(SALT_FILE), salt).map_err(CoreError::from)
        })?;
        let identity = keystore::load(&dest.join(IDENTITY_FILE), &vault)?;
        Ok((vault, identity))
    })
    .await
    .map_err(AppError::msg)??;
    // The portable folder was not locked while the copy was pending. Lock it now, for the life of the services.
    let portable = lock(data_dir)?.ok_or("Another copy of Dissent is using this folder.")?;
    Ok(Services::ready(Mode::Portable, data_dir.to_path_buf(), Arc::new(vault), identity, Some(portable), options))
}

/// Argon2 takes about a second, so it runs off the async runtime.
async fn derive(passphrase: String, salt: [u8; 16]) -> Result<Vault> {
    tokio::task::spawn_blocking(move || Vault::from_passphrase(&passphrase, &salt))
        .await
        .map_err(AppError::msg)?
        .map_err(AppError::from)
}

/// The 16-byte Argon2 salt kept beside the profile. The salt is not secret. A new profile gets a fresh one.
fn salt(data_dir: &Path, creating: bool) -> Result<[u8; 16]> {
    let path = data_dir.join(SALT_FILE);
    match std::fs::read(&path) {
        Ok(bytes) => <[u8; 16]>::try_from(bytes.as_slice()).map_err(|_| AppError::from("The profile's salt file is damaged.")),
        Err(e) if e.kind() == io::ErrorKind::NotFound && creating => {
            let salt: [u8; 16] = rand::random();
            std::fs::write(&path, salt)?;
            Ok(salt)
        }
        Err(e) => Err(AppError::Message(format!("cannot read the profile's salt file: {e}"))),
    }
}

#[cfg(test)]
mod key_name_tests {
    use super::*;
    use dissent_identity::Identity;

    const APP: &str = "dissent-profile-test";
    /// The keychain tests share one credential store, so they run one at a time even under the parallel runner.
    static KEYCHAIN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dissent-key-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn forget(names: &[&str]) {
        for name in names {
            let _ = Vault::delete_key(APP, name);
        }
    }

    #[test]
    #[cfg(windows)]
    fn one_folder_has_one_key_name_however_it_is_typed() {
        assert_eq!(
            keyed_name(&dissent_identity::vault::normal_dir(Path::new(r"C:\Dissent\dev"))),
            keyed_name(&dissent_identity::vault::normal_dir(Path::new("C:/Dissent/dev/")))
        );
    }

    #[test]
    fn the_legacy_names_cover_the_spellings_of_the_folder() {
        // The spelling the old build hashed, and the other spellings of the same folder, are all candidates.
        let names = legacy_names_for_text(r"C:\Dissent\dev\");
        assert!(names.contains(&keyed_name(r"C:\Dissent\dev\")));
        assert!(names.contains(&keyed_name("C:/Dissent/dev")));
        assert!(names.contains(&keyed_name("c:/Dissent/dev/")));
    }

    /// The candidate names for one spelling, without the environment: the same expansion `legacy_names` does.
    fn legacy_names_for_text(raw: &str) -> Vec<String> {
        dissent_identity::vault::spellings(Path::new(raw)).iter().map(|t| keyed_name(t)).collect()
    }

    /// Touches the credential store under a test app name, so it is ignored by default. A real identity sealed under
    /// the forward-slash name, a stray empty key under the backslash name, and the normalised name missing: the real key
    /// is chosen whatever order the candidates come in, and it is copied to the normalised name.
    #[test]
    #[ignore]
    fn the_key_that_opens_the_data_wins_over_a_stray_one() {
        let _serial = KEYCHAIN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("choose");
        let (norm, back, fwd) = ("key-norm-test", "key-back-test", "key-fwd-test");
        forget(&[norm, back, fwd]);
        let real = Vault::open(APP, fwd).unwrap();
        keystore::save(&Identity::create(1), &dir.join(SEALED_IDENTITY), &real).unwrap();
        let _stray = Vault::open(APP, back).unwrap();
        for order in [vec![back.to_string(), fwd.to_string()], vec![fwd.to_string(), back.to_string()]] {
            forget(&[norm]);
            let vault = open_vault_in(APP, &dir, norm, &order).unwrap();
            assert!(keystore::load(&dir.join(SEALED_IDENTITY), &vault).is_ok(), "the chosen key opens the identity");
            let copied = Vault::open_existing(APP, norm).unwrap().expect("copied to the normalised name");
            assert!(keystore::load(&dir.join(SEALED_IDENTITY), &copied).is_ok());
        }
        forget(&[norm, back, fwd]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Touches the credential store under a test app name, so it is ignored by default. A normalised entry that
    /// already opens the data is kept as it is, even when a stray legacy entry is also present.
    #[test]
    #[ignore]
    fn a_normalised_key_that_opens_the_data_is_never_overwritten() {
        let _serial = KEYCHAIN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("keep");
        let (norm, fwd) = ("key-keep-norm-test", "key-keep-fwd-test");
        forget(&[norm, fwd]);
        let real = Vault::open(APP, norm).unwrap();
        keystore::save(&Identity::create(1), &dir.join(SEALED_IDENTITY), &real).unwrap();
        let other = Vault::open(APP, fwd).unwrap();
        let _ = other;
        let before = Vault::open_existing(APP, norm).unwrap().unwrap();
        let vault = open_vault_in(APP, &dir, norm, &[fwd.to_string()]).unwrap();
        assert!(keystore::load(&dir.join(SEALED_IDENTITY), &vault).is_ok());
        let after = Vault::open_existing(APP, norm).unwrap().unwrap();
        assert!(keystore::load(&dir.join(SEALED_IDENTITY), &after).is_ok());
        assert!(keystore::load(&dir.join(SEALED_IDENTITY), &before).is_ok());
        forget(&[norm, fwd]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Touches the credential store under a test app name, so it is ignored by default. When no entry opens the
    /// data, the open refuses, and no entry is created under the normalised name.
    #[test]
    #[ignore]
    fn sealed_data_that_no_key_opens_refuses_and_creates_nothing() {
        let _serial = KEYCHAIN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("refuse");
        let (norm, stray) = ("key-refuse-norm-test", "key-refuse-stray-test");
        forget(&[norm, stray]);
        std::fs::write(dir.join(SEALED_IDENTITY), b"sealed").unwrap();
        let _ = Vault::open(APP, stray).unwrap();
        let err = open_vault_in(APP, &dir, norm, &[stray.to_string()]).expect_err("refused").to_string();
        assert!(err.contains("isn't in this computer's credential store"), "{err}");
        assert!(Vault::open_existing(APP, norm).unwrap().is_none(), "no key was created");
        forget(&[norm, stray]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dissent-profile-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    #[ignore] // uses the OS credential store, which CI's Linux runner lacks
    fn a_missing_identity_beside_sealed_data_is_refused_and_no_key_is_made() {
        const APP: &str = "dissent-profile-test";
        let dir = scratch("sealed");
        std::fs::create_dir_all(dir.join("profiles").join("root")).unwrap();
        std::fs::write(dir.join("profiles").join("root").join("store.bin"), b"sealed").unwrap();
        let name = "dissent-profile-test-sealed";
        let err = open_vault_in(APP, &dir, name, &[]).expect_err("refused").to_string();
        assert_eq!(err, dissent_core::SEALED_WITHOUT_IDENTITY);
        assert!(Vault::open_existing(APP, name).unwrap().is_none(), "no key was made under the test name");
        assert!(!dir.join(SEALED_IDENTITY).exists(), "no identity file was made");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_keychain_read_error_is_not_reported_as_a_missing_key() {
        let identity = scratch("unreadable").join(SEALED_IDENTITY);
        let denied = dissent_identity::IdentityError::Keychain("access denied".into());
        let err = opens_read(Err(denied), &identity).expect_err("a store that cannot be read is an error").to_string();
        assert!(err.contains("couldn't be read") && err.contains("access denied"), "{err}");
        assert!(!err.contains("isn't in this computer"), "{err}");
        assert!(opens_read(Ok(None), &identity).unwrap().is_none(), "no entry is still just a missing key");
    }

    #[test]
    fn a_second_lock_on_one_dir_is_refused_and_another_dir_is_free() {
        let dir = scratch("lock");
        let other = scratch("lock-other");
        let first = lock(&dir).unwrap();
        assert!(first.is_some());
        assert!(lock(&dir).unwrap().is_none());
        assert!(lock(&other).unwrap().is_some());
        drop(first);
        assert!(lock(&dir).unwrap().is_some());
    }

    #[test]
    fn a_portable_marker_beside_the_exe_selects_portable_only_once_a_choice_is_made() {
        // Without a marker the exe is the default profile, whatever the choice file says.
        assert_eq!(mode_for(None, false, Some(Choice::Link), false, false), Mode::Default);
        // With a marker and no choice on a new folder, the chooser runs.
        assert_eq!(mode_for(None, true, None, false, false), Mode::Undecided);
        // A portable folder from before choices existed keeps working.
        assert_eq!(mode_for(None, true, None, true, false), Mode::Portable);
        assert_eq!(mode_for(None, true, Some(Choice::Fresh), false, false), Mode::Portable);
        assert_eq!(mode_for(None, true, Some(Choice::Link), false, false), Mode::Portable);
        assert_eq!(mode_for(None, true, Some(Choice::Copy), false, false), Mode::Portable);
    }

    #[test]
    fn the_installed_choice_needs_the_installed_profile() {
        assert_eq!(mode_for(None, true, Some(Choice::Installed), false, true), Mode::Installed);
        // The installed profile is gone, so the chooser runs again instead of creating one.
        assert_eq!(mode_for(None, true, Some(Choice::Installed), false, false), Mode::Undecided);
    }

    #[test]
    fn dissent_data_dir_wins_over_everything() {
        assert_eq!(mode_for(Some("some-dir".into()), true, Some(Choice::Installed), true, true), Mode::Custom);
        assert_eq!(mode_for(Some("".into()), true, Some(Choice::Fresh), false, false), Mode::Portable);
    }

    #[test]
    fn the_choice_file_is_saved_read_back_and_junk_is_ignored() {
        let dir = scratch("choice");
        assert_eq!(read_choice_in(&dir), None);
        for choice in [Choice::Installed, Choice::Link, Choice::Copy, Choice::Fresh] {
            write_choice_in(&dir, choice).unwrap();
            assert_eq!(read_choice_in(&dir), Some(choice));
        }
        std::fs::write(dir.join(CHOICE_FILE), "something else").unwrap();
        assert_eq!(read_choice_in(&dir), None);
    }

    #[test]
    fn the_salt_is_made_once_and_read_back() {
        let dir = scratch("salt");
        assert!(salt(&dir, false).is_err());
        let made = salt(&dir, true).unwrap();
        assert_eq!(salt(&dir, false).unwrap(), made);
    }

    #[test]
    fn a_wrong_passphrase_fails_as_crypto() {
        let dir = scratch("passphrase");
        let path = dir.join(IDENTITY_FILE);
        let right = Vault::from_passphrase("correct horse", &[7; 16]).unwrap();
        keystore::load_or_create(&path, 1, &right).unwrap();
        let wrong = Vault::from_passphrase("battery staple", &[7; 16]).unwrap();
        assert!(matches!(keystore::load(&path, &wrong), Err(IdentityError::Crypto(_))));
    }

    #[test]
    fn a_copy_reseals_under_the_passphrase_and_the_original_is_unchanged() {
        let root = scratch("copy-source");
        let dest = scratch("copy-dest").join(PORTABLE_DIR);
        let keychain = Vault::from_passphrase("stand-in for the keychain key", &[3; 16]).unwrap();
        let identity = Identity::create(1);
        keystore::save(&identity, &root.join(IDENTITY_FILE), &keychain).unwrap();
        let before = std::fs::read(root.join(IDENTITY_FILE)).unwrap();

        let passphrase = Vault::from_passphrase("correct horse", &[9; 16]).unwrap();
        copy_profile(&root, &keychain, &dest, &passphrase, |_| Ok(())).unwrap();

        // The original is untouched, and still opens only with the keychain key.
        assert_eq!(std::fs::read(root.join(IDENTITY_FILE)).unwrap(), before);
        assert!(keystore::load(&root.join(IDENTITY_FILE), &keychain).is_ok());
        // The copy opens with the passphrase, derived again from the same salt.
        let again = Vault::from_passphrase("correct horse", &[9; 16]).unwrap();
        assert_eq!(keystore::load(&dest.join(IDENTITY_FILE), &again).unwrap().device_id(), identity.device_id());
        assert!(keystore::load(&dest.join(IDENTITY_FILE), &keychain).is_err());
    }
}

#[cfg(test)]
mod portable_tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dissent-portable-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn opened(unlock: Unlock) -> Arc<Services> {
        match unlock {
            Unlock::Open(services) => services,
            Unlock::Link(_) => panic!("expected an open profile"),
        }
    }

    #[tokio::test]
    async fn a_fresh_portable_profile_opens_with_its_passphrase_only() {
        let dir = scratch("fresh");
        let options = EngineOptions::for_tests();
        let short = unlock_portable_with(&dir, "short".into(), Some(Choice::Fresh), options.clone()).await;
        assert!(short.err().unwrap().to_string().contains("at least 8"));
        let first = opened(unlock_portable_with(&dir, "correct horse".into(), Some(Choice::Fresh), options.clone()).await.unwrap());
        let device = first.identity().device_id();
        assert!(!is_new_profile(&dir) && dir.join(SALT_FILE).is_file());
        drop(first);
        let wrong = unlock_portable_with(&dir, "battery staple".into(), Some(Choice::Fresh), options.clone()).await;
        assert_eq!(wrong.err().unwrap().to_string(), "That passphrase is wrong.");
        // An existing profile takes any length: the rule is for new passphrases.
        let again = opened(unlock_portable_with(&dir, "correct horse".into(), Some(Choice::Fresh), options).await.unwrap());
        assert_eq!(again.identity().device_id(), device);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_linked_portable_profile_waits_for_a_grant_and_refuses_a_wrong_one() {
        let dir = scratch("link");
        let link = match unlock_portable_with(&dir, "correct horse".into(), Some(Choice::Link), EngineOptions::for_tests()).await.unwrap() {
            Unlock::Link(link) => link,
            Unlock::Open(_) => panic!("a link choice waits for its grant"),
        };
        assert!(link.finish("dissent://link/nothing").is_err(), "no code was made yet");
        let code = link.code().unwrap();
        assert!(code.starts_with("dissent://"), "{code}");
        assert!(link.finish("not a grant").is_err());
        assert!(is_new_profile(&dir), "nothing is saved before a grant");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
