//! Frontend-agnostic desktop app services: profile and data folder, vault, identity, engine lifecycle (start, restart,
//! shutdown), network and Tor, voice and mic test, settings stores, pictures, attachments, update policy, device
//! conditions. No UI types: nothing here shows a window or a dialog, it returns values the UI renders. See
//! `docs/design/20-native-ui-iced.md`.
//!
//! The UI calls [`Services::startup`] once, renders the [`Startup`] it gets, and starts the engine with
//! [`Services::start_engine`]. Engine reads and writes go straight to [`dissent_core::Engine`]; the modules here hold
//! what is more than one engine call.

pub mod attachments;
pub mod badge;
pub mod deep_link;
pub mod device_conditions;
pub mod disclaimer;
pub mod error;
pub mod identity;
pub mod links;
pub mod mic_test;
pub mod network;
pub mod pictures;
pub mod profile;
pub mod secret_clipboard;
pub mod shell_settings;
pub mod storage;
pub mod tor;
pub mod updates;
pub mod voice;
pub mod voice_settings;
pub mod website_handles;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};

use dissent_core::{Engine, EngineEvent, PendingDevice, Status, Timings};
use dissent_identity::{keystore, Identity, Vault};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{info, warn};

pub use dissent_core;
pub use error::{AppError, Result};
pub use profile::Mode;

use network::NetworkSettings;
use profile::ProfileLock;
use secret_clipboard::SecretClipboard;
use shell_settings::{ShellSettingsInput, ShellState, ShellView};
use tor::Tor;
use voice::Voice;
use website_handles::HandleChecks;

/// Quiet time after which an online status reads as idle.
pub const AUTO_IDLE_AFTER: Duration = Duration::from_secs(10 * 60);
/// How often the auto-idle check runs.
const IDLE_CHECK_EVERY: Duration = Duration::from_secs(15);

/// What the UI must show first.
pub enum Startup {
    /// The profile is open: start the engine with [`Services::start_engine`].
    Ready(Arc<Services>),
    /// A portable profile waits for its passphrase: [`profile::unlock_portable`]. [`profile::is_new_profile`] says
    /// whether to ask for a new one. The folder's lock is held for the life of the process.
    NeedsPassphrase { data_dir: PathBuf },
    /// A portable exe's first run: show the chooser ([`profile::chooser_info`]), save with [`profile::choose`], then
    /// restart the app.
    ChooseProfile,
    /// A portable copy of the installed profile is pending: ask for a new passphrase, then
    /// [`profile::unlock_portable`] copies. The folder does not exist yet.
    CopyPending { data_dir: PathBuf },
    /// Another process has this profile open. The UI hands its arguments to that process and exits.
    SecondInstance,
    /// The profile could not be opened. The message says why; nothing was changed.
    Failed(String),
}

impl std::fmt::Debug for Startup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Startup::Ready(s) => f.debug_tuple("Ready").field(&s.data_dir).finish(),
            Startup::NeedsPassphrase { data_dir } => f.debug_struct("NeedsPassphrase").field("data_dir", data_dir).finish(),
            Startup::ChooseProfile => f.write_str("ChooseProfile"),
            Startup::CopyPending { data_dir } => f.debug_struct("CopyPending").field("data_dir", data_dir).finish(),
            Startup::SecondInstance => f.write_str("SecondInstance"),
            Startup::Failed(e) => f.debug_tuple("Failed").field(e).finish(),
        }
    }
}

/// How the engine is started.
#[derive(Clone, Debug)]
pub struct EngineOptions {
    /// Bind loopback only, with no relays and no DHT (`DISSENT_LOOPBACK=1`). Tests always set it.
    pub loopback: bool,
    /// The engine's intervals. The app runs on `Timings::default()`.
    pub timings: Timings,
    /// The default download folder. `None` picks it from the profile mode ([`attachments::default_download_dir`]);
    /// `Some(None)` keeps the profile's own folder.
    pub download_dir: Option<Option<PathBuf>>,
    /// Run the device-conditions and auto-idle watchers.
    pub watchers: bool,
}

