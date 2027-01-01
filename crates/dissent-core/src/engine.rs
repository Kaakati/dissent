//! The engine: start and stop, identity, contacts, and the shared state every other module uses.

use crate::error::{CoreError, Result};
use crate::net::{maintenance, receive_loop, ReceiverTask};
use crate::rpc::handler_for;
use crate::store::{read_community_key, write_bytes_atomic, Paths};
use crate::timings::Timings;
use crate::views::{CommunitySummary, DialsView, EngineEvent, MeView, NetStatusView, UserView};
use crate::world::World;
use dissent_discovery::{ContactCard, Discovery};
use dissent_mls::MlsClient;
use dissent_events::{Hlc, HlcClock};
use dissent_identity::{CommunityId, DeviceId, Identity, RootId, Vault};
use dissent_net::{Node, NodeConfig, RelayChoice, TopicReceiver};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{
    Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, oneshot};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

const EVENT_BUFFER: usize = 256;
/// How far ahead of our clock a remote HLC may be before we stop following it.
pub(crate) const MAX_CLOCK_SKEW_MS: u64 = 5 * 60 * 1000;
pub(crate) const RETRY_EVERY: Duration = Duration::from_secs(30);
/// Display names are capped, like contact card names.
const MAX_NAME_CHARS: usize = 64;

