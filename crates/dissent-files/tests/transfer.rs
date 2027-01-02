//! End-to-end transfers between loopback endpoints. Each endpoint binds 127.0.0.1 only and has
//! relays disabled, so nothing reaches the network and Windows Firewall does not prompt.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use std::time::{Duration, Instant};

use dissent_files::{
    cipher_len, sanitize_name, FileRef, Files, FilesError, Input, MirrorPolicy, Timeouts, ALPN,
    DISK_MARGIN, MAX_BYTES_INPUT, MAX_FILE_SIZE,
};
use iroh::endpoint::Connection;
use iroh::protocol::Router;
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::EndpointAddr;
use iroh::{endpoint::presets, Endpoint, RelayMode};
use iroh_blobs::provider::events::{
    EventMask, EventSender, ProviderMessage, RequestMode, RequestUpdate,
};
use iroh_blobs::{BlobsProtocol, Hash, HashAndFormat};

const MIB: usize = 1024 * 1024;

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("dissent-files-{:016x}", rand::random::<u64>()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Peer {
    files: Files,
    endpoint: Endpoint,
    _router: Router,
    dir: TestDir,
}

impl Peer {
    async fn new() -> Self {
        Self::build(None, None, None).await
    }

    async fn with_limit(limit: Option<u64>) -> Self {
        Self::build(limit, None, None).await
    }

    async fn build(limit: Option<u64>, gc: Option<Duration>, timeouts: Option<Timeouts>) -> Self {
        let dir = TestDir::new();
        let data = dir.path().join("data");
        let mut files = match gc {
            Some(interval) => Files::open_with_gc_interval(&data, interval).await.unwrap(),
            None => Files::open(&data).await.unwrap(),
        };
        if let Some(limit) = limit {
            files = files.with_size_limit(limit);
        }
        if let Some(timeouts) = timeouts {
            files = files.with_timeouts(timeouts);
        }
        let endpoint = loopback_endpoint().await;
        let router = Router::builder(endpoint.clone())
            .accept(ALPN, files.protocol_handler())
            .spawn();
        Self {
            files,
            endpoint,
            _router: router,
            dir,
        }
    }

    fn addr(&self) -> iroh::EndpointAddr {
        self.endpoint.addr()
    }

    fn downloads(&self) -> PathBuf {
        self.dir.path().join("downloads")
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr(SocketAddr::from(([127, 0, 0, 1], 0)))
        .unwrap()
        .bind()
        .await
        .unwrap()
}

fn sample(n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect()
}

fn blake3_of(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

#[tokio::test]
async fn five_mib_file_moves_between_peers() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let plain = sample(5 * MIB);

    let src = alice.dir.path().join("photo.bin");
    fs::write(&src, &plain).unwrap();
    let fref = alice
        .files
        .add(Input::Path {
            path: src,
            mime: "image/png".into(),
        })
        .await
        .unwrap();
    assert_eq!(fref.size, plain.len() as u64);
    assert_eq!(fref.cipher_size, cipher_len(plain.len() as u64));
    assert_eq!(fref.name, "photo.bin");

    // Alice's store holds ciphertext: its hash is the ciphertext hash and it is not the plaintext.
    let stored = alice
        .files
        .store()
        .blobs()
        .get_bytes(fref.hash)
        .await
        .unwrap();
    assert_eq!(blake3_of(&stored), fref.hash);
    assert_ne!(stored.as_ref(), plain.as_slice());
    assert_ne!(fref.hash, blake3_of(&plain));

    let mut last = (0, 0);
    let out = bob
        .files
        .fetch(
            &bob.endpoint,
            &[alice.addr()],
            &fref,
            &bob.downloads(),
            |done, total| {
                last = (done, total);
            },
        )
        .await
        .unwrap();
    assert_eq!(fs::read(&out).unwrap(), plain);
    assert_eq!(out.file_name().unwrap(), "photo.bin");
    assert_eq!(last, (fref.cipher_size, fref.cipher_size));
}

#[tokio::test]
async fn adding_a_file_reports_its_encryption_up_to_the_whole_ciphertext() {
    let dir = TestDir::new();
    let files = Files::open(dir.path()).await.unwrap();
    let source = dir.path().join("big.bin");
    fs::write(&source, vec![7u8; 3 * MIB + 5]).unwrap();
    let seen: Arc<std::sync::Mutex<Vec<(u64, u64)>>> = Arc::default();
    let into = seen.clone();
    let fref = files
        .add_with_progress(Input::Path { path: source, mime: "application/octet-stream".into() }, move |done, total| {
            into.lock().unwrap().push((done, total));
        })
        .await
        .unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen.len() > 1, "more than one report for a file of several chunks");
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "reports only move forward");
    assert!(seen.iter().all(|(done, total)| *total == fref.cipher_size && done <= total));
    assert_eq!(seen.last().map(|(done, _)| *done), Some(fref.cipher_size), "the last report is the whole ciphertext");
}

#[tokio::test]
async fn empty_and_small_files_roundtrip() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    for plain in [Vec::new(), vec![0xAB_u8]] {
        let fref = alice
            .files
            .add(Input::Bytes {
                name: "tiny.txt".into(),
                mime: "text/plain".into(),
                data: plain.clone(),
            })
            .await
            .unwrap();
        let out = bob
            .files
            .fetch(
                &bob.endpoint,
                &[alice.addr()],
                &fref,
                &bob.downloads(),
                |_, _| {},
            )
            .await
            .unwrap();
        assert_eq!(fs::read(out).unwrap(), plain);
    }
}

#[tokio::test]
async fn hostile_name_stays_inside_downloads() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "../../evil".into(),
            mime: "text/plain".into(),
            data: b"hi".to_vec(),
        })
        .await
        .unwrap();
    assert_eq!(fref.name, "evil");
    let out = bob
        .files
        .fetch(
            &bob.endpoint,
            &[alice.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(out.parent().unwrap(), bob.downloads());
    assert_eq!(fs::read(&out).unwrap(), b"hi");
}

#[tokio::test]
async fn second_download_gets_a_new_name() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "notes.txt".into(),
            mime: "text/plain".into(),
            data: b"one".to_vec(),
        })
        .await
        .unwrap();
    let first = bob
        .files
        .fetch(
            &bob.endpoint,
            &[alice.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    let second = bob
        .files
        .fetch(
            &bob.endpoint,
            &[alice.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(first.file_name().unwrap(), "notes.txt");
    assert_eq!(second.file_name().unwrap(), "notes (1).txt");
}

#[tokio::test]
async fn wrong_hash_fails() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let real = alice
        .files
        .add(Input::Bytes {
            name: "a.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(1000),
        })
        .await
        .unwrap();
    let mut forged = real.clone();
    forged.hash[0] ^= 0xFF;
    let err = bob
        .files
        .fetch(
            &bob.endpoint,
            &[alice.addr()],
            &forged,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::Fetch(_)), "{err:?}");
    assert!(!bob.downloads().exists() || fs::read_dir(bob.downloads()).unwrap().next().is_none());
}

#[tokio::test]
async fn wrong_key_decrypts_to_error_and_leaves_no_file() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let real = alice
        .files
        .add(Input::Bytes {
            name: "secret.txt".into(),
            mime: "text/plain".into(),
            data: sample(3 * MIB),
        })
        .await
        .unwrap();
    let mut wrong = real.clone();
    wrong.key[0] ^= 1;
    let err = bob
        .files
        .fetch(
            &bob.endpoint,
            &[alice.addr()],
            &wrong,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::Decrypt), "{err:?}");
    assert!(!bob.downloads().join("secret.txt").exists());
    let leftovers: Vec<_> = fs::read_dir(bob.downloads()).unwrap().collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[tokio::test]
