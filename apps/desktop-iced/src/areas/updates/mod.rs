//! Installing updates: the release feed's file for this copy is downloaded (through the Tor bridge in Tor mode, as
//! the check), checked against the release signing key and the announced version, installed the way this copy was
//! installed, and the new version started. When to check, and the check itself, are `dissent_app::updates`'.
//!
//! The feed and the signatures are Tauri's updater's (`latest.json`, minisign, the same key), so the releases that
//! old Tauri installs update from are the ones this app updates from. See docs/design/20-native-ui-iced.md,
//! "Packaging and updates".
//!
//! Wiring (the settings page): show [`State::status`] and a button that sends [`Msg::Install`] when
//! `dissent_app::updates::check` found a release and [`can_install`] is `Ok`; otherwise link
//! `dissent_app::updates::RELEASES_PAGE` with its error. On success the app quits itself ([`iced::exit`]) and the new
//! version starts.

pub mod download;
pub mod feed;
pub mod install;
pub mod kind;
pub mod verify;
pub mod view;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dissent_app::updates::UpdateInfo;
use dissent_app::Services;
use iced::futures::SinkExt;
use iced::Task;

use self::kind::Install;
use super::Cx;

/// How long the feed may take.
const FEED_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the whole download may take: a large file through Tor is slow.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// Where an install stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    /// Reading the feed, then downloading: bytes so far and the size when the server gave it.
    Downloading { done: u64, total: Option<u64> },
    /// Checked; replacing the app and restarting.
    Installing,
    /// Stopped, and why. Sending [`Msg::Install`] again retries.
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub phase: Phase,
    /// The update dialog's release while it is open.
    pub dialog: Option<UpdateInfo>,
    /// The release the user chose Later for: the header's update button stays hidden for it.
    pub dismissed: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// Download, check and install the release the feed offers now.
    Install,
    Progress { done: u64, total: Option<u64> },
    Downloaded(Result<Ready, String>),
    /// The installer or the new version is starting: the app quits.
    Done(Result<(), String>),
    /// Open the update dialog for a found release (the header's update button, Settings > Updates "View update").
    OpenDialog(UpdateInfo),
    /// Later, the X, Escape or a click outside: the dialog closes and the header button hides for this release.
    Later,
    /// "Download the portable build": the app closes the dialog and opens the release page.
    ReleasePage,
}

/// A downloaded update whose signature checked out.
#[derive(Clone, Debug)]
pub struct Ready {
    install: Install,
    file: PathBuf,
    version: String,
}

/// Whether this copy can update itself, or why not (the UI then links the release page).
pub fn can_install() -> Result<Install, String> {
    if dissent_app::profile::is_portable_exe() {
        return Err("A portable copy can't update in place. Download the new portable zip from the release page.".into());
    }
    kind::current().ok_or_else(|| "This copy of Dissent wasn't installed by one of its installers, so it can't update itself. Download the new version from the release page.".into())
}