impl EngineOptions {
    /// What the app runs with: the production intervals, loopback from `DISSENT_LOOPBACK`.
    pub fn from_env() -> Self {
        EngineOptions { loopback: network::loopback_from_env(), timings: Timings::default(), download_dir: None, watchers: true }
    }

    /// Loopback only, fast intervals, downloads in the profile, no watchers.
    pub fn for_tests() -> Self {
        EngineOptions {
            loopback: true,
            timings: dissent_core::test_support::fast_timings(),
            download_dir: Some(None),
            watchers: false,
        }
    }
}

/// What [`Services::startup_with`] opens.
pub struct StartupConfig {
    pub mode: Mode,
    /// The profile folder. `None` resolves it from the mode ([`profile::data_dir`]).
    pub data_dir: Option<PathBuf>,
    /// The data key. `None` takes it from the OS credential store ([`profile::open_vault`]). Tests pass
    /// `Vault::ephemeral_for_tests()`.
    pub vault: Option<Arc<Vault>>,
    pub options: EngineOptions,
}

impl StartupConfig {
    /// The app's own: the mode from the environment and the exe's folder.
    pub fn from_env() -> Self {
        StartupConfig { mode: profile::mode(), data_dir: None, vault: None, options: EngineOptions::from_env() }
    }
}

/// The app's services: one per open profile. Replaces the Tauri app's managed state. It holds no reference to the UI.
pub struct Services {
    mode: Mode,
    data_dir: PathBuf,
    vault: Arc<Vault>,
    identity: Mutex<Identity>,
    engine: RwLock<Option<Engine>>,
    generation: AtomicU64,
    /// Serialises start, restart and shutdown, so two can never run the engine twice.
    lifecycle: tokio::sync::Mutex<()>,
    tor: Tor,
    voice: Voice,
    shell: ShellState,
    handle_checks: HandleChecks,
    clipboard: SecretClipboard,
    last_input: Mutex<Instant>,
    pending_link: Mutex<Option<PendingDevice>>,
    /// The watcher of the running engine's events, and the device-conditions and auto-idle watchers.
    engine_watch: Mutex<Option<JoinHandle<()>>>,
    watchers: Mutex<Vec<JoinHandle<()>>>,
    options: EngineOptions,
    _lock: Option<ProfileLock>,
}

impl Services {
    /// Resolves the profile mode and folder, takes the profile's lock, opens the vault and the identity. Starts no
    /// engine and shows nothing.
    pub fn startup() -> Startup {
        Self::startup_with(StartupConfig::from_env())
    }

    /// [`Services::startup`] for a given mode, folder and vault.
    pub fn startup_with(config: StartupConfig) -> Startup {
        let StartupConfig { mode, data_dir, vault, options } = config;
        if mode == Mode::Undecided {
            return Startup::ChooseProfile;
        }
        let data_dir = match data_dir.map_or_else(|| profile::data_dir(mode), Ok) {
            Ok(dir) => dir,
            Err(e) => return Startup::Failed(format!("Dissent cannot find its data folder: {e}")),
        };
        // A portable copy that is still pending has no folder yet. The copy creates it, so nothing is made here.
        if mode == Mode::Portable && vault.is_none() && profile::copy_pending(mode) {
            return Startup::CopyPending { data_dir };
        }
        if let Err(e) = std::fs::create_dir_all(&data_dir) {
            return Startup::Failed(format!("Dissent cannot create its data folder: {e}"));
        }
        let lock = match profile::lock(&data_dir) {
            Ok(Some(lock)) => lock,
            Ok(None) => {
                warn!("this profile is open in another Dissent process");
                return Startup::SecondInstance;
            }
            Err(e) => return Startup::Failed(format!("Dissent cannot lock its data folder: {e}")),
        };
        info!(dir = %data_dir.display(), ?mode, "data dir");
        let vault = match vault {
            Some(vault) => vault,
            // A portable profile has no credential-store entry. It waits for the passphrase. Its lock is held for
            // the life of the process, as the Tauri app held it from before its window.
            None if mode == Mode::Portable => {
                std::mem::forget(lock);
                return Startup::NeedsPassphrase { data_dir };
            }
            // The data key comes from the OS credential store. Without one we refuse rather than write plaintext.
            None => match profile::open_vault(&data_dir) {
                Ok(vault) => Arc::new(vault),
                Err(e) => {
                    tracing::error!(error = %e, "no key for the identity; refusing to start");
                    return Startup::Failed(e.to_string());
                }
            },
        };
        let identity = match error::now_ms().and_then(|now| Ok(keystore::load_or_create(&data_dir.join("identity.bin"), now, &vault)?)) {
            Ok(identity) => identity,
            Err(e) => return Startup::Failed(e.to_string()),
        };
        Startup::Ready(Services::ready(mode, data_dir, vault, identity, Some(lock), options))
    }