async fn size_limit_is_enforced_on_add_and_fetch() {
    let alice = Peer::with_limit(Some(MIB as u64)).await;
    let bob = Peer::new().await;

    let err = alice
        .files
        .add(Input::Bytes {
            name: "big.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(2 * MIB),
        })
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::TooLarge { .. }), "{err:?}");

    // A reference over the receiver's limit is refused before any network use, even with no providers.
    let big = bob
        .files
        .add(Input::Bytes {
            name: "big.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(2 * MIB),
        })
        .await
        .unwrap();
    let err = alice
        .files
        .fetch(&alice.endpoint, &[], &big, &alice.downloads(), |_, _| {})
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::TooLarge { .. }), "{err:?}");

    // A reference whose ciphertext size disagrees with its plaintext size is refused.
    let mut lying = big.clone();
    lying.size = 10;
    let err = alice
        .files
        .fetch(&alice.endpoint, &[], &lying, &alice.downloads(), |_, _| {})
        .await
        .unwrap_err();
    // The ciphertext is over the limit, so the cap check fires first.
    assert!(matches!(err, FilesError::TooLarge { .. }), "{err:?}");
    let mut mismatched = big.clone();
    mismatched.size = 10;
    mismatched.cipher_size = cipher_len(10) + 1;
    let err = alice
        .files
        .fetch(
            &alice.endpoint,
            &[],
            &mismatched,
            &alice.downloads(),
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::BadRef(_)), "{err:?}");
}

#[tokio::test]
async fn seeder_serves_ciphertext_it_cannot_read() {
    let alice = Peer::new().await;
    let seeder = Peer::new().await;
    let carol = Peer::new().await;
    let plain = sample(3 * MIB + 5);

    let fref = alice
        .files
        .add(Input::Bytes {
            name: "doc.pdf".into(),
            mime: "application/pdf".into(),
            data: plain.clone(),
        })
        .await
        .unwrap();

    // The seeder knows only the public hash and ciphertext size, never the key.
    let mut seen = 0;
    seeder
        .files
        .mirror(
            &seeder.endpoint,
            &[alice.addr()],
            fref.hash,
            fref.cipher_size,
            MirrorPolicy::default(),
            |done, _| seen = done,
        )
        .await
        .unwrap();
    assert_eq!(seen, fref.cipher_size);
    assert!(seeder.files.store().blobs().has(fref.hash).await.unwrap());
    // The seeder holds no plaintext blob.
    assert!(!seeder
        .files
        .store()
        .blobs()
        .has(blake3_of(&plain))
        .await
        .unwrap());

    // Carol gets the file from the seeder, with the key she received separately.
    let out = carol
        .files
        .fetch(
            &carol.endpoint,
            &[seeder.addr()],
            &fref,
            &carol.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(fs::read(out).unwrap(), plain);
}

#[cfg(windows)]
#[tokio::test]
async fn a_fetched_file_carries_the_mark_of_the_web() {
    let sender = Peer::new().await;
    let receiver = Peer::new().await;
    let fref = sender
        .files
        .add(Input::Bytes { name: "a.txt".into(), mime: "text/plain".into(), data: sample(1024) })
        .await
        .unwrap();
    let path = receiver
        .files
        .fetch(&receiver.endpoint, &[sender.addr()], &fref, &receiver.downloads(), |_, _| {})
        .await
        .unwrap();
    let stream = std::fs::read_to_string(format!("{}:Zone.Identifier", path.display())).unwrap();
    assert!(stream.contains("ZoneId=3"), "{stream}");
    assert_eq!(std::fs::read(&path).unwrap(), sample(1024));
}

#[tokio::test]
async fn fetch_falls_back_to_the_next_provider() {
    let alice = Peer::new().await;
    let dead = Peer::new().await;
    let bob = Peer::new().await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "x.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(100),
        })
        .await
        .unwrap();
    // The first address is a peer that does not have the blob, so the request must fall through.
    let out = bob
        .files
        .fetch(
            &bob.endpoint,
            &[dead.addr(), alice.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(fs::read(out).unwrap().len(), 100);
}

#[tokio::test]
async fn pin_and_unpin() {
    let alice = Peer::new().await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "p.txt".into(),
            mime: "text/plain".into(),
            data: b"keep".to_vec(),
        })
        .await
        .unwrap();
    alice.files.pin(fref.hash).await.unwrap();
    assert!(alice.files.unpin(fref.hash).await.unwrap());
    assert!(!alice.files.unpin(fref.hash).await.unwrap());
    let missing = [9u8; 32];
    assert!(alice.files.pin(missing).await.is_err());
}

#[tokio::test]
async fn ciphertext_survives_reopen_and_serves_again() {
    let dir = TestDir::new();
    let data = dir.path().join("data");
    let fref: FileRef;
    {
        let files = Files::open(&data).await.unwrap();
        fref = files
            .add(Input::Bytes {
                name: "keep.txt".into(),
                mime: "text/plain".into(),
                data: b"persisted".to_vec(),
            })
            .await
            .unwrap();
        files.shutdown().await.unwrap();
    }
    let files = Files::open(&data).await.unwrap();
    assert!(files.store().blobs().has(fref.hash).await.unwrap());
    files.shutdown().await.unwrap();
}

#[test]
fn name_sanitizer_is_applied_to_hostile_refs() {
    let r = FileRef {
        hash: [0; 32],
        size: 0,
        cipher_size: cipher_len(0),
        name: "C:\\x".into(),
        mime: "text/plain".into(),
        key: [0; 32],
        nonce_prefix: [0; 8],
    };
    assert_eq!(r.safe_name(), "x");
    assert_eq!(sanitize_name(&r.name), "x");
}

/// A provider that accepts the connection and then never answers a request.
#[derive(Debug)]
struct Silent;

impl ProtocolHandler for Silent {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let _held = connection;
        std::future::pending::<()>().await;
        Ok(())
    }
}

async fn silent_provider() -> (Endpoint, Router) {
    let endpoint = loopback_endpoint().await;
    let router = Router::builder(endpoint.clone())
        .accept(ALPN, Silent)
        .spawn();
    (endpoint, router)
}

fn timeouts(connect: Duration, stall: Duration, base: Duration) -> Timeouts {
    Timeouts {
        connect,
        stall,
        base,
        per_mib: Duration::ZERO,
        max: Duration::from_secs(60),
        refused_retry: Duration::ZERO,
    }
}