/// Shared engine state. Tasks hold `Weak` references to it.
pub(crate) struct Inner {
    pub identity: Identity,
    /// What the connection gate knows about other devices. See `conn_gate`.
    pub conn_gate: Arc<crate::conn_gate::GateCell>,
    /// Whether communities' relays are added to the node. From `NodeConfig::community_relays`.
    pub community_relays: bool,
    /// Whether loopback relays are accepted, for a node that runs on loopback alone. From
    /// `NodeConfig::loopback_only`. Private and local relay addresses are refused otherwise.
    pub loopback_relays: bool,
    /// Where this device's own fetches go: direct, relayed (the IP is hidden from peers) or through a proxy. From
    /// `NodeConfig::egress`. See `egress`.
    pub egress: crate::egress::Egress,
    /// Whether this device announces simulcast layers and acts on a forwarder's mask. On by
    /// default. Off, the device sends one stream as a released client does, which tests use to
    /// stand in for one. See `call_layers`.
    pub simulcast: AtomicBool,
    /// Held while the node's relays are reconciled, so two reconciles do not interleave.
    pub relay_reconcile: tokio::sync::Mutex<()>,
    pub me: RootId,
    pub world: RwLock<World>,
    /// This device's MLS state. Every change goes through `Engine::with_mls`, which saves it.
    pub mls: Mutex<MlsClient>,
    /// Seals the MLS state and the content log.
    pub vault: Arc<Vault>,
    /// Where the MLS snapshot is written.
    pub mls_path: PathBuf,
    /// The profile's paths and file seal, for paths that must not take the world lock, such as the MLS ones.
    pub store: crate::store::Paths,
    /// Ratchet steps since the last MLS flush. A flush writes the whole state.
    pub mls_dirty: std::sync::atomic::AtomicU64,
    pub mls_flushed_at: Mutex<std::time::Instant>,
    /// Events logs written without a sync, synced by the group flush (see `store::LOG_SYNC_EVERY`).
    pub dirty_logs: crate::store::DirtyLogs,
    /// Commit catch-ups in flight, so one missing epoch triggers one request per device.
    pub mls_catching_up: Mutex<std::collections::BTreeSet<(CommunityId, DeviceId)>>,
    /// Locked messages this device asked their authors to resend, and the limits on asking and answering. See
    /// `late_text`.
    pub late_text: Mutex<crate::late_text::LateTextBook>,
    /// Wakes the loops asking members for committed text, when a member comes online or more text is wanted.
    pub late_text_wake: tokio::sync::Notify,
    /// Private-channel key requests in flight, one per channel and generation.
    pub private_fetching: Mutex<std::collections::BTreeSet<(CommunityId, dissent_events::ChannelId, u64)>>,
    /// MLS commits that were refused for now, most often because the ban behind them has not
    /// reached this device yet. Retried whenever new events arrive.
    pub deferred_commits: Mutex<BTreeMap<CommunityId, Vec<Vec<u8>>>>,
    /// When this device last took a commit that added someone since banned, per community. See
    /// `Engine::mls_reconcile`.
    pub banned_adds: Mutex<BTreeMap<CommunityId, std::time::Instant>>,
    /// Member devices a send already waited for, per community, so a member whose add never comes holds one send, not
    /// every send. See `wait_for_pending_adds`.
    pub(crate) pending_adds_waited: Mutex<BTreeMap<CommunityId, BTreeSet<DeviceId>>>,
    /// The devices in each community's MLS group, at the epoch they were read, so a send reads the group once per epoch.
    pub(crate) mls_devices: Mutex<BTreeMap<CommunityId, (u64, BTreeSet<DeviceId>)>>,
    /// Set only in tests: commits are not applied, as when they have not arrived yet.
    #[cfg(feature = "test-hooks")]
    pub(crate) hold_commits: AtomicBool,
    /// Set only in tests: stored sealed events are not opened, as when they arrive after the commits that follow them.
    #[cfg(feature = "test-hooks")]
    pub(crate) hold_unseal: AtomicBool,
    /// Epoch checks heard and any fork noticed, per community. See `forks`.
    pub forks: Mutex<BTreeMap<CommunityId, crate::forks::ForkWatch>>,
    /// When each community was last warmed, to rate-limit `Engine::warm`.
    pub warmed: Mutex<BTreeMap<CommunityId, std::time::Instant>>,
    pub clock: Mutex<HlcClock>,
    pub events: broadcast::Sender<EngineEvent>,
    pub node: OnceLock<Node>,
    pub tasks: Mutex<Vec<JoinHandle<()>>>,
    /// Set when shutdown starts. From then on `spawn_task` starts nothing, so no task outlives the drain.
    pub(crate) stopping: AtomicBool,
    /// Mainline DHT client for publishing community records and reading network stats. `None`
    /// when relays are disabled, so tests stay offline.
    pub discovery: Option<Arc<Discovery>>,
    /// Seeds of the communities we founded. Read from `community.key` at startup, and used to
    /// sign their DHT records.
    pub founded: Mutex<BTreeMap<CommunityId, [u8; 32]>>,
    /// True when the last DHT publish of every founded community succeeded. False until then, so
    /// maintenance keeps retrying a publish the DHT refused, for example before it bootstrapped.
    pub records_current: AtomicBool,
    /// Serializes DHT record publishes.
    pub publish_lock: tokio::sync::Mutex<()>,
    /// Serializes conversation queue flushes, so one packet is never sent twice at once.
    pub flush_lock: tokio::sync::Mutex<()>,
    /// Serializes gossip topic moves after a secret change. Two rival rotations installed in quick
    /// succession would otherwise move at once, and the one that finished last could leave the
    /// community on the losing secret's topic. See `rotation::move_topic`.
    pub topic_move_lock: tokio::sync::Mutex<()>,
    /// Next member to try first in anti-entropy, per community.
    pub sync_cursor: Mutex<BTreeMap<CommunityId, usize>>,
    /// Devices whose last anti-entropy attempt failed, until the given instant.
    pub sync_backoff: Mutex<BTreeMap<DeviceId, std::time::Instant>>,
    /// Woken when a community member's presence beacon is accepted. A joiner still waiting for its
    /// epoch keys retries at once, instead of waiting out its backoff. See `epoch_keys`.
    pub member_seen: tokio::sync::Notify,
    /// Woken when a channel's access changes here. A reader waiting for a private channel's keys retries at once.
    pub access_changed: tokio::sync::Notify,
    /// Direct gossip neighbours per community, refreshed by each receive loop.
    pub neighbours: Mutex<BTreeMap<CommunityId, BTreeSet<DeviceId>>>,
    /// Devices with a live peer lookup running. See `peer_lookup`.
    pub asking: Mutex<BTreeSet<DeviceId>>,
    /// The voice call on this device, and the media links waiting for it.
    pub calls: crate::calls::CallHub,
    /// The real-time intervals this engine runs on. Production values unless a test changed them.
    pub timings: Timings,
    /// Who is typing where. In memory only, so a restart clears it.
    pub typing: Mutex<crate::typing::Typing>,
    /// Encrypted file storage for attachments. Mounted on the node, so it shares its lifetime.
    pub files: std::sync::Arc<dissent_files::Files>,
    /// Invite previews this device fetched, and how often each requester asked it for one.
    pub previews: crate::invite_preview::PreviewState,
    /// Relay checks this device ran for others, per requester, so one device can't make it dial relays
    /// without limit. See `boosts::RelayAsks`.
    pub relay_asks: crate::boosts::RelayAsks,
    /// Friend lists fetched from contacts, and how often each requester asked this device for ours.
    pub friends: crate::friends::FriendsState,
    /// Whether this device answers `HistorySupport` with yes. Off only in tests, to model an older device.
    pub history_support: AtomicBool,
    /// Whether the history readiness check asks member devices. Off only in tests, so a test sees what the
    /// `HistorySupport` events alone decide: every device then counts as not answering.
    pub history_probes: AtomicBool,
    /// Whether this device answers `RotationSupport` with yes. Off only in tests, to model an older device.
    pub rotation_support: AtomicBool,
    /// The bits this device answers `Request::Features` with. All of `custom_roles::FEATURES` but in tests,
    /// which clear bits to model an older device.
    pub features: std::sync::atomic::AtomicU64,
    /// Devices' answers to `Request::Features`, with when. In memory only. See `custom_roles`.
    /// Set only in tests: `list_folder` fails after linking this many files. See `test_support`.
    #[cfg(feature = "test-hooks")]
    pub(crate) fail_folder_after: std::sync::atomic::AtomicU64,
    /// Set only in tests: the share of datagrams, in percent, this device's mesh calls drop. 100 holds its links down.
    #[cfg(feature = "test-hooks")]
    pub(crate) mesh_drop_percent: std::sync::atomic::AtomicU32,
    pub(crate) feature_answers: Mutex<BTreeMap<DeviceId, (u64, std::time::Instant)>>,
    /// The file tracker's keys and local book, per community. See `tracker`.
    pub(crate) tracker: Mutex<crate::tracker::TrackerState>,
    /// Whether the network is metered and the device on battery, as the app reports it. See `tracker::seeding`.
    pub(crate) device_conditions: Mutex<crate::tracker::seeding::DeviceConditions>,
    pub(crate) utc_offset_min: std::sync::atomic::AtomicI32,
    /// Which devices said they accept a leave rotation, and which communities hold one back. See `rotation`.
    pub leave_gate: Mutex<crate::rotation::LeaveGate>,
    /// Contacts whose direct profile this run has exchanged. See `profile_sync`.
    pub profile_synced: Mutex<std::collections::BTreeSet<RootId>>,
    /// Set only in tests, to model a device from before `profile_sync` (v0.1.6): it neither syncs nor
    /// answers `ProfileSync`, and takes a pushed profile only.
    pub legacy_profiles: AtomicBool,
    /// Set only in tests: `Engine::in_call` answers yes, as during a call.
    pub pretend_in_call: AtomicBool,
    /// Set only in tests, to model a released device from before `CallMsg::Features`: it sends none,
    /// and cannot decode one, so it answers it as a bad request.
    pub legacy_calls: AtomicBool,
    /// Set by a test that models a client released before `GossipMsg::EpochCheck`: gossip is decoded as such a
    /// client decodes it. See `test_support::act_as_released_gossip`.
    pub legacy_gossip: AtomicBool,
    /// Test hook: the call features this device sends instead of its own. Zero sends its own.
    pub call_features_override: std::sync::atomic::AtomicU64,
    /// Seeders that asked this device for a storage grant. See `storage_grants`.
    pub(crate) storage_asks: crate::storage_grants::StorageAsks,
    /// Key packages handed to each requester lately. See `request_gates`.
    pub(crate) key_package_asks: crate::request_gates::KeyPackageAsks,
    /// Delivery receipts held while invisible. See `invisible`.
    pub(crate) held_receipts: crate::invisible::HeldReceipts,
    /// Set only in tests: every community's boost level reads as this. `u8::MAX` means not set.
    pub boost_level_override: std::sync::atomic::AtomicU8,
    /// Whether every other member device supports history messages, as last checked, per community.
    pub history_ready: Mutex<BTreeMap<CommunityId, crate::history::ReadyAnswer>>,
    /// Communities with a background check of `history_ready` running.
    pub history_checking: Mutex<BTreeSet<CommunityId>>,
    /// Communities where a `HistorySupport` declaration of this device is being authored, so two triggers send one.
    pub history_declaring: Mutex<BTreeSet<CommunityId>>,
    /// Each community's history keys, read from its file once and kept in memory. See `history`.
    pub history_keys: Mutex<BTreeMap<CommunityId, crate::history::KeyMap>>,
    /// How many times a history keys file was read from disk. Tests check that sends do not read it.
    pub history_file_reads: std::sync::atomic::AtomicU64,
    /// Whether this device answers `DmDevicesSupport` with yes. Off only in tests, to model an older device.
    pub dm_devices_support: AtomicBool,
    /// The epoch of each direct conversation at the last pass that wanted to change its devices. The party with the
    /// higher root commits only when the epoch has not moved since then. See `dm_devices`.
    pub dm_sync_seen: Mutex<BTreeMap<crate::groups::ConvId, u64>>,
    /// How often each device has hinted this seeder. See `mirror_hint`.
    pub mirror_hints: crate::mirror_hint::HintLimits,
    /// When the blob gate last asked each refused device for its certificate. See `blob_gate`.
    pub introductions: crate::blob_gate::Introductions,
    /// How the files this device sent are moving, fed by the blob gate. The same book as `World::attach.uploads`. See
    /// `uploads`.
    pub(crate) uploads: crate::uploads::UploadBook,
}