    /// Services for an open profile, with no engine yet.
    pub(crate) fn ready(
        mode: Mode,
        data_dir: PathBuf,
        vault: Arc<Vault>,
        identity: Identity,
        lock: Option<ProfileLock>,
        options: EngineOptions,
    ) -> Arc<Services> {
        Arc::new(Services {
            mode,
            voice: Voice::new(data_dir.clone()),
            shell: ShellState::new(&data_dir, mode),
            data_dir,
            vault,
            identity: Mutex::new(identity),
            engine: RwLock::new(None),
            generation: AtomicU64::new(0),
            lifecycle: tokio::sync::Mutex::new(()),
            tor: Tor::default(),
            handle_checks: HandleChecks::default(),
            clipboard: SecretClipboard::default(),
            last_input: Mutex::new(Instant::now()),
            pending_link: Mutex::new(None),
            engine_watch: Mutex::new(None),
            watchers: Mutex::new(Vec::new()),
            options,
            _lock: lock,
        })
    }

    /// Starts the engine on the current identity, or returns the running one. Moves data from before per-identity
    /// folders, hardens the data folder, starts Tor first in Tor mode, and tells the new engine the device
    /// conditions, the photo-metadata choice and the voice setup.
    pub async fn start_engine(self: &Arc<Self>) -> Result<Engine> {
        let _gate = self.lifecycle.lock().await;
        if let Some(engine) = self.engine() {
            return Ok(engine);
        }
        let identity = self.identity();
        let profile = storage::profile_dir(&self.data_dir, &identity);
        storage::migrate_legacy(&self.data_dir, &profile)?;
        // On Unix the data folder and everything in it are the user's only (0700 folders, 0600 files).
        dissent_core::harden_folder(&self.data_dir);
        self.start_inner(identity).await
    }

    /// Stops the running engine and starts one on `identity`, with the saved network settings. The identity's data
    /// folder is reused, so an earlier identity's data comes back when it is restored. The caller saves the identity
    /// first when it is new.
    pub async fn restart_engine(self: &Arc<Self>, identity: Identity) -> Result<Engine> {
        let _gate = self.lifecycle.lock().await;
        self.voice.stop().await;
        self.stop_engine().await;
        self.start_inner(identity).await
    }

    /// Stops the engine, the voice devices, the mic test and the built-in Tor. Called when the app quits and before an
    /// update installs. The services stay usable: [`Services::start_engine`] starts again.
    pub async fn shutdown(&self) {
        let _gate = self.lifecycle.lock().await;
        mic_test::stop(&self.voice).await;
        self.voice.stop().await;
        self.stop_engine().await;
        for task in lock(&self.watchers).drain(..) {
            task.abort();
        }
        // The built-in Tor is a program of its own, which would outlive the app.
        self.tor.stop().await;
    }

    /// The running engine. `None` before the first start and while it restarts.
    pub fn engine(&self) -> Option<Engine> {
        self.engine.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The running engine, or [`AppError::NoEngine`].
    pub fn require_engine(&self) -> Result<Engine> {
        self.engine().ok_or(AppError::NoEngine)
    }

    /// Bumps on every engine (re)start, so the UI can key its event subscription (`Engine::subscribe`) on it.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn identity(&self) -> Identity {
        lock(&self.identity).clone()
    }