async fn is_pinned(files: &Files, hash: [u8; 32]) -> bool {
    files.unpin(hash).await.unwrap()
}

/// Polls until the blob is gone from the store, up to about five seconds.
async fn wait_until_gone(files: &Files, hash: [u8; 32]) -> bool {
    let hash = iroh_blobs::Hash::from_bytes(hash);
    for _ in 0..200 {
        if matches!(
            files.store().blobs().status(hash).await.unwrap(),
            iroh_blobs::api::proto::BlobStatus::NotFound
        ) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

async fn silent_file(alice: &Peer) -> FileRef {
    alice
        .files
        .add(Input::Bytes {
            name: "x.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(200_000),
        })
        .await
        .unwrap()
}

#[test]
fn timeout_budget_scales_and_caps() {
    let t = Timeouts::default();
    assert_eq!(t.connect, Duration::from_secs(15));
    assert_eq!(t.stall, Duration::from_secs(30));
    assert_eq!(t.overall(0), Duration::from_secs(60));
    assert_eq!(t.overall(1), Duration::from_secs(70));
    assert_eq!(t.overall(5 * MIB as u64), Duration::from_secs(60 + 50));
    assert_eq!(t.overall(5 * MIB as u64 + 1), Duration::from_secs(60 + 60));
    // The overall cap is 30 days: a 500 GB file at 1 MB/s takes about six days. Stall timeouts catch a dead link
    // long before that.
    assert_eq!(t.max, Duration::from_secs(30 * 24 * 60 * 60));
    let gb500 = 500 * 1024 * MIB as u64;
    assert_eq!(t.overall(gb500), t.max, "500 GB gets the whole 30 days");
    assert!(t.max > Duration::from_secs(gb500 / 1_000_000), "which outlasts 500 GB at 1 MB/s");
    assert_eq!(t.overall(MAX_FILE_SIZE), Duration::from_secs(30 * 24 * 60 * 60));
}

#[tokio::test]
async fn stalled_provider_is_dropped_with_a_clear_error() {
    let bob = Peer::build(
        None,
        None,
        Some(timeouts(
            Duration::from_secs(5),
            Duration::from_secs(1),
            Duration::from_secs(60),
        )),
    )
    .await;
    let alice = Peer::new().await;
    let (silent_ep, _router) = silent_provider().await;
    let fref = silent_file(&alice).await;
    let err = bob
        .files
        .fetch(
            &bob.endpoint,
            &[silent_ep.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no data for"), "{err}");
    assert!(!bob.downloads().exists() || fs::read_dir(bob.downloads()).unwrap().next().is_none());
    assert!(!is_pinned(&bob.files, fref.hash).await);
}

#[tokio::test]
async fn silent_provider_is_skipped_for_the_next_one() {
    let bob = Peer::build(
        None,
        None,
        Some(timeouts(
            Duration::from_secs(5),
            Duration::from_secs(1),
            Duration::from_secs(60),
        )),
    )
    .await;
    let alice = Peer::new().await;
    let (silent_ep, _router) = silent_provider().await;
    let fref = silent_file(&alice).await;
    let started = Instant::now();
    let out = bob
        .files
        .fetch(
            &bob.endpoint,
            &[silent_ep.addr(), alice.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(fs::read(out).unwrap().len(), 200_000);
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[tokio::test]
async fn overall_budget_aborts_and_leaves_nothing_pinned() {
    // Stall is long, so the overall budget is what fires first.
    let bob = Peer::build(
        None,
        None,
        Some(timeouts(
            Duration::from_secs(5),
            Duration::from_secs(60),
            Duration::from_secs(1),
        )),
    )
    .await;
    let alice = Peer::new().await;
    let (silent_ep, _router) = silent_provider().await;
    let fref = silent_file(&alice).await;
    let err = bob
        .files
        .fetch(
            &bob.endpoint,
            &[silent_ep.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("timed out after"), "{err}");
    assert!(!bob.downloads().exists() || fs::read_dir(bob.downloads()).unwrap().next().is_none());
    assert!(!is_pinned(&bob.files, fref.hash).await);
}

#[tokio::test]
async fn cancelled_fetch_leaves_no_partial_file() {
    let bob = Peer::build(
        None,
        None,
        Some(timeouts(
            Duration::from_secs(5),
            Duration::from_secs(60),
            Duration::from_secs(60),
        )),
    )
    .await;
    let alice = Peer::new().await;
    let (silent_ep, _router) = silent_provider().await;
    let fref = silent_file(&alice).await;
    let providers = [silent_ep.addr()];
    let downloads = bob.downloads();
    let attempt = bob
        .files
        .fetch(&bob.endpoint, &providers, &fref, &downloads, |_, _| {});
    // Give up on the fetch while it waits on the silent provider.
    let cancelled = tokio::time::timeout(Duration::from_millis(500), attempt).await;
    assert!(cancelled.is_err());
    assert!(!bob.downloads().exists() || fs::read_dir(bob.downloads()).unwrap().next().is_none());
    assert!(!is_pinned(&bob.files, fref.hash).await);
}

#[tokio::test]
async fn dead_provider_falls_through_to_a_live_one() {
    let alice = Peer::new().await;
    let bob = Peer::build(
        None,
        None,
        Some(timeouts(
            Duration::from_secs(1),
            Duration::from_secs(5),
            Duration::from_secs(60),
        )),
    )
    .await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "y.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(5000),
        })
        .await
        .unwrap();
    // Nothing listens on this port. The connect fails or times out before the live provider.
    let closed = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let dead = EndpointAddr::new(alice.endpoint.id()).with_ip_addr(closed);
    let out = bob
        .files
        .fetch(
            &bob.endpoint,
            &[dead, alice.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(fs::read(out).unwrap().len(), 5000);
}

#[tokio::test]
async fn gc_removes_unpinned_and_keeps_pinned() {
    let alice = Peer::build(None, Some(Duration::from_millis(100)), None).await;
    let a = alice
        .files
        .add(Input::Bytes {
            name: "a.txt".into(),
            mime: "text/plain".into(),
            data: b"keep me".to_vec(),
        })
        .await
        .unwrap();
    let b = alice
        .files
        .add(Input::Bytes {
            name: "b.txt".into(),
            mime: "text/plain".into(),
            data: b"drop me".to_vec(),
        })
        .await
        .unwrap();
    assert!(alice.files.unpin(b.hash).await.unwrap());
    assert!(
        wait_until_gone(&alice.files, b.hash).await,
        "unpinned blob should be collected"
    );
    assert!(
        alice.files.store().blobs().has(a.hash).await.unwrap(),
        "pinned blob must stay"
    );
}

/// Counts the partial-download holds that exist for `hash`.
async fn holds(files: &Files, hash: [u8; 32]) -> usize {
    use futures_lite::StreamExt;
    let needle = Hash::from_bytes(hash).to_hex();
    let mut tags = files
        .store()
        .tags()
        .list_prefix("dissent/files/partial/")
        .await
        .unwrap();
    let mut count = 0;
    while let Some(tag) = tags.next().await {
        let tag = tag.unwrap();
        if String::from_utf8_lossy(tag.name.as_ref()).contains(&needle) {
            count += 1;
        }
    }
    count
}

#[tokio::test]
async fn failed_fetch_holds_its_partial_until_expiry() {
    let dir = TestDir::new();
    let files = Files::open(dir.path().join("data"))
        .await
        .unwrap()
        .with_partial_ttl(Duration::from_millis(300))
        .with_timeouts(timeouts(
            Duration::from_secs(5),
            Duration::from_secs(1),
            Duration::from_secs(60),
        ));
    let endpoint = loopback_endpoint().await;
    let alice = Peer::new().await;
    let (silent_ep, _router) = silent_provider().await;
    let fref = silent_file(&alice).await;
    let downloads = dir.path().join("downloads");
    assert!(files
        .fetch(&endpoint, &[silent_ep.addr()], &fref, &downloads, |_, _| {})
        .await
        .is_err());
    assert_eq!(
        holds(&files, fref.hash).await,
        1,
        "failed fetch keeps a hold"
    );

    tokio::time::sleep(Duration::from_millis(400)).await;
    files.prune_partials().await.unwrap();
    assert_eq!(
        holds(&files, fref.hash).await,
        0,
        "expired hold is released"
    );
}

/// A provider serving one `Files` store on a fresh loopback endpoint. `sent` counts the payload
/// bytes the provider has finished sending, read from iroh-blobs' transfer events.
struct Provider {
    endpoint: Endpoint,
    /// Never read. It is held so the router, and the store under it, stay alive.
    #[allow(dead_code)]
    router: Router,
    sent: Arc<AtomicU64>,
}

async fn serve(files: &Files) -> Provider {
    let endpoint = loopback_endpoint().await;
    let sent = Arc::new(AtomicU64::new(0));
    let mask = EventMask {
        get: RequestMode::NotifyLog,
        ..EventMask::DEFAULT
    };
    let (events, mut messages) = EventSender::channel(64, mask);
    let counter = Arc::clone(&sent);
    tokio::spawn(async move {
        while let Some(message) = messages.recv().await {
            if let ProviderMessage::GetRequestReceivedNotify(request) = message {
                let mut updates = request.rx;
                let counter = Arc::clone(&counter);
                tokio::spawn(async move {
                    while let Ok(Some(update)) = updates.recv().await {
                        if let RequestUpdate::Completed(done) = update {
                            counter.fetch_add(done.stats.payload_bytes_sent, Ordering::SeqCst);
                        }
                    }
                });
            }
        }
    });
    let router = Router::builder(endpoint.clone())
        .accept(ALPN, BlobsProtocol::new(files.store(), Some(events)))
        .spawn();
    Provider {
        endpoint,
        router,
        sent,
    }
}

#[tokio::test]
async fn interrupted_fetch_resumes_from_its_partial_ciphertext() {
    // Garbage collection runs often here, so the partial hold is what keeps the bytes alive.
    let bob = Peer::build(
        None,
        Some(Duration::from_millis(100)),
        Some(timeouts(
            Duration::from_secs(5),
            Duration::from_secs(5),
            Duration::from_secs(120),
        )),
    )
    .await;
    let alice = Peer::new().await;
    let plain = sample(50 * MIB);
    let src = alice.dir.path().join("archive.bin");
    fs::write(&src, &plain).unwrap();
    let fref = alice
        .files
        .add(Input::Path {
            path: src,
            mime: "application/octet-stream".into(),
        })
        .await
        .unwrap();
    let hf = HashAndFormat::raw(Hash::from_bytes(fref.hash));
    let cipher = fref.cipher_size;

    // First attempt: carol serves a full copy, and her endpoint closes once half the ciphertext
    // has arrived. Closing an endpoint also shuts down its router and the store under it, so carol
    // is a throwaway provider. Alice, who keeps her store, serves the second attempt.
    let carol = Peer::new().await;
    carol
        .files
        .mirror(
            &carol.endpoint,
            &[alice.addr()],
            fref.hash,
            cipher,
            MirrorPolicy::default(),
            |_, _| {},
        )
        .await
        .unwrap();
    let (half_tx, half_rx) = tokio::sync::oneshot::channel::<()>();
    let mut half_tx = Some(half_tx);
    let carol_addr = [carol.addr()];
    let downloads = bob.downloads();
    let attempt = bob.files.fetch(
        &bob.endpoint,
        &carol_addr,
        &fref,
        &downloads,
        move |done, total| {
            if done > 0 && done < total {
                if let Some(tx) = half_tx.take() {
                    let _ = tx.send(());
                }
            }
        },
    );
    let carol_endpoint = carol.endpoint.clone();
    let drop_provider = async {
        let _ = half_rx.await;
        carol_endpoint.close().await;
    };
    let (outcome, ()) = tokio::join!(attempt, drop_provider);
    assert!(outcome.is_err(), "first attempt must fail: {outcome:?}");
    let held = bob
        .files
        .store()
        .remote()
        .local(hf)
        .await
        .unwrap()
        .local_bytes();
    assert!(held > 0 && held < cipher, "held {held} of {cipher} bytes");
    assert!(!bob.downloads().exists() || fs::read_dir(bob.downloads()).unwrap().next().is_none());

    // Second attempt: a new provider. Only the missing ranges should cross the wire.
    let second = serve(&alice.files).await;
    let out = bob
        .files
        .fetch(
            &bob.endpoint,
            &[second.endpoint.addr()],
            &fref,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(fs::read(&out).unwrap(), plain);
    // The provider records a transfer after the last byte leaves, so give that event a moment.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sent = second.sent.load(Ordering::SeqCst);
    assert!(
        sent < cipher,
        "second attempt sent {sent} of {cipher} bytes"
    );
    assert!(
        sent <= cipher - held + MIB as u64,
        "resume re-sent held bytes: sent {sent}, held {held}, total {cipher}"
    );
}

/// The process stops midway through a download, and a new one opens the same data folder. The second run keeps
/// the ciphertext the first one fetched, and only the rest crosses the wire.
#[tokio::test]
async fn a_download_resumes_after_the_process_restarts() {
    let root = TestDir::new();
    let data = root.path().join("bob");
    let downloads = root.path().join("downloads");
    let alice = Peer::new().await;
    let plain = sample(50 * MIB);
    let src = alice.dir.path().join("archive.bin");
    fs::write(&src, &plain).unwrap();
    let fref = alice
        .files
        .add(Input::Path {
            path: src,
            mime: "application/octet-stream".into(),
        })
        .await
        .unwrap();
    let hf = HashAndFormat::raw(Hash::from_bytes(fref.hash));
    let cipher = fref.cipher_size;

    // First run: the transfer is cut off once half the ciphertext has arrived, the way a closed process
    // would cut it. The endpoint and the store go down with it, and nothing reports a failure.
    let first = Files::open(&data).await.unwrap();
    let endpoint = loopback_endpoint().await;
    let (half_tx, half_rx) = tokio::sync::oneshot::channel::<()>();
    let mut half_tx = Some(half_tx);
    let from = [alice.addr()];
    let stopped = tokio::select! {
        _ = first.fetch(&endpoint, &from, &fref, &downloads, move |done, total| {
            if done >= total / 2 {
                if let Some(tx) = half_tx.take() {
                    let _ = tx.send(());
                }
            }
        }) => false,
        _ = half_rx => true,
    };
    assert!(stopped, "the first run must be cut off before it finishes");
    endpoint.close().await;
    first.shutdown().await.unwrap();
    drop(first);

    // Second run: the same data folder. The bytes the first run fetched are still there.
    let second = Files::open(&data).await.unwrap();
    let held = second.store().remote().local(hf).await.unwrap().local_bytes();
    assert!(held > 0 && held < cipher, "held {held} of {cipher} bytes after the restart");

    let bob_endpoint = loopback_endpoint().await;
    let provider = serve(&alice.files).await;
    let out = second
        .fetch(&bob_endpoint, &[provider.endpoint.addr()], &fref, &downloads, |_, _| {})
        .await
        .unwrap();
    assert_eq!(fs::read(&out).unwrap(), plain);
    // The provider records a transfer after the last byte leaves, so give that event a moment.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sent = provider.sent.load(Ordering::SeqCst);
    assert!(
        sent <= cipher - held + MIB as u64,
        "the restart re-sent bytes it already had: sent {sent}, held {held}, total {cipher}"
    );
    assert!(
        sent + held + MIB as u64 >= cipher,
        "the rest of the file crossed the wire: sent {sent}, held {held}, total {cipher}"
    );
}

#[tokio::test]
async fn disk_checks_refuse_before_any_work() {
    let dir = TestDir::new();
    let tight = Files::open(dir.path().join("data"))
        .await
        .unwrap()
        .with_free_space(|_: &Path| Ok(1024));
    let err = tight
        .add(Input::Bytes {
            name: "a.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(MIB),
        })
        .await
        .unwrap_err();
    match err {
        FilesError::DiskFull { needed, available } => {
            assert_eq!(needed, cipher_len(MIB as u64) + DISK_MARGIN);
            assert_eq!(available, 1024);
        }
        other => panic!("expected DiskFull, got {other:?}"),
    }

    // Fetch needs the ciphertext and the plaintext. This probe has room for the first only.
    let alice = Peer::new().await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "b.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(3 * MIB),
        })
        .await
        .unwrap();
    let needed = fref.cipher_size + fref.size + DISK_MARGIN;
    let bob_dir = TestDir::new();
    let short = Files::open(bob_dir.path().join("data"))
        .await
        .unwrap()
        .with_free_space(move |_: &Path| Ok(needed - 1));
    let endpoint = loopback_endpoint().await;
    let downloads = bob_dir.path().join("downloads");
    let err = short
        .fetch(&endpoint, &[alice.addr()], &fref, &downloads, |_, _| {})
        .await
        .unwrap_err();
    assert!(
        matches!(err, FilesError::DiskFull { needed: n, available } if n == needed && available == needed - 1),
        "{err:?}"
    );
    assert!(
        !downloads.exists(),
        "nothing is written before the check passes"
    );
}

fn staged(data: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(data.join("tmp")).unwrap().map(|e| e.unwrap().path()).collect()
}

/// Decrypting a download copies its ciphertext to the staging folder first. The copy never outlives the work.
#[tokio::test]
async fn the_ciphertext_copy_is_removed_however_the_decrypt_ends() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let alice = Peer::new().await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "c.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(8 * MIB),
        })
        .await
        .unwrap();
    let endpoint = loopback_endpoint().await;

    // A disk that fills up during the download: the second check is the decrypt's.
    let dir = TestDir::new();
    let data = dir.path().join("data");
    let downloads = dir.path().join("downloads");
    let checks = AtomicUsize::new(0);
    let files = Files::open(&data).await.unwrap().with_free_space(move |_: &Path| {
        Ok(if checks.fetch_add(1, Ordering::SeqCst) == 0 { u64::MAX } else { 1024 })
    });
    let err = files.fetch(&endpoint, &[alice.addr()], &fref, &downloads, |_, _| {}).await.unwrap_err();
    assert!(matches!(err, FilesError::DiskFull { .. }), "{err:?}");
    assert!(staged(&data).is_empty(), "nothing is left in the staging folder");
    assert!(!downloads.exists() || fs::read_dir(&downloads).unwrap().next().is_none(), "no partial file is placed");

    // A decrypt that fails.
    let dir = TestDir::new();
    let data = dir.path().join("data");
    let downloads = dir.path().join("downloads");
    let files = Files::open(&data).await.unwrap();
    let mut wrong = fref.clone();
    wrong.key = [7; 32];
    let err = files.fetch(&endpoint, &[alice.addr()], &wrong, &downloads, |_, _| {}).await.unwrap_err();
    assert!(matches!(err, FilesError::Decrypt), "{err:?}");
    assert!(staged(&data).is_empty(), "nothing is left after a failed decrypt");
    assert!(!downloads.exists() || fs::read_dir(&downloads).unwrap().next().is_none(), "no bad file is placed");

    // A decrypt that is cancelled. The blob is whole by now, so the fetch goes straight to it.
    let cancelled = tokio::time::timeout(
        Duration::from_millis(1),
        files.fetch(&endpoint, &[alice.addr()], &fref, &downloads, |_, _| {}),
    )
    .await;
    assert!(cancelled.is_err() || cancelled.is_ok_and(|r| r.is_ok()));
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !staged(&data).is_empty() {
        assert!(std::time::Instant::now() < until, "a cancelled decrypt left {:?}", staged(&data));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // A decrypt that succeeds.
    let out = files.fetch(&endpoint, &[alice.addr()], &fref, &downloads, |_, _| {}).await.unwrap();
    assert_eq!(fs::read(out).unwrap(), sample(8 * MIB));
    // The cancelled decrypt's blocking task may still be finishing (it can start its copy after the wait above saw
    // an empty folder), so give it the same time to clean up.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !staged(&data).is_empty() {
        assert!(std::time::Instant::now() < until, "nothing is left after a good decrypt: {:?}", staged(&data));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // A crash left a copy: the next start clears it.
    let dir = TestDir::new();
    let data = dir.path().join("data");
    fs::create_dir_all(data.join("tmp")).unwrap();
    fs::write(data.join("tmp").join("left-by-a-crash.part"), b"ciphertext").unwrap();
    let _files = Files::open(&data).await.unwrap();
    assert!(staged(&data).is_empty(), "a start clears the staging folder");
}

#[tokio::test]
async fn mirror_policy_refuses_before_moving_bytes() {
    let alice = Peer::new().await;
    let seeder = Peer::new().await;
    let fref = alice
        .files
        .add(Input::Bytes {
            name: "c.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(3 * MIB),
        })
        .await
        .unwrap();

    let per_file = MirrorPolicy {
        max_file_size: MIB as u64,
        max_total: 50 * 1024 * MIB as u64,
    };
    let err = seeder
        .files
        .mirror(
            &seeder.endpoint,
            &[alice.addr()],
            fref.hash,
            fref.cipher_size,
            per_file,
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::PolicyRefused(_)), "{err:?}");

    let total = MirrorPolicy {
        max_file_size: 2 * 1024 * MIB as u64,
        max_total: MIB as u64,
    };
    let err = seeder
        .files
        .mirror(
            &seeder.endpoint,
            &[alice.addr()],
            fref.hash,
            fref.cipher_size,
            total,
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::PolicyRefused(_)), "{err:?}");
    assert!(!seeder.files.store().blobs().has(fref.hash).await.unwrap());
}

#[tokio::test]
async fn bytes_input_is_capped_and_points_at_path() {
    let alice = Peer::new().await;
    let err = alice
        .files
        .add(Input::Bytes {
            name: "big.bin".into(),
            mime: "application/octet-stream".into(),
            data: vec![0u8; MAX_BYTES_INPUT as usize + 1],
        })
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::BytesTooLarge { .. }), "{err:?}");
    assert!(err.to_string().contains("Input::Path"), "{err}");
}

#[test]
fn size_limit_is_clamped_to_the_hard_cap() {
    assert_eq!(MAX_FILE_SIZE, 1 << 40, "the format's ceiling: 2^24 chunks of 64 KiB");
    let dir = TestDir::new();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let files = Files::open(dir.path().join("data")).await.unwrap();
        assert_eq!(files.size_limit(), MAX_FILE_SIZE);
        let files = files.with_size_limit(u64::MAX);
        assert_eq!(files.size_limit(), MAX_FILE_SIZE);
        let files = files.with_size_limit(MIB as u64);
        assert_eq!(files.size_limit(), MIB as u64);
        let files = files.with_size_limit(MAX_FILE_SIZE + 1);
        assert_eq!(files.size_limit(), MAX_FILE_SIZE);
    });
}