/// Handle to the engine. Cheap to clone. All clones share one state.
#[derive(Clone)]
pub struct Engine {
    pub(crate) inner: Arc<Inner>,
}

/// The longest `Engine::shutdown` waits for its aborted tasks to finish. A task that has not finished by then is left.
const SHUTDOWN_DRAIN: Duration = Duration::from_secs(5);

impl Engine {
    /// Opens the data directory, replays every community, and joins the network. Uses the
    /// production intervals in `Timings::default()`.
    pub async fn start(
        identity: Identity,
        data_dir: PathBuf,
        net: NodeConfig,
        vault: Arc<Vault>,
    ) -> Result<(Engine, broadcast::Receiver<EngineEvent>)> {
        Self::start_with_timings(identity, data_dir, net, vault, Timings::default()).await
    }

    /// `start` with the given intervals. Tests use this to shorten presence, call and typing waits.
    pub async fn start_with_timings(
        identity: Identity,
        data_dir: PathBuf,
        net: NodeConfig,
        vault: Arc<Vault>,
        timings: Timings,
    ) -> Result<(Engine, broadcast::Receiver<EngineEvent>)> {
        Self::start_with_options(identity, data_dir, net, vault, timings, None).await
    }

    /// `start` with the given intervals and the folder downloads go to when the user has picked none. The folder is
    /// set before the engine joins the network, so no download can start in the profile folder by accident. `None`
    /// means the profile's own downloads folder.
    pub async fn start_with_options(
        identity: Identity,
        data_dir: PathBuf,
        net: NodeConfig,
        vault: Arc<Vault>,
        timings: Timings,
        default_download_dir: Option<PathBuf>,
    ) -> Result<(Engine, broadcast::Receiver<EngineEvent>)> {
        let me = identity.root_id();
        let files_dir = data_dir.join("files");
        let files = std::sync::Arc::new(Self::open_files(&files_dir).await?);
        let paths = Paths::new(data_dir, vault.clone());
        // A profile from before sealing is sealed here, before anything reads it.
        paths.migrate()?;
        let paths_for_ready = paths.clone();
        let mut world = World::load(paths, &identity, &vault)?;
        world.timings = timings;
        world.attach.default_download_dir = default_download_dir;
        let newest_stored = world.max_hlc();
        let founded = load_founded(&world, &vault)?;
        let mls = open_mls(&identity, &world, &vault)?;
        let mls_path = world.paths.mls_state();
        let store_paths = world.paths.clone();
        let uploads = world.attach.uploads.clone();
        // A relay-only node ("Hide my IP address") stays off the Mainline DHT too: a DHT client talks to
        // strangers from its own UDP socket, which would show them this device's IP beside the keys it
        // looks up and publishes.
        let discovery = if matches!(net.relay, RelayChoice::Disabled) || net.loopback_only || net.egress().hides_ip() {
            None
        } else {
            match Discovery::new() {
                Ok(d) => Some(Arc::new(d)),
                Err(e) => {
                    warn!(error = %e, "DHT unavailable; community records will not be published");
                    None
                }
            }
        };
        let (events, rx) = broadcast::channel(EVENT_BUFFER);
        let inner = Arc::new(Inner {
            identity,
            community_relays: net.community_relays,
            loopback_relays: net.loopback_only,
            egress: net.egress(),
            relay_reconcile: tokio::sync::Mutex::new(()),
            simulcast: AtomicBool::new(true),
            me,
            world: RwLock::new(world),
            clock: Mutex::new(HlcClock::new()),
            events,
            node: OnceLock::new(),
            tasks: Mutex::new(Vec::new()),
            stopping: AtomicBool::new(false),
            discovery,
            founded: Mutex::new(founded),
            mls: Mutex::new(mls),
            vault,
            mls_path,
            store: store_paths,
            mls_dirty: std::sync::atomic::AtomicU64::new(0),
            mls_flushed_at: Mutex::new(std::time::Instant::now()),
            dirty_logs: Default::default(),
            mls_catching_up: Mutex::new(std::collections::BTreeSet::new()),
            late_text: Mutex::new(Default::default()),
            late_text_wake: tokio::sync::Notify::new(),
            private_fetching: Mutex::new(std::collections::BTreeSet::new()),
            deferred_commits: Mutex::new(BTreeMap::new()),
            banned_adds: Mutex::new(BTreeMap::new()),
            pending_adds_waited: Mutex::new(BTreeMap::new()),
            mls_devices: Mutex::new(BTreeMap::new()),
            #[cfg(feature = "test-hooks")]
            hold_commits: AtomicBool::new(false),
            #[cfg(feature = "test-hooks")]
            hold_unseal: AtomicBool::new(false),
            forks: Mutex::new(BTreeMap::new()),
            warmed: Mutex::new(BTreeMap::new()),
            records_current: AtomicBool::new(false),
            publish_lock: tokio::sync::Mutex::new(()),
            flush_lock: tokio::sync::Mutex::new(()),
            topic_move_lock: tokio::sync::Mutex::new(()),
            sync_cursor: Mutex::new(BTreeMap::new()),
            sync_backoff: Mutex::new(BTreeMap::new()),
            member_seen: tokio::sync::Notify::new(),
            access_changed: tokio::sync::Notify::new(),
            neighbours: Mutex::new(BTreeMap::new()),
            asking: Mutex::new(BTreeSet::new()),
            calls: crate::calls::CallHub::new(&timings),
            typing: Mutex::new(crate::typing::Typing::new(&timings)),
            timings,
            files,
            previews: Default::default(),
            relay_asks: Default::default(),
            friends: Default::default(),
            history_support: AtomicBool::new(true),
            history_probes: AtomicBool::new(true),
            rotation_support: AtomicBool::new(true),
            #[cfg(feature = "test-hooks")]
            fail_folder_after: std::sync::atomic::AtomicU64::new(0),
            #[cfg(feature = "test-hooks")]
            mesh_drop_percent: std::sync::atomic::AtomicU32::new(0),
            features: std::sync::atomic::AtomicU64::new(crate::custom_roles::FEATURES),
            feature_answers: Default::default(),
            tracker: Default::default(),
            device_conditions: Default::default(),
            utc_offset_min: std::sync::atomic::AtomicI32::new(0),
            leave_gate: Default::default(),
            profile_synced: Default::default(),
            legacy_profiles: AtomicBool::new(false),
            pretend_in_call: AtomicBool::new(false),
            legacy_calls: AtomicBool::new(false),
            legacy_gossip: AtomicBool::new(false),
            call_features_override: std::sync::atomic::AtomicU64::new(0),
            storage_asks: crate::storage_grants::StorageAsks::default(),
            key_package_asks: crate::request_gates::KeyPackageAsks::default(),
            held_receipts: crate::invisible::HeldReceipts::default(),
            boost_level_override: std::sync::atomic::AtomicU8::new(u8::MAX),
            history_ready: Mutex::new(crate::history::load_ready(&paths_for_ready)),
            history_checking: Default::default(),
            history_declaring: Default::default(),
            history_keys: Default::default(),
            history_file_reads: std::sync::atomic::AtomicU64::new(0),
            dm_devices_support: AtomicBool::new(true),
            dm_sync_seen: Default::default(),
            mirror_hints: Default::default(),
            introductions: Default::default(),
            uploads,
            conn_gate: Default::default(),
        });
        let media = net.media.clone().unwrap_or_else(|| crate::calls::media_sink(&inner));
        let mut net = net;
        net.extra_protocols.push((
            dissent_files::ALPN.to_vec(),
            // Members only: the gate answers every connection and request. See `blob_gate`.
            std::sync::Arc::new(inner.files.protocol_handler_with(crate::blob_gate::gate_events(&inner)).with_served({
                // Linked files are served outside iroh-blobs' events: count and cap them here. See `tracker::gate`.
                let weak = std::sync::Arc::downgrade(&inner);
                std::sync::Arc::new(move |device: [u8; 32], hash: [u8; 32], bytes: u64| match weak.upgrade() {
                    Some(inner) => {
                        let engine = Engine { inner };
                        engine.on_served(DeviceId(device), hash, bytes);
                        engine.upload_wait(bytes)
                    }
                    None => std::time::Duration::ZERO,
                })
            })),
        ));
        // Judged from a snapshot that is ready before the node takes its first connection.
        crate::conn_gate::rebuild(&inner);
        let config = NodeConfig {
            rpc: Some(handler_for(&inner)),
            media: Some(media),
            gate: Some(inner.conn_gate.clone() as Arc<dyn dissent_net::ConnectionGate>),
            ..net
        };
        let node = Node::spawn(&inner.identity.device, config).await?;
        let addr = node.addr().await;
        let engine = Engine { inner };
        let _ = engine.inner.node.set(node.clone());
        node.add_lookup(dissent_net::PEER, crate::peer_lookup::PeerLookup::new(&engine.inner))?;
        engine.refresh_lan_keys();
        engine.adopt_all_relays().await;
        engine.refetch_pictures();
        engine.reconcile_all_linked();
        engine.sweep_folder_staging();
        engine.load_blob_scopes();
        engine.release_unreferenced_at_start();
        // Local stamps must sort after every stored event, so the clock starts past the newest.
        if let Some(newest) = newest_stored {
            engine.clock().observe(newest, now_ms());
        }

        let ids: Vec<CommunityId> = {
            let mut guard = engine.write();
            guard.my_addr = Some(addr);
            for known in guard.addresses.peers() {
                if let Err(e) = node.remember(&known) {
                    debug!(error = %e, "could not remember stored peer address");
                }
            }
            guard.communities.keys().copied().collect()
        };
        engine.derive_current_epoch_keys(&ids);
        for id in ids {
            let bootstrap = engine.bootstrap_for(&id);
            let topic_rx = engine.subscribe_topic(id, bootstrap).await?;
            engine.spawn_receiver(id, topic_rx);
        }
        // A device that upgraded, or whose setting changed, says once per community whether it reads history
        // messages, so members count it without asking.
        engine.declare_history_everywhere();
        engine.spawn_addr_watch();
        engine.spawn_task(maintenance(Arc::downgrade(&engine.inner)));
        engine.spawn_task(crate::conn_gate::gate_loop(Arc::downgrade(&engine.inner)));
        engine.spawn_task(crate::store::log_flush_loop(Arc::downgrade(&engine.inner)));
        engine.spawn_task(crate::saved::reminder_clock(Arc::downgrade(&engine.inner)));
        engine.spawn_task(crate::presence::presence_loop(Arc::downgrade(&engine.inner)));
        engine.spawn_task(crate::typing::typing_loop(Arc::downgrade(&engine.inner)));
        engine.spawn_task(crate::dht_probe::dht_probe_loop(Arc::downgrade(&engine.inner)));
        engine.spawn_task(crate::calls::volunteers::volunteer_loop(Arc::downgrade(&engine.inner)));
        engine.resume_grant_asks();
        engine.prune_thumbnails();
        Ok((engine, rx))
    }

