//! Sealed message text. A channel message's text is encrypted under the community's MLS group.
//! The DAG keeps the kind, the target and the epoch in clear, so permissions need no key. Each
//! device recovers plaintext locally and keeps it in its content view and `content.log`.
//! See `docs/design/05-encrypted-servers.md`.

use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dissent_events::{EventId, Hlc, Payload, SealedKind, SignedEvent};
use dissent_identity::{CommunityId, DeviceId};
use dissent_mls::{MlsClient, MlsError, Reservation};

use crate::attachments::{ManifestEntry, SealedHeader};
use crate::engine::Engine;
use crate::error::{CoreError, Result};
use crate::store::{append_sealed_records, content_vault, write_bytes_atomic, write_bytes_unsynced};
use crate::text_commit::{self, TextCommitment, TextSalt};
use crate::world::{ContentRecord, ContentTail};

/// Ratchet steps before the MLS state is flushed regardless of time.
const FLUSH_EVERY_STEPS: u64 = 100;
/// Longest time ratchet steps may stay unflushed while the device runs.
const FLUSH_EVERY: Duration = Duration::from_secs(1);

pub(crate) fn mls_err(e: MlsError) -> CoreError {
    CoreError::Invalid(format!("encryption: {e}"))
}

/// The file of the sender reservations, beside the MLS state. A missing file holds none.
pub(crate) fn reserve_path(mls_path: &std::path::Path) -> std::path::PathBuf {
    mls_path.with_file_name("mls_reserve.bin")
}

/// The sender reservations persisted at `path`.
pub(crate) fn read_reservations(paths: &crate::store::Paths, path: &std::path::Path) -> Result<Vec<([u8; 32], Reservation)>> {
    let marks: Option<std::collections::BTreeMap<[u8; 32], Reservation>> = paths.read_bin(path)?;
    Ok(marks.unwrap_or_default().into_iter().collect())
}

impl Engine {
    /// Encrypts an application message with the sender ratchet. A send past the group's reserved mark first
    /// persists a new mark a step further on, and only then uses its generation. So after a crash the device
    /// resumes past every generation it may have used.
    pub(crate) fn mls_encrypt(&self, group: &[u8; 32], plaintext: &[u8]) -> dissent_mls::Result<Vec<u8>> {
        self.with_mls_ratchet(|mls| self.encrypt_reserving(mls, group, plaintext))
    }

    /// The sender ratchet's encryption, with the reservations written to disk durably before any send uses
    /// them. Call under the MLS lock.
    pub(crate) fn encrypt_reserving(
        &self,
        mls: &mut MlsClient,
        group: &[u8; 32],
        plaintext: &[u8],
    ) -> dissent_mls::Result<Vec<u8>> {
        let path = reserve_path(&self.inner.mls_path);
        let store = &self.inner.store;
        mls.encrypt_reserving(group, plaintext, &mut |marks| {
            let map: std::collections::BTreeMap<[u8; 32], Reservation> = marks.iter().copied().collect();
            store.write_bin(&path, &map).map_err(|_| MlsError::Rejected("could not persist a sender reservation"))
        })
    }

    /// Drops `group` from the MLS state, with its send mark, and rewrites the marks file without it, so no
    /// mark outlives its group on disk either. A group that is not held does nothing.
    pub(crate) fn forget_group(&self, group: &[u8; 32]) -> dissent_mls::Result<()> {
        let marks = self.with_mls(|mls| {
            mls.drop_group(group)?;
            Ok(mls.reservations())
        })?;
        let map: std::collections::BTreeMap<[u8; 32], Reservation> = marks.into_iter().collect();
        self.inner
            .store
            .write_bin(&reserve_path(&self.inner.mls_path), &map)
            .map_err(|_| MlsError::Rejected("could not persist the sender reservations"))
    }

    /// Runs an MLS operation that changes group membership, an epoch, or the key package pool.
    /// The state is written at once. Never call this while holding the world lock.
    pub(crate) fn with_mls<T>(
        &self,
        op: impl FnOnce(&mut MlsClient) -> dissent_mls::Result<T>,
    ) -> dissent_mls::Result<T> {
        let mut mls = self
            .inner
            .mls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let out = op(&mut mls)?;
        let bytes = mls.snapshot_sealed(&self.inner.vault)?;
        drop(mls);
        self.write_mls_snapshot(&bytes, true);
        Ok(out)
    }