#[test]
fn over_cap_error_message() {
    let err = FilesError::TooLarge { size: 1, limit: 1 };
    assert_eq!(err.to_string(), "This file is larger than the limit of 1 bytes.");
    let err = FilesError::TooLarge { size: 1, limit: 10 << 30 };
    assert_eq!(err.to_string(), "This file is larger than the limit of 10 GB.");
}

#[tokio::test]
async fn add_refuses_over_cap_and_fetch_refuses_over_cap_reference() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    // Over a configured limit on add, refused from the file's metadata alone. (A file past the format's 1 TiB ceiling
    // cannot be made here: Windows reserves the space for a file's length.)
    let limited_dir = TestDir::new();
    let limited = Files::open(limited_dir.path().join("data")).await.unwrap().with_size_limit(MIB as u64);
    let sparse = alice.dir.path().join("huge.bin");
    fs::File::create(&sparse)
        .unwrap()
        .set_len(MIB as u64 + 1)
        .unwrap();
    let err = limited
        .add(Input::Path {
            path: sparse,
            mime: "application/octet-stream".into(),
        })
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::TooLarge { .. }), "{err:?}");

    // A reference claiming an over-cap size is refused before any download, with no providers.
    let size = MAX_FILE_SIZE + 1;
    let fref = FileRef {
        hash: [3; 32],
        size,
        cipher_size: cipher_len(size),
        name: "huge.bin".into(),
        mime: "application/octet-stream".into(),
        key: [0; 32],
        nonce_prefix: [0; 8],
    };
    let err = bob
        .files
        .fetch(&bob.endpoint, &[], &fref, &bob.downloads(), |_, _| {})
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::TooLarge { .. }), "{err:?}");
    assert_eq!(err.to_string(), "This file is larger than the limit of 1 TB.");

    // A reference whose ciphertext size is inflated past the cap is also refused.
    let mut inflated = fref.clone();
    inflated.size = MAX_FILE_SIZE;
    inflated.cipher_size = cipher_len(MAX_FILE_SIZE) + 16;
    let err = bob
        .files
        .fetch(&bob.endpoint, &[], &inflated, &bob.downloads(), |_, _| {})
        .await
        .unwrap_err();
    assert!(
        matches!(err, FilesError::TooLarge { .. } | FilesError::BadRef(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn peer_sending_more_than_declared_is_aborted() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let real = alice
        .files
        .add(Input::Bytes {
            name: "big.bin".into(),
            mime: "application/octet-stream".into(),
            data: sample(3 * MIB),
        })
        .await
        .unwrap();
    // The reference lies about the size, so the honest 3 MiB blob exceeds the declared bytes.
    let mut lying = real.clone();
    lying.size = 1000;
    lying.cipher_size = cipher_len(1000);
    let err = bob
        .files
        .fetch(
            &bob.endpoint,
            &[alice.addr()],
            &lying,
            &bob.downloads(),
            |_, _| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FilesError::Fetch(_)), "{err:?}");
    assert!(!bob.downloads().exists() || fs::read_dir(bob.downloads()).unwrap().next().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_providers_each_deliver_part_of_the_file() {
    // Carol holds a full copy and drops off at the first report of bytes reaching bob. Alice finishes the file.
    // Both deliver bytes, the counts add up to the ciphertext, and the pieces add up too. The download reads no more
    // until its progress callback returns, so the callback waits there until carol is gone: over loopback she could
    // otherwise send the whole file while her endpoint closes.
    let bob = Peer::build(
        None,
        Some(Duration::from_millis(100)),
        Some(timeouts(
            Duration::from_secs(5),
            Duration::from_secs(5),
            Duration::from_secs(120),
        )),
    )
    .await;
    let alice = Peer::new().await;
    let plain = sample(32 * MIB);
    let src = alice.dir.path().join("split.bin");
    fs::write(&src, &plain).unwrap();
    let fref = alice
        .files
        .add(Input::Path {
            path: src,
            mime: "application/octet-stream".into(),
        })
        .await
        .unwrap();
    let cipher = fref.cipher_size;
    let carol = Peer::new().await;
    carol
        .files
        .mirror(
            &carol.endpoint,
            &[alice.addr()],
            fref.hash,
            cipher,
            MirrorPolicy::default(),
            |_, _| {},
        )
        .await
        .unwrap();

    let (half_tx, half_rx) = tokio::sync::oneshot::channel::<()>();
    let mut half_tx = Some(half_tx);
    let (gone_tx, gone_rx) = std::sync::mpsc::channel::<()>();
    let mut last: Vec<dissent_files::SourceCount> = Vec::new();
    let providers = [carol.addr(), alice.addr()];
    let downloads = bob.downloads();
    let attempt = bob.files.fetch_tallied(
        &bob.endpoint,
        &providers,
        &fref,
        &downloads,
        move |done, total| {
            if done > 0 && done < total {
                if let Some(tx) = half_tx.take() {
                    let _ = tx.send(());
                    let _ = gone_rx.recv_timeout(Duration::from_secs(10));
                }
            }
        },
        |counts| last = counts.to_vec(),
    );
    let carol_endpoint = carol.endpoint.clone();
    // Its own task: the download's task waits in the callback until carol is closed.
    let drop_carol = tokio::spawn(async move {
        let _ = half_rx.await;
        carol_endpoint.close().await;
        let _ = gone_tx.send(());
    });
    let outcome = attempt.await;
    drop_carol.await.unwrap();
    let out = outcome.expect("the second provider finishes the file");
    assert_eq!(fs::read(out).unwrap(), plain);

    assert_eq!(last.len(), 2);
    assert!(last[0].bytes > 0, "carol delivered bytes before she dropped: {last:?}");
    assert!(last[1].bytes > 0, "alice delivered the rest: {last:?}");
    let bytes: u64 = last.iter().map(|c| c.bytes).sum();
    // A chunk in flight when carol dropped is counted for her and fetched again from alice, so the sum can pass
    // the ciphertext size by what was in flight.
    assert!(bytes >= cipher, "the counts sum to {bytes}, the ciphertext is {cipher}");
    let pieces: u64 = last.iter().map(|c| c.pieces).sum();
    assert_eq!(pieces, dissent_files::pieces_of(cipher));
}

/// A provider whose blob server refuses the first `refuse` GET requests, then serves. `ConnectMode::Intercept`
/// sees the connecting endpoint, as a member check would.
async fn gated_provider(refuse: u64) -> (Files, Endpoint, Router, TestDir, Arc<AtomicU64>) {
    use dissent_files::gate::{AbortReason, ConnectMode};
    let dir = TestDir::new();
    let files = Files::open(&dir.path().join("data")).await.unwrap();
    let mask = EventMask {
        connected: ConnectMode::Intercept,
        get: RequestMode::Intercept,
        ..EventMask::DEFAULT
    };
    let (events, mut rx) = EventSender::channel(16, mask);
    let refused = Arc::new(AtomicU64::new(0));
    let count = refused.clone();
    tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            match msg {
                ProviderMessage::ClientConnected(msg) => {
                    let ok = msg.endpoint_id.is_some();
                    msg.tx.send(if ok { Ok(()) } else { Err(AbortReason::Permission) }).await.ok();
                }
                ProviderMessage::GetRequestReceived(msg) => {
                    let n = count.fetch_add(1, Ordering::SeqCst);
                    let res = if n < refuse { Err(AbortReason::Permission) } else { Ok(()) };
                    msg.tx.send(res).await.ok();
                }
                _ => {}
            }
        }
    });
    let endpoint = loopback_endpoint().await;
    let router = Router::builder(endpoint.clone())
        .accept(ALPN, files.protocol_handler_with(events))
        .spawn();
    (files, endpoint, router, dir, refused)
}