    /// Stops background tasks and the network node. Stored data stays on disk.
    pub async fn shutdown(self) -> Result<()> {
        // Peers drop us now, rather than when our last beacon runs out.
        let _ = tokio::time::timeout(crate::presence::OFFLINE_WAIT, self.send_offline()).await;
        // Calls this device forwards as a volunteer fail over now.
        self.withdraw_on_shutdown().await;
        self.flush_mls(true);
        self.inner.dirty_logs.flush();
        // From here nothing new starts (`spawn_task`, downloads, receive loops), so what is collected below is all
        // there is to drain. Set under the task list's lock, which `spawn_task` checks it under.
        {
            let _list = self.lock_tasks();
            self.inner.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let mut receivers = Vec::new();
        {
            let mut guard = self.write();
            for c in guard.communities.values_mut() {
                if let Some(task) = c.task.take() {
                    task.handle.abort();
                    receivers.push(task.handle);
                }
                c.sender = None;
            }
        }
        let mut tasks = std::mem::take(&mut *self.lock_tasks());
        tasks.extend(std::mem::take(&mut self.write().attach.tasks).into_values());
        for task in &tasks {
            task.abort();
        }
        self.node().shutdown().await?;
        if let Err(e) = self.inner.files.shutdown().await {
            warn!(error = %e, "could not shut down file storage");
        }
        // An aborted task drops what it holds, the endpoint's sockets among them, only when it next runs. Waiting for
        // them means a returned shutdown has let go of its port, so an engine started right after can bind it.
        let drained = tokio::time::timeout(SHUTDOWN_DRAIN, async {
            for task in tasks {
                let _ = task.await;
            }
            for task in receivers {
                let _ = task.await;
            }
        })
        .await;
        if drained.is_err() {
            warn!("engine tasks still running {SHUTDOWN_DRAIN:?} after shutdown");
        }
        Ok(())
    }

    /// A new receiver of engine notifications.
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    pub fn me(&self) -> MeView {
        let w = self.read();
        let (banner, banner_poster, banner_preset) = w.profile_banner_view(&self.inner.me);
        MeView {
            root_id: self.inner.me.to_string(),
            device_id: self.inner.identity.device_id().to_string(),
            suffix: self.inner.me.suffix(),
            display_name: w.my_name(),
            avatar: w.avatar_of(&self.inner.me),
            decoration: w.decoration_view(&self.inner.me),
            banner,
            banner_poster,
            banner_preset,
            theme: w.profile_theme(&self.inner.me),
            first_run: crate::local::first_run(&w),
        }
    }

    /// A `dissent://contact/...` link. While address discovery is on it is the short form, which
    /// opens through our user record. Otherwise, or without the DHT, it is the long form, which
    /// carries our cert, our name and our address.
    pub fn contact_link(&self) -> String {
        if self.inner.discovery.is_some() && self.address_discovery() {
            return dissent_discovery::short_url(&self.inner.me).to_string();
        }
        let w = self.read();
        let peers: Vec<String> = w.my_addr.iter().map(|a| self.shareable(a).to_string()).collect();
        let cert = self.inner.identity.cert.clone();
        let card = ContactCard::new(cert.clone(), &w.my_name(), peers.clone())
            .or_else(|_| ContactCard::new(cert, &w.anon_name(), peers));
        card.map(|c| c.to_url().to_string()).unwrap_or_default()
    }

    /// Every community we belong to: first in the order this device saved for the server rail, then
    /// the rest sorted by name.
    pub fn communities(&self) -> Vec<CommunitySummary> {
        let w = self.read();
        let mut out: Vec<CommunitySummary> =
            w.communities.values().map(|c| w.summary(c)).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        crate::rail_order::apply(&crate::rail_order::saved_order(&w), &mut out);
        out
    }

    /// Devices that may use this device's relay for the servers it belongs to: the devices of every
    /// current member of every server, plus our own other devices. It changes as members join, leave
    /// or are banned, so a caller compares the result with the last one it used.
    pub fn relay_member_devices(&self) -> Vec<DeviceId> {
        let w = self.read();
        let mut out: BTreeSet<DeviceId> = BTreeSet::new();
        for c in w.communities.values() {
            // A ban does not mark the member as left, so banned roots are skipped here as well.
            let state = c.state();
            for (root, member) in &state.members {
                if member.left || state.banned.contains(root) || *root == w.me {
                    continue;
                }
                out.extend(w.directory.devices_of(root));
            }
        }
        out.extend(w.directory.devices_of(&w.me));
        out.insert(self.inner.identity.device_id());
        out.into_iter().collect()
    }

    pub fn user_profile(&self, user: RootId) -> UserView {
        self.read().user_view(&user)
    }

    /// The latest relay measurements: the home relay and each relay's best latency. Empty before the
    /// node starts or before the first net report.
    pub fn relay_report(&self) -> dissent_net::RelayReport {
        self.inner.node.get().map(|node| node.relay_report()).unwrap_or_default()
    }

    /// DHT stats, peer count and home relay, for the status bar. Never fails: a DHT error
    /// leaves `dht` as `None`.
    pub async fn net_status(&self) -> NetStatusView {
        let dht = match &self.inner.discovery {
            Some(discovery) => discovery.stats().await.ok(),
            None => None,
        };
        let dials = self.inner.node.get().map(|node| node.dial_stats()).unwrap_or_default();
        let dials = DialsView {
            by_source: dials
                .by_source
                .into_iter()
                .map(|(source, count)| (source.to_string(), count))
                .collect(),
            failed: dials.failed,
            last_via: dials.last.map(|sample| sample.via.to_string()),
            last_connect_ms: dials.last.map(|sample| sample.connect_ms),
        };
        let peers = self
            .inner
            .neighbours
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .flatten()
            .collect::<BTreeSet<_>>()
            .len();
        let relay = self
            .read()
            .my_addr
            .as_ref()
            .and_then(|a| a.relay.as_ref())
            .and_then(|url| url.host_str().map(str::to_string));
        let relay_ms = self.relay_ms();
        NetStatusView { dht, peers, relay, relay_ms, dials }
    }

    /// The profile's paths, with the key its files are sealed under. Taken before a lock, so a file is read and
    /// written without holding the world.
    pub(crate) fn paths(&self) -> crate::store::Paths {
        self.read().paths.clone()
    }

    pub(crate) fn read(&self) -> RwLockReadGuard<'_, World> {
        self.inner
            .world
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn write(&self) -> RwLockWriteGuard<'_, World> {
        self.inner
            .world
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn clock(&self) -> MutexGuard<'_, HlcClock> {
        self.inner.clock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_tasks(&self) -> MutexGuard<'_, Vec<JoinHandle<()>>> {
        self.inner.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn node(&self) -> Node {
        self.inner
            .node
            .get()
            .cloned()
            .expect("node is set during start")
    }

    pub(crate) fn emit(&self, event: EngineEvent) {
        crate::conn_gate::note_event(&self.inner, &event);
        let _ = self.inner.events.send(event);
    }

    /// A fresh local HLC stamp.
    pub(crate) fn stamp(&self) -> Hlc {
        self.clock().now(now_ms())
    }

    /// Folds a remote HLC into our clock so later local stamps sort after it. Stamps far in
    /// the future are ignored, so one peer cannot push every later stamp out of order.
    pub(crate) fn observe(&self, remote: Hlc) {
        let now = now_ms();
        if remote.wall_ms <= now.saturating_add(MAX_CLOCK_SKEW_MS) {
            self.clock().observe(remote, now);
        }
    }

    /// Runs `fut` on the runtime and keeps its handle. Finished handles are dropped first.
    /// Once shutdown has started, nothing is started: a task begun during the drain would outlive it.
    pub(crate) fn spawn_task(&self, fut: impl Future<Output = ()> + Send + 'static) {
        // Checked under the task list's lock, which shutdown takes to set the flag, so a task is either in the list
        // shutdown drains or never started.
        let mut tasks = self.lock_tasks();
        if self.inner.stopping.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let handle = tokio::spawn(fut);
        tasks.retain(|t| !t.is_finished());
        tasks.push(handle);
    }

    /// Sets the community's receive task, aborting any task it replaces.
    pub(crate) fn set_receiver_task(&self, id: CommunityId, task: ReceiverTask) {
        let mut guard = self.write();
        // A receive loop started once shutdown has collected the others would outlive it.
        if self.inner.stopping.load(std::sync::atomic::Ordering::SeqCst) {
            task.handle.abort();
            return;
        }
        match guard.communities.get_mut(&id) {
            Some(c) => {
                if let Some(old) = c.task.replace(task) {
                    old.handle.abort();
                }
            }
            None => task.handle.abort(),
        }
    }

    /// Starts the receive loop for a community's topic.
    pub(crate) fn spawn_receiver(&self, id: CommunityId, rx: TopicReceiver) {
        let (stop, stop_rx) = oneshot::channel();
        let handle = tokio::spawn(receive_loop(
            Arc::downgrade(&self.inner),
            id,
            rx,
            stop_rx,
        ));
        self.set_receiver_task(id, ReceiverTask { handle, stop });
    }

    /// Devices of the members of `community`, used to dial it on startup and on join.
    pub(crate) fn bootstrap_for(&self, id: &CommunityId) -> Vec<DeviceId> {
        let w = self.read();
        w.communities
            .get(id)
            .map(|c| w.member_devices(c))
            .unwrap_or_default()
    }
}

/// Validates a display name: trimmed, non-empty, at most 64 characters.
pub(crate) fn clean_name(value: &str) -> Result<String> {
    let name = clean_text(value, "display name")?;
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(CoreError::Invalid(format!(
            "display name is longer than {MAX_NAME_CHARS} characters"
        )));
    }
    Ok(name)
}