    /// Runs a ratchet step: encrypting or decrypting one application message. The state is
    /// flushed at most once a second, or every `FLUSH_EVERY_STEPS` steps, and on shutdown.
    pub(crate) fn with_mls_ratchet<T>(
        &self,
        op: impl FnOnce(&mut MlsClient) -> dissent_mls::Result<T>,
    ) -> dissent_mls::Result<T> {
        let out = {
            let mut mls = self
                .inner
                .mls
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            op(&mut mls)?
        };
        let steps = self.inner.mls_dirty.fetch_add(1, Ordering::Relaxed) + 1;
        let due = self
            .inner
            .mls_flushed_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
            >= FLUSH_EVERY;
        if steps >= FLUSH_EVERY_STEPS || due {
            self.flush_mls(false);
        }
        Ok(out)
    }

    /// Writes the MLS state if any ratchet steps are unflushed. Called on shutdown and by
    /// maintenance, so a quiet device still persists its last steps.
    pub(crate) fn flush_mls(&self, durable: bool) {
        if self.inner.mls_dirty.load(Ordering::Relaxed) == 0 {
            return;
        }
        let bytes = {
            let mls = self
                .inner
                .mls
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            mls.snapshot_sealed(&self.inner.vault)
        };
        match bytes {
            Ok(bytes) => self.write_mls_snapshot(&bytes, durable),
            Err(e) => tracing::warn!(error = %e, "could not snapshot MLS state"),
        }
    }

    fn write_mls_snapshot(&self, bytes: &[u8], durable: bool) {
        // The state may depend on events logged since the last group flush, so those logs go first.
        self.inner.dirty_logs.flush();
        let written = if durable {
            write_bytes_atomic(&self.inner.mls_path, bytes)
        } else {
            write_bytes_unsynced(&self.inner.mls_path, bytes)
        };
        if let Err(e) = written {
            tracing::warn!(error = %e, "could not persist MLS state");
            return;
        }
        self.inner.mls_dirty.store(0, Ordering::Relaxed);
        *self
            .inner
            .mls_flushed_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = std::time::Instant::now();
    }

    /// Reads the MLS state without saving it.
    pub(crate) fn with_mls_read<T>(&self, op: impl FnOnce(&MlsClient) -> T) -> T {
        let mls = self
            .inner
            .mls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        op(&mls)
    }

    /// Current epoch of a community's group, if this device is in it.
    /// The MLS epoch this device is in for `community`. None when it has no group, as for a storage
    /// member. A removal commit moves it, so a test can wait for one to land.
    pub fn mls_epoch(&self, community: CommunityId) -> Option<u64> {
        let mls = self
            .inner
            .mls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        mls.epoch(&community.0).ok()
    }

    /// Encrypts `text` for a community's group, with a commitment to it in the cleartext header. Returns the epoch
    /// and the payload bytes. See `seal_text`.
    pub(crate) fn seal(&self, community: CommunityId, text: &str) -> Result<(u64, Vec<u8>)> {
        let sealed = self.seal_text(community, text, Vec::new())?;
        Ok((sealed.epoch, sealed.ciphertext))
    }

    /// Encrypts `text` for a community's group in the MLS form. The payload is the cleartext header (`manifest` and
    /// the commitment to the text, see `text_commit`) in front of the MLS ciphertext, which seals the text and the
    /// commitment's salt. Written to disk at once: a crash that lost the sender ratchet could reuse a key for the
    /// next message.
    pub(crate) fn seal_text(&self, community: CommunityId, text: &str, manifest: Vec<ManifestEntry>) -> Result<SealedText> {
        if self.banned_device_in_group(community) {
            return Err(CoreError::Invalid("a banned member could not be removed from this server yet, so this was not sent: try again in a moment".into()));
        }
        let salt = TextSalt::random();
        let plaintext = text_commit::plaintext(text, &salt).map_err(|e| CoreError::Encoding(e.to_string()))?;
        let (epoch, mls_ciphertext) = self
            .with_mls(|mls| {
                let epoch = mls.epoch(&community.0)?;
                let ciphertext = self.encrypt_reserving(mls, &community.0, &plaintext)?;
                Ok((epoch, ciphertext))
            })
            .map_err(mls_err)?;
        let header = SealedHeader { manifest, commitment: Some(TextCommitment::of(&salt, text)) };
        let ciphertext = crate::attachments::wrap_header(&header, mls_ciphertext)?;
        Ok(SealedText { epoch, ciphertext, salt })
    }

    /// Records decrypted text for a content key, unless we already hold newer text for it.
    pub(crate) fn store_content(
        &self,
        community: CommunityId,
        key: EventId,
        hlc: Hlc,
        text: String,
    ) {
        self.store_salted_text(community, key, hlc, text, None);
    }