#[tokio::test]
async fn a_provider_that_refuses_gives_a_refusal_not_a_fault() {
    let (alice, alice_ep, _router, _dir, _) = gated_provider(u64::MAX).await;
    let bob = Peer::new().await;
    let fref = alice.add(Input::Bytes { name: "a.txt".into(), mime: "text/plain".into(), data: sample(1000) }).await.unwrap();
    let err = bob.files.fetch(&bob.endpoint, &[alice_ep.addr()], &fref, &bob.downloads(), |_, _| {}).await.unwrap_err();
    assert!(matches!(err, FilesError::Refused(_)), "{err:?}");
}

#[tokio::test]
async fn a_provider_that_refuses_once_is_asked_again_and_serves() {
    let (alice, alice_ep, _router, _dir, refused) = gated_provider(1).await;
    let bob = Peer::new().await;
    let plain = sample(3000);
    let fref = alice.add(Input::Bytes { name: "a.txt".into(), mime: "text/plain".into(), data: plain.clone() }).await.unwrap();
    let out = bob.files.fetch(&bob.endpoint, &[alice_ep.addr()], &fref, &bob.downloads(), |_, _| {}).await.unwrap();
    assert_eq!(fs::read(out).unwrap(), plain);
    assert_eq!(refused.load(Ordering::SeqCst), 2, "one refusal, then the second ask was served");
}