/// Trims `value` and rejects it if nothing is left.
pub(crate) fn clean_text(value: &str, what: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(CoreError::Invalid(format!("{what} must not be empty")))
    } else {
        Ok(trimmed.to_string())
    }
}

/// Longest message text, in characters. Keeps every sealed event well under the gossip frame limit.
pub(crate) const MAX_MESSAGE_CHARS: usize = 8_000;

/// Message text, trimmed and capped at `MAX_MESSAGE_CHARS`.
pub(crate) fn clean_message(value: &str) -> Result<String> {
    let text = clean_text(value, "message")?;
    if text.contains(crate::attachments::MARK) {
        return Err(CoreError::Invalid("message contains a reserved marker".into()));
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return Err(CoreError::Invalid(format!("message is longer than {MAX_MESSAGE_CHARS} characters")));
    }
    Ok(text)
}

pub(crate) fn not_found(id: &CommunityId) -> CoreError {
    CoreError::NotFound(format!("community {id}"))
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Seeds of the communities we founded: those whose `community.key` file we hold. A key file that does not
/// open under `vault` is an error, so startup stops rather than running without the owner's key.
fn load_founded(w: &World, vault: &Vault) -> Result<BTreeMap<CommunityId, [u8; 32]>> {
    let mut founded = BTreeMap::new();
    for id in w.communities.keys() {
        if let Some(seed) = read_community_key(&w.paths.community_key(id), vault, id)? {
            founded.insert(*id, seed);
        }
    }
    Ok(founded)
}

/// Restores this device's MLS state from `mls.bin`, which is sealed under `vault`, and loads the
/// groups of every community we hold. A plaintext file from before sealing is sealed in place
/// first. A snapshot that does not open under this vault is an error, because starting empty would
/// overwrite it. Any other unreadable snapshot starts an empty client, so the device must rejoin.
fn open_mls(identity: &Identity, w: &World, vault: &Vault) -> Result<MlsClient> {
    let groups: Vec<[u8; 32]> = w
        .communities
        .keys()
        .map(|id| id.0)
        .chain(w.conv_book.convs.values().filter(|m| m.ready && !m.left).map(|m| m.id.0))
        .collect();
    let path = w.paths.mls_state();
    let snapshot = std::fs::read(&path).ok().and_then(|bytes| {
        if !MlsClient::is_legacy_snapshot(&bytes) {
            return Some(bytes);
        }
        match MlsClient::migrate_legacy(&bytes, vault) {
            Ok(sealed) => {
                if let Err(e) = write_bytes_atomic(&path, &sealed) {
                    warn!(error = %e, "could not save the migrated MLS state");
                }
                Some(sealed)
            }
            Err(e) => {
                warn!(error = %e, "plaintext MLS state could not be migrated; starting empty");
                None
            }
        }
    });
    let restored = match snapshot {
        Some(bytes) => {
            MlsClient::restore_sealed(&identity.device, &identity.cert, vault, &bytes, &groups)
        }
        None => MlsClient::new(&identity.device, &identity.cert),
    };
    match restored {
        Ok(mut client) => {
            // Resume past every sender generation that may have been used before the last restart.
            client.restore_reservations(crate::sealed::read_reservations(&w.paths, &crate::sealed::reserve_path(&path))?);
            client
                .resume_sends()
                .map_err(|e| CoreError::Invalid(format!("MLS state could not resume its sends: {e}")))?;
            Ok(client)
        }
        Err(dissent_mls::MlsError::Sealed(e)) => Err(CoreError::Invalid(format!(
            "MLS state cannot be opened with this vault: {e}"
        ))),
        Err(e) => {
            warn!(error = %e, "MLS state could not be restored; starting empty");
            Ok(MlsClient::new(&identity.device, &identity.cert).expect("fresh MLS client"))
        }
    }
}
