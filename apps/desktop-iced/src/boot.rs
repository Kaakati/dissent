//! Starting the app: `dissent_app::Services` resolves the profile (installed, custom `DISSENT_DATA_DIR`, portable),
//! locks it, opens its vault and identity, and starts the engine. Every profile the Tauri app opens, this opens.

use std::sync::Arc;

use dissent_app::{Services, Startup};
use dissent_core::Engine;

#[derive(Clone)]
pub struct Booted {
    pub engine: Engine,
    pub generation: u64,
    /// `None` only in tests, which start engines directly.
    pub services: Option<Arc<Services>>,
}

impl std::fmt::Debug for Booted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Booted").field("generation", &self.generation).finish_non_exhaustive()
    }
}

/// Why the app has no engine, as the window shows it.
#[derive(Clone, Debug)]
pub enum NotStarted {
    /// A portable profile waits for its passphrase.
    NeedsPassphrase,
    /// A portable exe's first run: how to use profiles is not chosen yet.
    ChooseProfile,
    /// A portable copy of the installed profile is waiting to be made.
    CopyPending,
    /// This profile is open in another Dissent process.
    SecondInstance,
    Failed(String),
}

pub async fn start() -> Result<Booted, NotStarted> {
    // Opening the vault can wait on the OS credential store, so it runs off the UI thread.
    let startup = tokio::task::spawn_blocking(Services::startup).await.map_err(|e| NotStarted::Failed(e.to_string()))?;
    let services = match startup {
        Startup::Ready(services) => services,
        Startup::NeedsPassphrase { .. } => return Err(NotStarted::NeedsPassphrase),
        Startup::ChooseProfile => return Err(NotStarted::ChooseProfile),
        Startup::CopyPending { .. } => return Err(NotStarted::CopyPending),
        Startup::SecondInstance => return Err(NotStarted::SecondInstance),
        Startup::Failed(e) => return Err(NotStarted::Failed(e)),
    };
    let engine = services.start_engine().await.map_err(|e| NotStarted::Failed(e.to_string()))?;
    Ok(Booted { engine, generation: services.generation(), services: Some(services) })
}