#[tokio::test]
async fn the_same_file_under_a_derived_key_makes_the_same_blob_on_two_peers() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let plain = sample(300 * 1024 + 17);
    let (fp, len) = dissent_files::tracker::fingerprint_reader(&mut plain.as_slice(), |_| true).unwrap();
    assert_eq!(len, plain.len() as u64);
    let key = dissent_files::tracker::content_key(&[5; 32], &fp);
    let a = alice
        .files
        .add_with_key(Input::Bytes { name: "build.zip".into(), mime: "application/zip".into(), data: plain.clone() }, key.clone(), fp)
        .await
        .unwrap();
    let b = bob
        .files
        .add_with_key(Input::Bytes { name: "other-name.zip".into(), mime: "application/zip".into(), data: plain.clone() }, key, fp)
        .await
        .unwrap();
    assert_eq!(a.hash, b.hash, "one blob, so one swarm");
    // A different generation's key gives another blob.
    let c = bob
        .files
        .add_with_key(
            Input::Bytes { name: "build.zip".into(), mime: "application/zip".into(), data: plain.clone() },
            dissent_files::tracker::content_key(&[6; 32], &fp),
            fp,
        )
        .await
        .unwrap();
    assert_ne!(a.hash, c.hash);
    // Bob downloads alice's copy and it decrypts.
    let out = bob.files.fetch(&bob.endpoint, &[alice.addr()], &a, &bob.downloads(), |_, _| {}).await.unwrap();
    assert_eq!(fs::read(&out).unwrap(), plain);
}

