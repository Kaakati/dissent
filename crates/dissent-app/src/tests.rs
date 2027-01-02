//! Services startup and the engine lifecycle, on scratch profiles with a test vault: no credential store, loopback only.

use super::*;

fn scratch(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("dissent-app-{tag}-{}-{nanos}", std::process::id()))
}

fn config(dir: &Path, vault: Arc<Vault>) -> StartupConfig {
    StartupConfig { mode: Mode::Custom, data_dir: Some(dir.to_path_buf()), vault: Some(vault), options: EngineOptions::for_tests() }
}

fn ready(startup: Startup) -> Arc<Services> {
    match startup {
        Startup::Ready(services) => services,
        other => panic!("expected Ready, got {other:?}"),
    }
}

/// `DISSENT_DATA_DIR` is process-wide, so the one test that sets it holds this while it reads the environment.
static ENV: Mutex<()> = Mutex::new(());

#[test]
fn dissent_data_dir_selects_a_custom_profile_in_that_folder() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("env");
    // SAFETY (edition 2021: not unsafe): only this test touches the variable, under ENV, and puts it back.
    let before = std::env::var_os(profile::DATA_DIR_ENV);
    std::env::set_var(profile::DATA_DIR_ENV, &dir);
    let from_env = StartupConfig::from_env();
    let resolved = profile::data_dir(from_env.mode);
    let named = profile::vault_profile(&dir);
    match before {
        Some(v) => std::env::set_var(profile::DATA_DIR_ENV, v),
        None => std::env::remove_var(profile::DATA_DIR_ENV),
    }
    assert_eq!(from_env.mode, Mode::Custom);
    let resolved = resolved.unwrap();
    assert_eq!(resolved, dir);
    assert!(named.starts_with("identity-"), "a custom folder has its own credential-store entry: {named}");
    // The rest of startup on that folder, with a test vault in place of the credential store.
    let vault = Some(Arc::new(Vault::ephemeral_for_tests()));
    let services = ready(Services::startup_with(StartupConfig { data_dir: Some(resolved), vault, ..from_env }));
    assert_eq!(services.data_dir(), dir);
    assert!(dir.join("identity.bin").is_file(), "a new identity is made and sealed");
    assert!(services.engine().is_none() && services.generation() == 0, "startup starts no engine");
    drop(services);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_startup_on_an_open_profile_is_refused_until_the_first_closes() {
    let dir = scratch("second");
    let vault = Arc::new(Vault::ephemeral_for_tests());
    let first = ready(Services::startup_with(config(&dir, vault.clone())));
    let device = first.identity().device_id();
    assert!(matches!(Services::startup_with(config(&dir, vault.clone())), Startup::SecondInstance));
    drop(first);
    let again = ready(Services::startup_with(config(&dir, vault)));
    assert_eq!(again.identity().device_id(), device, "the same identity opens again");
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wrong_key_fails_and_changes_nothing() {
    let dir = scratch("wrongkey");
    drop(ready(Services::startup_with(config(&dir, Arc::new(Vault::ephemeral_for_tests())))));
    let sealed = std::fs::read(dir.join("identity.bin")).unwrap();
    match Services::startup_with(config(&dir, Arc::new(Vault::ephemeral_for_tests()))) {
        Startup::Failed(why) => assert!(!why.is_empty()),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(std::fs::read(dir.join("identity.bin")).unwrap(), sealed, "the identity is untouched");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_undecided_portable_exe_asks_first_and_opens_nothing() {
    let startup = Services::startup_with(StartupConfig { mode: Mode::Undecided, data_dir: None, vault: None, options: EngineOptions::for_tests() });
    assert!(matches!(startup, Startup::ChooseProfile));
}

#[test]
fn a_portable_profile_waits_for_its_passphrase_with_its_folder_locked() {
    let dir = scratch("portable");
    let startup = Services::startup_with(StartupConfig { mode: Mode::Portable, data_dir: Some(dir.clone()), vault: None, options: EngineOptions::for_tests() });
    match startup {
        Startup::NeedsPassphrase { data_dir } => assert_eq!(data_dir, dir),
        other => panic!("expected NeedsPassphrase, got {other:?}"),
    }
    assert!(profile::is_new_profile(&dir));
    assert!(profile::lock(&dir).unwrap().is_none(), "the folder stays locked for this process");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_starts_restarts_on_another_identity_and_shuts_down() {
    let dir = scratch("lifecycle");
    let services = ready(Services::startup_with(config(&dir, Arc::new(Vault::ephemeral_for_tests()))));
    let first = services.start_engine().await.expect("the engine starts");
    assert_eq!(services.generation(), 1);
    assert_eq!(first.me().root_id, services.identity().root_id().to_string());
    // A second start returns the running engine.
    services.start_engine().await.unwrap();
    assert_eq!(services.generation(), 1);
    assert!(dir.join("profiles").join(services.identity().root_id().to_string()).is_dir());

    // Another identity gets its own folder, and the generation moves on.
    let other = Identity::create(1_700_000_000_000);
    let second = services.restart_engine(other.clone()).await.expect("the engine restarts");
    assert_eq!(services.generation(), 2);
    assert_eq!(services.identity().root_id(), other.root_id());
    assert_eq!(second.me().root_id, other.root_id().to_string());
    assert!(dir.join("profiles").join(other.root_id().to_string()).is_dir());

    // Saving network settings restarts it too; invalid settings are refused before anything changes.
    let off = NetworkSettings { use_public_relays: false, ..NetworkSettings::default() };
    assert!(services.set_network_settings(&off).await.is_err());
    assert_eq!(services.generation(), 2);
    let lan = NetworkSettings { lan_discovery: true, ..NetworkSettings::default() };
    let (saved, _) = services.set_network_settings(&lan).await.unwrap();
    assert!(saved.lan_discovery && services.network_settings().lan_discovery);
    assert_eq!(services.generation(), 3);
    assert!(services.relay_status().relays.iter().all(|r| !r.in_use), "loopback uses no relay");

    services.shutdown().await;
    assert!(services.engine().is_none());
    assert!(matches!(services.require_engine(), Err(AppError::NoEngine)));
    // The services can start again after a shutdown.
    services.start_engine().await.unwrap();
    assert_eq!(services.generation(), 4);
    services.shutdown().await;
    drop(services);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn identity_flows_save_before_the_engine_restarts() {
    let dir = scratch("identity");
    let vault = Arc::new(Vault::ephemeral_for_tests());
    let services = ready(Services::startup_with(config(&dir, vault.clone())));
    services.start_engine().await.unwrap();
    let phrase = identity::export_phrase(&services).expect("a new identity holds its root key");
    assert!(identity::import_phrase(&services, "not a phrase").await.is_err());
    assert_eq!(services.generation(), 1, "a bad phrase changes nothing");

    let before = services.identity();
    let engine = identity::import_phrase(&services, &phrase).await.unwrap();
    let after = services.identity();
    assert_eq!(after.root_id(), before.root_id(), "the same account");
    assert_ne!(after.device_id(), before.device_id(), "on a fresh device key");
    assert_eq!(engine.me().device_id, after.device_id().to_string());
    assert!(!engine.me().first_run, "a restored identity already holds its phrase: no first-run screen");
    let saved = keystore::load(&services.identity_path(), &vault).unwrap();
    assert_eq!(saved.device_id(), after.device_id(), "saved under the vault");
    assert_eq!(identity::identity_view(&services).root_id, after.root_id().to_string());
    assert!(identity::safety_number(&services, &after.root_id().to_string()).is_ok());
    assert!(identity::link_device_code(&services).unwrap().starts_with("dissent://"));
    assert!(identity::finish_device_link(&services, "not a grant").await.is_err());
    services.shutdown().await;
    drop(services);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn shell_changes_reach_the_running_engine_and_activity_ends_idle() {
    let dir = scratch("shell");
    let services = ready(Services::startup_with(config(&dir, Arc::new(Vault::ephemeral_for_tests()))));
    services.start_engine().await.unwrap();
    let input = ShellSettingsInput { keep_photo_metadata: Some(true), ..ShellSettingsInput::default() };
    assert!(services.apply_shell(input, |_| Ok(())).unwrap().keep_photo_metadata);
    assert!(shell_settings::load(&dir).keep_photo_metadata);
    services.record_activity();
    assert!(!services.input_idle());
    services.set_status(Status::Dnd, None).unwrap();
    assert_eq!(services.require_engine().unwrap().status().0, Status::Dnd);
    services.shutdown().await;
    drop(services);
    let _ = std::fs::remove_dir_all(&dir);
}