    /// Records decrypted text for a content key, with the salt its author committed to it with, unless we already
    /// hold newer text for it. The salt is kept in memory and in the same record, so this device can resend the text
    /// to a member that cannot open it (`late_text`).
    pub(crate) fn store_salted_text(&self, community: CommunityId, key: EventId, hlc: Hlc, text: String, salt: Option<TextSalt>) {
        let mut w = self.write();
        let paths = w.paths.clone();
        let Some(c) = w.communities.get_mut(&community) else {
            return;
        };
        if c.content.get(&key).is_some_and(|(have, _)| *have >= hlc) {
            return;
        }
        c.content.insert(key, (hlc, text.clone()));
        if let Some(salt) = salt {
            c.salts.insert(TextCommitment::of(&salt, &text), salt);
        }
        w.index_community_message(community, key, &text);
        let record = ContentRecord { key, hlc, text };
        let key = content_vault(&self.inner.vault, &community);
        let path = paths.content_log(&community);
        let written = match salt {
            Some(salt) => append_sealed_records(&path, &key, &[(record, ContentTail { salt })]),
            None => append_sealed_records(&path, &key, &[record]),
        };
        if let Err(e) = written {
            tracing::warn!(community = %community, error = %e, "could not persist decrypted text");
        }
    }

    /// Decrypts every sealed event this device can read and does not yet hold text for.
    ///
    /// A message from a later epoch than ours means we missed a commit. Then we ask its author for
    /// the commits, and retry once, in the background. A message in the MLS form that the group can no longer open
    /// (its epoch is past the window of past epochs, or its sender generation is past the out-of-order tolerance) is
    /// asked of its author instead (`late_text`), and, when its author committed to its text, of any member online. A message in the history form whose epoch key this device lacks
    /// asks members for the history keys.
    pub(crate) fn unseal_pending(&self, community: CommunityId) {
        if self.secret_behind(community) {
            self.spawn_secret_refresh(community);
        }
        self.unseal_pass(community, true);
    }

    pub(crate) fn unseal_pass(&self, community: CommunityId, may_catch_up: bool) {
        #[cfg(feature = "test-hooks")]
        if self.inner.hold_unseal.load(Ordering::Relaxed) {
            return;
        }
        let own_device = self.inner.identity.device_id();
        let our_epoch = self.mls_epoch(community);
        let (candidates, present): (Vec<SignedEvent>, Option<Hlc>) = {
            let w = self.read();
            let Some(c) = w.communities.get(&community) else {
                return;
            };
            let candidates = c
                .sealed_in_order()
                .into_iter()
                .filter(|se| {
                    let Some((key, hlc)) = content_key(se) else {
                        return false;
                    };
                    se.event.body.device != own_device
                        && c.content.get(&key).is_none_or(|(have, _)| *have < hlc)
                })
                .collect();
            // Messages from before this device's current membership are not asked for: the author refuses them.
            (candidates, c.state().present_since(&self.inner.me))
        };
        let mut late = Vec::new();
        let mut vouched = Vec::new();
        let mut keys_missing = false;
        for se in candidates {
            if let Payload::PrivateSealed {
                generation,
                ciphertext,
                ..
            } = &se.event.body.payload
            {
                self.unseal_private(community, &se, *generation, ciphertext);
                continue;
            }
            let Payload::Sealed {
                epoch,
                ciphertext,
                kind,
            } = &se.event.body.payload
            else {
                continue;
            };
            let epoch = *epoch;
            let (header, mls_ciphertext) = crate::attachments::split_header(ciphertext);
            let manifest = header.manifest;
            if !manifest.is_empty() {
                for entry in &manifest {
                    self.add_blob_scope(entry.hash, crate::blob_gate::Scope::Community(community));
                }
                self.mirror_manifest(se.event.body.device, &manifest);
            }
            let ahead = our_epoch.is_some_and(|ours| epoch > ours);
            let after_join = present.is_some_and(|at| se.event.body.hlc >= at);
            let history = matches!(kind, SealedKind::HistoryMessage);
            let outcome = match Window::of(our_epoch, epoch) {
                // Commits are missing. Opening now cannot work, so only the catch-up below runs.
                Window::Ahead => None,
                _ if history => self
                    .open_history_text(community, epoch, mls_ciphertext)
                    .map(|bytes| (bytes, se.event.body.device)),
                // The group dropped this epoch's keys, or never had them: no try can open it.
                Window::Gone | Window::NoGroup => None,
                Window::Held => self
                    .with_mls_ratchet(|mls| mls.decrypt_application(&community.0, mls_ciphertext))
                    .ok(),
            };
            let Some((bytes, device)) = outcome else {
                if may_catch_up && ahead {
                    self.catch_up_in_background(community, se.event.body.device);
                } else if history && !ahead && after_join {
                    keys_missing = true;
                } else if !history && !ahead && after_join && our_epoch.is_some() {
                    late.push((se.event.id, se.event.body.device));
                    if header.commitment.is_some() {
                        vouched.push(se.event.id);
                    }
                }
                continue;
            };
            if device != se.event.body.device {
                continue;
            }
            let Some((text, salt)) = text_commit::open_plaintext(&bytes) else {
                continue;
            };
            self.accept_opened_text(community, &se, text, salt);
        }
        if keys_missing {
            self.fetch_history_keys_soon(community);
        }
        if !late.is_empty() {
            self.ask_late_text(community, late);
        }
        self.ask_vouched_text(community, vouched);
    }