#[tokio::test]
async fn a_file_that_does_not_match_its_fingerprint_is_not_stored() {
    let alice = Peer::new().await;
    let plain = sample(200 * 1024);
    let fp = blake3_of(b"something else");
    let key = dissent_files::tracker::content_key(&[5; 32], &fp);
    let err = tokio::time::timeout(
        Duration::from_secs(20),
        alice.files.add_with_key(Input::Bytes { name: "a.bin".into(), mime: "application/octet-stream".into(), data: plain }, key, fp),
    )
    .await
    .expect("add returns")
    .unwrap_err();
    assert!(matches!(err, dissent_files::FilesError::Changed), "{err}");
    let pinned = tokio::time::timeout(Duration::from_secs(20), alice.files.pinned_stats()).await.expect("stats return");
    assert_eq!(pinned.unwrap().0, 0, "nothing was kept");
}

#[tokio::test]
async fn a_swarm_download_takes_slices_from_every_provider_and_skips_one_without_the_file() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let carol = Peer::new().await;
    let dan = Peer::new().await;
    let plain = sample(13 * MIB + 5);
    let fp = blake3_of(&plain);
    let key = dissent_files::tracker::content_key(&[3; 32], &fp);
    let input = || Input::Bytes { name: "big.bin".into(), mime: "application/octet-stream".into(), data: plain.clone() };
    let a = alice.files.add_with_key(input(), key.clone(), fp).await.unwrap();
    let b = bob.files.add_with_key(input(), key.clone(), fp).await.unwrap();
    assert_eq!(a.hash, b.hash);

    // The provider in the middle has nothing; its slices go to the others.
    let mut last = Vec::new();
    let done = dan
        .files
        .fetch_swarm(&dan.endpoint, &[alice.addr(), carol.addr(), bob.addr()], &a, &dan.downloads(), |_, _| {}, |counts| {
            last = counts.to_vec();
        })
        .await
        .unwrap();
    assert_eq!(fs::read(&done.path).unwrap(), plain);
    assert_eq!(done.failed, vec![1], "carol has no copy");
    assert!(last[0].bytes > 0 && last[2].bytes > 0, "both holders delivered: {last:?}");
    assert_eq!(last[0].bytes + last[2].bytes, a.cipher_size);

    // Pieces: alice holds them all, carol none.
    let full = dan.files.piece_map(&dan.endpoint, alice.addr(), a.hash, a.cipher_size).await.unwrap();
    assert_eq!(full, vec![(0, dissent_files::pieces_of(a.cipher_size))], "every piece, as one run");
    let none = dan.files.piece_map(&dan.endpoint, carol.addr(), a.hash, a.cipher_size).await;
    assert!(none.map(|m| m.is_empty()).unwrap_or(true));
}