    pub fn identity_path(&self) -> PathBuf {
        self.data_dir.join("identity.bin")
    }

    /// The data key that seals this profile's files.
    pub fn vault(&self) -> &Arc<Vault> {
        &self.vault
    }

    pub fn tor(&self) -> &Tor {
        &self.tor
    }

    pub fn voice(&self) -> &Voice {
        &self.voice
    }

    pub fn shell(&self) -> &ShellState {
        &self.shell
    }

    pub fn clipboard(&self) -> &SecretClipboard {
        &self.clipboard
    }

    pub fn handle_checks(&self) -> &HandleChecks {
        &self.handle_checks
    }

    pub(crate) fn pending_link(&self) -> &Mutex<Option<PendingDevice>> {
        &self.pending_link
    }

    /// The saved network settings.
    pub fn network_settings(&self) -> NetworkSettings {
        network::load(&self.data_dir)
    }

    /// Checks and saves the network settings, then restarts the engine on them. Invalid settings are refused before
    /// anything changes. Returns what was saved and the new engine.
    pub async fn set_network_settings(self: &Arc<Self>, settings: &NetworkSettings) -> Result<(NetworkSettings, Engine)> {
        let saved = network::save(&self.data_dir, settings)?;
        let engine = self.restart_engine(self.identity()).await?;
        Ok((saved, engine))
    }

    /// The relays in Settings, with what the running engine measured.
    pub fn relay_status(&self) -> network::RelayStatus {
        network::relay_status(&self.network_settings(), self.engine().as_ref())
    }

    /// How this device hides its IP now, and in Tor mode whether Tor is up.
    pub async fn privacy_status(&self) -> tor::PrivacyStatus {
        self.tor.privacy_status(&self.network_settings()).await
    }

    /// Applies a shell settings change (see [`ShellState::apply`]) and tells the running engine the photo choice.
    pub fn apply_shell(&self, input: ShellSettingsInput, set_start_at_login: impl FnOnce(bool) -> Result<()>) -> Result<ShellView> {
        let view = self.shell.apply(input, set_start_at_login)?;
        if let Some(engine) = self.engine() {
            engine.set_keep_photo_metadata(view.keep_photo_metadata);
        }
        Ok(view)
    }

    /// Window input: ends auto-idle. The UI calls it on input, throttled. A missing engine is fine here.
    pub fn record_activity(&self) {
        *lock(&self.last_input) = Instant::now();
        if let Some(engine) = self.engine() {
            engine.set_auto_idle(false);
        }
    }

    /// Sets our status. `until_ms` ends a timed status, after which it reads as online. Counts as input.
    pub fn set_status(&self, status: Status, until_ms: Option<u64>) -> Result<()> {
        *lock(&self.last_input) = Instant::now();
        Ok(self.require_engine()?.set_status(status, until_ms)?)
    }

    /// Whether the window has had no input for [`AUTO_IDLE_AFTER`].
    pub fn input_idle(&self) -> bool {
        lock(&self.last_input).elapsed() >= AUTO_IDLE_AFTER
    }

    /// Runs the voice thread to match the running engine's call. [`Services`] does this on every call change itself;
    /// the UI calls it only after it changed mute or the call in a way the engine does not announce.
    pub async fn sync_voice(&self) {
        self.voice.sync(self.engine()).await;
    }

    /// Takes the engine out and shuts it down. Under the lifecycle gate.
    async fn stop_engine(&self) {
        if let Some(watch) = lock(&self.engine_watch).take() {
            watch.abort();
        }
        let old = self.engine.write().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(old) = old {
            if let Err(e) = old.shutdown().await {
                warn!(error = %e, "the engine did not shut down cleanly");
            }
        }
    }