    /// Keeps the text of a sealed event this device opened or was sent by its author. The cleartext manifest must
    /// describe exactly the files in the text; otherwise the sender advertised a different blob, and the text is
    /// refused. `salt` is kept with the text only when it opens the commitment in the signed header, so this device
    /// never resends a text under a commitment it does not match. Returns whether the text was kept.
    pub(crate) fn accept_opened_text(&self, community: CommunityId, se: &SignedEvent, text: String, salt: Option<TextSalt>) -> bool {
        let Payload::Sealed { ciphertext, .. } = &se.event.body.payload else {
            return false;
        };
        let (header, _) = crate::attachments::split_header(ciphertext);
        let (_, files) = crate::attachments::unpack(&text);
        if !crate::attachments::manifest_matches(&header.manifest, &files) {
            tracing::warn!(community = %community, "refused a message whose manifest does not match");
            return false;
        }
        let Some((key, hlc)) = content_key(se) else {
            return false;
        };
        let salt = salt.filter(|salt| header.commitment.is_some_and(|c| c.opens(salt, &text)));
        let for_hook = text.clone();
        self.store_salted_text(community, key, hlc, text, salt);
        self.auto_download(Some(community), key.to_string(), &for_hook);
        true
    }

    /// Fetches missed commits from `device`, or else from a gossip neighbour, and retries decryption once. Only one
    /// request per device and community is in flight at a time.
    fn catch_up_in_background(&self, community: CommunityId, device: DeviceId) {
        let fresh = self
            .inner
            .mls_catching_up
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((community, device));
        if !fresh {
            return;
        }
        let engine = self.clone();
        self.spawn_task(async move {
            // The author may be gone by now, as when the message came from a seeder or a third member. Any neighbour
            // on the topic holds the commits too.
            if !engine.mls_catch_up_commits(community, device).await {
                let neighbours: Vec<DeviceId> = engine
                    .inner
                    .neighbours
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(&community)
                    .map(|set| set.iter().copied().filter(|d| *d != device).collect())
                    .unwrap_or_default();
                for peer in neighbours {
                    if engine.mls_catch_up_commits(community, peer).await {
                        break;
                    }
                }
            }
            engine.unseal_pass(community, false);
            engine
                .inner
                .mls_catching_up
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&(community, device));
        });
    }
}

/// A text sealed in the MLS form: the epoch, the payload bytes (header and ciphertext), and the salt of the
/// commitment in the header, which the sender keeps with its own copy of the text.
pub(crate) struct SealedText {
    pub epoch: u64,
    pub ciphertext: Vec<u8>,
    pub salt: TextSalt,
}

/// Where a message's epoch stands against the group's current one, for the MLS form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Window {
    /// This device has no group, as for a storage member or a joiner not yet added.
    NoGroup,
    /// Later than ours: commits are missing.
    Ahead,
    /// Ours or a past epoch the group still keeps keys for.
    Held,
    /// Older than the past epochs the group keeps.
    Gone,
}

impl Window {
    fn of(ours: Option<u64>, epoch: u64) -> Self {
        match ours {
            None => Window::NoGroup,
            Some(ours) if epoch > ours => Window::Ahead,
            Some(ours) if ours - epoch > dissent_mls::PAST_EPOCHS as u64 => Window::Gone,
            Some(_) => Window::Held,
        }
    }
}

/// The content key a sealed event writes under, and the hlc that orders it. A message or reply
/// keys by its own id. An edit keys by its target.
pub(crate) fn content_key(se: &SignedEvent) -> Option<(EventId, Hlc)> {
    let hlc = se.event.body.hlc;
    // A private-channel message keys its content like a sealed one. Its kind is the same.
    let kind = match &se.event.body.payload {
        Payload::Sealed { kind, .. } | Payload::PrivateSealed { kind, .. } => kind,
        _ => return None,
    };
    match kind {
        SealedKind::Message | SealedKind::HistoryMessage | SealedKind::Reply { .. } => Some((se.event.id, hlc)),
        SealedKind::React { .. } | SealedKind::Unreact { .. } | SealedKind::Vote { .. } => Some((se.event.id, hlc)),
        SealedKind::Edit { target } => Some((*target, hlc)),
    }
}