/// A provider that counts the GET requests it serves at the same time, and the most at once.
async fn serve_counting_overlap(files: &Files) -> (Endpoint, Router, Arc<AtomicU64>) {
    let endpoint = loopback_endpoint().await;
    let most = Arc::new(AtomicU64::new(0));
    let now = Arc::new(AtomicU64::new(0));
    let mask = EventMask { get: RequestMode::NotifyLog, ..EventMask::DEFAULT };
    let (events, mut messages) = EventSender::channel(64, mask);
    let most_seen = Arc::clone(&most);
    tokio::spawn(async move {
        while let Some(message) = messages.recv().await {
            if let ProviderMessage::GetRequestReceivedNotify(request) = message {
                let running = now.fetch_add(1, Ordering::SeqCst) + 1;
                most_seen.fetch_max(running, Ordering::SeqCst);
                let now = Arc::clone(&now);
                let mut updates = request.rx;
                tokio::spawn(async move {
                    while let Ok(Some(_)) = updates.recv().await {}
                    now.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }
    });
    let router = Router::builder(endpoint.clone()).accept(ALPN, BlobsProtocol::new(files.store(), Some(events))).spawn();
    (endpoint, router, most)
}

#[tokio::test]
async fn a_lone_provider_is_asked_for_several_slices_at_once() {
    // Over a relay one request runs at a few MB/s whatever the link, so a lone provider gets more than one request at
    // a time. The cap slows the download so the requests overlap on loopback.
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let plain = sample(40 * MIB);
    let fref = alice.files.add(Input::Bytes { name: "lanes.bin".into(), mime: "application/octet-stream".into(), data: plain.clone() }).await.unwrap();
    let (endpoint, _router, most) = serve_counting_overlap(&alice.files).await;
    bob.files.set_download_cap(Some(40 * MIB as u64));
    let done = bob
        .files
        .fetch_swarm(&bob.endpoint, &[endpoint.addr()], &fref, &bob.downloads(), |_, _| {}, |_| {})
        .await
        .unwrap();
    assert_eq!(fs::read(&done.path).unwrap(), plain);
    assert!(done.failed.is_empty());
    let most = most.load(Ordering::SeqCst);
    assert!((2..=dissent_files::MAX_LANES as u64).contains(&most), "{most} requests ran at once");
}

#[tokio::test]
async fn a_linked_file_is_served_from_disk_without_a_copy() {
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let dan = Peer::new().await;
    let plain = sample(6 * MIB + 77);
    let src = alice.dir.path().join("release.msi");
    fs::write(&src, &plain).unwrap();
    let fp = blake3_of(&plain);
    let key = dissent_files::tracker::content_key(&[9; 32], &fp);
    let linked = alice.files.link_file(&src, "application/x-msi", key.clone(), fp).await.unwrap();
    assert_eq!(alice.files.pinned_stats().await.unwrap().0, 0, "nothing was copied into the store");
    assert!(alice.files.is_linked(linked.hash));
    // The same bytes added to a store make the same blob.
    let stored = bob
        .files
        .add_with_key(Input::Bytes { name: "release.msi".into(), mime: "application/x-msi".into(), data: plain.clone() }, key.clone(), fp)
        .await
        .unwrap();
    assert_eq!(stored.hash, linked.hash);

    // Dan downloads from the linked copy and the stored copy together.
    let done = dan
        .files
        .fetch_swarm(&dan.endpoint, &[alice.addr(), bob.addr()], &linked, &dan.downloads(), |_, _| {}, |_| {})
        .await
        .unwrap();
    assert_eq!(fs::read(&done.path).unwrap(), plain);
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    let map = dan.files.piece_map(&dan.endpoint, alice.addr(), linked.hash, linked.cipher_size).await.unwrap();
    assert_eq!(map, vec![(0, dissent_files::pieces_of(linked.cipher_size))], "a linked file is all there");

    // A wrong fingerprint is refused, and unlinking stops serving.
    assert!(matches!(
        alice.files.link_file(&src, "application/x-msi", key, blake3_of(b"other")).await,
        Err(dissent_files::FilesError::Changed)
    ));
    alice.files.unlink(linked.hash);
    assert!(!alice.files.is_linked(linked.hash));
}

#[tokio::test]
async fn progress_is_paced_so_a_slow_reader_does_not_slow_the_download() {
    // iroh-blobs waits for each progress item to be read before it reads on, so a report per 16 KiB chunk made a
    // caller that takes a lock per report (the engine takes two) the pace of the download. Reports now come at most
    // every 100 ms, plus the last.
    let alice = Peer::new().await;
    let bob = Peer::new().await;
    let plain = sample(16 * MIB);
    let fref = alice
        .files
        .add(Input::Bytes { name: "paced.bin".into(), mime: "application/octet-stream".into(), data: plain.clone() })
        .await
        .unwrap();
    let mut reports = 0u32;
    let mut last = (0, 0);
    let from = Instant::now();
    let out = bob
        .files
        .fetch(&bob.endpoint, &[alice.addr()], &fref, &bob.downloads(), |done, total| {
            reports += 1;
            last = (done, total);
            // A reader that holds a contended lock for a while on every report.
            std::thread::sleep(Duration::from_millis(2));
        })
        .await
        .unwrap();
    let took = from.elapsed();
    assert_eq!(fs::read(&out).unwrap(), plain);
    assert_eq!(last, (fref.cipher_size, fref.cipher_size));
    // 16 MiB is about a thousand chunks: one report each would be over two seconds of sleeping alone.
    let most = took.as_millis() / 100 + 4;
    assert!(u128::from(reports) <= most, "{reports} reports in {took:?}, at most {most}");
}