impl State {
    /// True while a download or install runs.
    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Downloading { .. } | Phase::Installing)
    }

    /// Whether the header's update button shows for `version`: not after Later for that release.
    pub fn button_shown(&self, version: &str) -> bool {
        self.dismissed.as_deref() != Some(version)
    }

    /// A line for the settings page.
    pub fn status(&self) -> Option<String> {
        match &self.phase {
            Phase::Idle => None,
            Phase::Downloading { done, total: Some(total) } if *total > 0 => {
                Some(format!("Downloading the update: {}%", (done.saturating_mul(100) / total).min(100)))
            }
            Phase::Downloading { done, .. } => Some(format!("Downloading the update: {:.1} MB", *done as f64 / 1_048_576.0)),
            Phase::Installing => Some("Installing the update. Dissent restarts when it's done.".into()),
            Phase::Failed(e) => Some(e.clone()),
        }
    }

    pub fn update(&mut self, msg: Msg, cx: &Cx) -> Task<Msg> {
        match msg {
            Msg::OpenDialog(mut info) => {
                // A copy that can't update itself is sent to the release page, as a portable one is.
                info.portable = info.portable || can_install().is_err();
                self.dialog = Some(info);
                Task::none()
            }
            Msg::Later => {
                if !self.busy() {
                    self.dismissed = self.dialog.take().map(|i| i.version);
                }
                Task::none()
            }
            Msg::ReleasePage => {
                self.dialog = None;
                Task::none()
            }
            Msg::Install => {
                if self.busy() {
                    return Task::none();
                }
                let Some(services) = cx.services.cloned() else {
                    self.phase = Phase::Failed("Updates can't be installed right now.".into());
                    return Task::none();
                };
                let install = match can_install() {
                    Ok(install) => install,
                    Err(e) => {
                        self.phase = Phase::Failed(e);
                        return Task::none();
                    }
                };
                self.phase = Phase::Downloading { done: 0, total: None };
                Task::run(
                    iced::stream::channel(8, async move |mut tx: iced::futures::channel::mpsc::Sender<Msg>| {
                        let mut progress = tx.clone();
                        let report = move |done, total| {
                            // Dropped when the UI is behind: the next one carries the newer count.
                            let _ = progress.try_send(Msg::Progress { done, total });
                        };
                        let result = fetch(&services, install, report).await;
                        let _ = tx.send(Msg::Downloaded(result)).await;
                    }),
                    |msg| msg,
                )
            }
            Msg::Progress { done, total } => {
                if matches!(self.phase, Phase::Downloading { .. }) {
                    self.phase = Phase::Downloading { done, total };
                }
                Task::none()
            }
            Msg::Downloaded(Err(e)) => {
                self.phase = Phase::Failed(e);
                Task::none()
            }
            Msg::Downloaded(Ok(ready)) => {
                let Some(services) = cx.services.cloned() else {
                    self.phase = Phase::Failed("Updates can't be installed right now.".into());
                    return Task::none();
                };
                self.phase = Phase::Installing;
                Task::perform(finish(services, ready), Msg::Done)
            }
            Msg::Done(Ok(())) => iced::exit(),
            Msg::Done(Err(e)) => {
                self.phase = Phase::Failed(e);
                Task::none()
            }
        }
    }
}

/// Reads the feed, downloads this copy's file and checks it.
async fn fetch(services: &Arc<Services>, install: Install, progress: impl FnMut(u64, Option<u64>)) -> Result<Ready, String> {
    let proxy = match dissent_app::updates::route(services).await.map_err(|e| e.to_string())? {
        dissent_app::updates::UpdateRoute::Tor(proxy) => Some(proxy),
        dissent_app::updates::UpdateRoute::Direct => None,
    };
    let client = dissent_core::update_client(proxy.as_ref(), FEED_TIMEOUT).ok_or("Could not set up the download")?;
    let feed = async { client.get(dissent_app::updates::FEED).send().await?.error_for_status()?.text().await }
        .await
        .map_err(|e| format!("Could not reach the release feed: {e}"))?;
    let current = dissent_app::updates::current_version();
    let target = feed::this_target().ok_or("Updates aren't built for this system.")?;
    let info = dissent_app::updates::parse_feed(&feed, current, false, Some(&target)).map_err(|e| e.to_string())?;
    let info = info.ok_or_else(|| format!("Dissent {current} is the newest version for this system."))?;
    let entry = feed::entry(&feed, &feed::key(&target, install.kind))?;

    let client = dissent_core::update_client(proxy.as_ref(), DOWNLOAD_TIMEOUT).ok_or("Could not set up the download")?;
    let name = feed::file_name(&entry.url, "dissent-update");
    let file = download::fetch(&client, &entry.url, &download::folder(), &name, progress).await?;
    let (checked, signature, version) = (file.clone(), entry.signature, info.version.clone());
    let verified = tokio::task::spawn_blocking(move || verify::check_file(&checked, &signature, &version, verify::PUBLIC_KEY)).await;
    if let Err(e) = verified.map_err(|e| e.to_string()).and_then(|r| r) {
        let _ = std::fs::remove_file(&file);
        return Err(e);
    }
    tracing::info!(version = %info.version, file = %file.display(), kind = install.kind.name(), "update downloaded and verified");
    Ok(Ready { install, file, version: info.version })
}

/// Puts the update in place, stops the engine and the built-in Tor, and starts what finishes the update.
async fn finish(services: Arc<Services>, ready: Ready) -> Result<(), String> {
    let Ready { install, file, version } = ready;
    let (i, f) = (install.clone(), file.clone());
    tokio::task::spawn_blocking(move || install::apply(&i, &f)).await.map_err(|e| e.to_string())??;
    dissent_app::updates::prepare_install(&services).await.map_err(|e| e.to_string())?;
    let args = install::relaunch_args();
    let launched = tokio::task::spawn_blocking(move || install::launch(&install, &file, &args)).await.map_err(|e| e.to_string())?;
    launched.map_err(|e| format!("{e} Dissent {version} may be installed already: quit and start Dissent again."))
}