    /// Starts an engine on `identity`. Under the lifecycle gate, with no engine running.
    async fn start_inner(self: &Arc<Self>, identity: Identity) -> Result<Engine> {
        let profile = storage::profile_dir(&self.data_dir, &identity);
        std::fs::create_dir_all(&profile)?;
        info!(dir = %profile.display(), "engine data dir");
        let settings = self.network_settings();
        // In Tor mode the bridge must run before the engine starts: it is the engine's only way out.
        let tor_proxy = self.tor.proxy_for(&settings, &profile).await?;
        let download_dir = self.options.download_dir.clone().unwrap_or_else(|| attachments::default_download_dir(self.mode));
        let (engine, rx) = Engine::start_with_options(
            identity.clone(),
            profile,
            network::app_node_config(&settings, tor_proxy, self.options.loopback),
            self.vault.clone(),
            self.options.timings,
            download_dir,
        )
        .await?;
        // A new engine starts on mains power and an unmetered network until told otherwise: tell it now.
        engine.set_device_conditions(tokio::task::spawn_blocking(device_conditions::read).await.unwrap_or_default());
        // The engine keeps no copy of the photo choice, so a new one is told before it serves anything.
        engine.set_keep_photo_metadata(self.shell.get().keep_photo_metadata);
        fake_capture(&engine);
        voice::prepare(&engine, &self.voice);
        *lock(&self.identity) = identity;
        *self.engine.write().unwrap_or_else(|e| e.into_inner()) = Some(engine.clone());
        self.generation.fetch_add(1, Ordering::SeqCst);
        *lock(&self.engine_watch) = Some(tokio::spawn(watch_engine(Arc::downgrade(self), rx)));
        self.start_watchers();
        Ok(engine)
    }

    /// The device-conditions and auto-idle watchers, once per services.
    fn start_watchers(self: &Arc<Self>) {
        let mut watchers = lock(&self.watchers);
        if !self.options.watchers || !watchers.is_empty() {
            return;
        }
        watchers.push(tokio::spawn(device_conditions::watch(Arc::downgrade(self))));
        watchers.push(tokio::spawn(idle_watch(Arc::downgrade(self))));
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        for task in lock(&self.watchers).drain(..) {
            task.abort();
        }
        if let Some(watch) = lock(&self.engine_watch).take() {
            watch.abort();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Follows one engine's events for what the services do themselves: the voice thread follows the call. A lagged
/// receiver may have lost a call change, so it syncs too. Ends with the engine.
async fn watch_engine(services: Weak<Services>, mut rx: broadcast::Receiver<EngineEvent>) {
    loop {
        let sync = match rx.recv().await {
            Ok(EngineEvent::CallUpdated) => true,
            Ok(_) => false,
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                warn!(skipped, "engine event receiver lagged");
                true
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if sync {
            let Some(services) = services.upgrade() else { return };
            services.sync_voice().await;
        }
    }
}

/// Turns auto-idle on after [`AUTO_IDLE_AFTER`] without input, and off again while input continues. The engine shows
/// it only while the status is online.
async fn idle_watch(services: Weak<Services>) {
    let mut tick = tokio::time::interval(IDLE_CHECK_EVERY);
    loop {
        tick.tick().await;
        let Some(services) = services.upgrade() else { return };
        if let Some(engine) = services.engine() {
            engine.set_auto_idle(services.input_idle());
        }
    }
}

/// Debug builds, or any build with the `fake-capture` feature: `DISSENT_FAKE_CAPTURE=1` makes this engine's camera and
/// screen a test picture, so a live check can run two instances without a camera or a display. `2560x1440` makes the
/// screen a scrolling document of that size. Other release builds ignore it.
fn fake_capture(engine: &Engine) {
    if !(cfg!(debug_assertions) || cfg!(feature = "fake-capture")) {
        return;
    }
    let Some(value) = std::env::var("DISSENT_FAKE_CAPTURE").ok() else {
        return;
    };
    let source = match value.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
        Some((width, height)) => dissent_core::TestCapture::Document { width, height },
        None if value == "1" => dissent_core::TestCapture::Pattern,
        None => return,
    };
    warn!("fake capture is on (DISSENT_FAKE_CAPTURE={value}): the camera and the screen are a test picture");
    engine.set_test_capture(source);
}

#[cfg(test)]
mod tests;
