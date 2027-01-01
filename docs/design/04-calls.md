# Design 04: voice and video calls (spike)

Status: **spike**. The crate `crates/dissent-media` proves the media path on loopback. Nothing in the app calls it yet.

Scope: phase 4 of the architecture spec. This note covers 1:1 calls first, then the mesh and peer-SFU tiers that build on the same pieces.

## What the spike proves

1. Two peers complete a WebRTC offer and answer, ICE and DTLS, using only bytes handed to and from the caller.
2. Every audio frame is encrypted with SFrame (RFC 9605) before str0m packetizes it.
3. A peer with the wrong media key receives packets but cannot decrypt any frame.

Audio is synthetic. Each frame is 160 bytes, one per 20 ms, with no Opus codec and no audio device yet.

## How a 1:1 call is set up

The media crate never touches the network for signalling. It returns a `Signal` value, and the app sends its bytes over whatever channel it has.

1. The caller calls `Call::start_offer`. This binds a UDP socket, adds a host candidate, and returns `Signal::Offer`.
2. The caller sends the offer bytes to the callee.
3. The callee calls `Call::accept` with the offer. This returns `Signal::Answer`.
4. The callee sends the answer bytes back.
5. The caller calls `Call::apply` with the answer. ICE and DTLS then complete on their own.

Host candidates ride inside the offer and answer, so the spike never sends trickled candidates.

## Who can call you

Settings › Contacts & privacy › "Who can call you": **Everyone** (the default, as before), **Friends only** (contacts) or **No one**. It covers DM calls and group calls that ring this device. Joining a server voice channel is not calling someone, so it is not covered, and the setting's hint says so. Code: `crates/dissent-core/src/call_privacy.rs`.

- **Stored per device**, sealed like every store file (`call_privacy.bin`), as the DM policy is. Nothing syncs settings across a person's devices yet, so each device enforces its own: a call rings the devices that allow it.
- **Enforced by the engine of the device being called**, in `on_join`, for a new incoming call only, before anything is kept: no ringing state, no `IncomingCall` or `CallMissed` event, no sound or notification, no room, no media key (the DM call's key in the join is dropped), and not even the caller's address. It holds whether or not the window is open. A call already in progress is not cut off by changing the setting.
- **The caller sees an unanswered call.** The refused device answers the join with `Ringing`, as a ringing device does, and sends `Decline` after the ring timeout, as a device whose user did not pick up does. If the caller gives up first, its `Leave` ends the wait, as it ends a ring. A device already ringing for another call answers "busy" the same way it would. The caller's own timer ends its side at the same time either way. No other message goes to the caller, so neither timing, error text nor a missing step tells it apart. A DM caller the DM policy keeps out, a blocked one included, is now answered the same way instead of with an immediate refusal, so the caller cannot tell which turned it away.
- **A missed entry.** A call this setting turned away leaves a quiet line in its conversation ("Missed call from X: not in your friends", or "...: you are not taking calls" under No one), kept on this device in `call_notes.bin` (the newest 500). The engine announces it with `DmChanged` or `ConversationChanged`, which redraw without alerting. A blocked caller, or one the DM policy keeps out, leaves nothing.
- **Older clients** need no change: the refusal uses only `Ringing` and `Decline`, which every released client already handles.

Tests: `call_privacy::tests` (the decision for each setting against a contact, a stranger, a blocked caller and one the DM policy keeps out); `tests/it/call_privacy.rs`, through fwtest:
- a non-friend's DM call never rings and leaves the entry
- each setting against a contact and a blocked caller
- a group call rings only whom the settings let
- a refused call looks to the caller like an unanswered one: the same call events in order, the same look while ringing, an end within 1.5 s of the unanswered call's

The UI driver checks the setting (CP1-CP3) and the entry (CP4).

## Transports

A call moves datagrams through a `PacketTransport`. The call logic does not depend on which one it gets.

- `UdpTransport` is a plain UDP socket. It serves loopback tests and direct IP paths.
- `LinkTransport` carries the datagrams as QUIC datagrams on an iroh connection, under the ALPN `dissent/media/0`. This is the path for calls across NAT. A test runs a full call between two `dissent-net` nodes over it, with relays disabled and a direct path.

iroh does the NAT work. It hole-punches a direct path when it can, and falls back to a relay when it cannot. A relay forwards only encrypted QUIC datagrams and cannot read media. Calls over iroh need no STUN or TURN servers.

str0m still needs candidates, so each side advertises one synthetic host candidate. The caller uses `10.255.0.1:1` and the callee uses `10.255.0.2:1`. The transport reports every received datagram as coming from the peer's synthetic address, and sends every outgoing datagram over the iroh connection. The addresses are never routed.

We use full ICE with that single candidate pair, not ICE-lite. ICE-lite suits a server with a public address that answers checks and runs none of its own. Both peers here are full agents, and the transport already offers exactly one path, so the checks succeed on the first try.

**Transport.** The spike does not choose a transport. The two candidates in the spec are:

- The existing direct device connection that DMs use. This is addressed to one peer and already end to end encrypted between devices. It is the likely choice for 1:1 calls.
- Community gossip, as the spec's media row says. It fits group calls better.

Signalling is small and happens once per call, so either works. The choice is for the app layer, not the media crate.

## Where the keys come from

Each call uses one 32-byte secret, the `MediaKey`. The media crate does not create it.

In Dissent the secret comes from the MLS exporter of the group that the call belongs to. A 1:1 call between two people uses a two-member MLS group, such as the DM group. Both peers export the same secret for the call.

Per-sender keys come from that secret. RFC 9605 section 5.2 defines the derivation, and the `sframe` crate implements it:

- The export label is fixed by RFC 9605 as `SFrame 1.0 Base Key`. The spec's earlier sketch used `dissent/sframe`. The RFC label wins, because the derivation requires it.
- The SFrame key ID is built from the sender's MLS member index. Every sender in the call therefore has its own key, and the receiver learns the sender from the authenticated header.
- The spike uses MLS epoch 0 and gives the member index 24 bits, so sender IDs run up to 16,777,215.

The MLS epoch belongs in the key ID. When the group changes, the epoch changes, and old frames stop decrypting. The call rekeys when the group epoch changes (`dissent-core/src/calls.rs`), so a member removed from the group loses the call key.

## Frame path

Sender side, for each frame:

1. SFrame encrypts the plaintext with the sender's key. The output is the SFrame header followed by the ciphertext and tag.
2. str0m writes those bytes as the RTP payload on the audio track, using the Opus payload type.
3. DTLS-SRTP protects the RTP packet on its hop to the peer.

Receiver side: SRTP and DTLS are removed by str0m, then SFrame decrypts the payload. A frame that fails decryption is counted and dropped, and never reaches the app.

## Frame stamp: sequence number and timestamp

Every frame's encrypted plaintext starts with a 9-byte stamp:

- **Sequence number** (u32): the sender's frame count, from 0. It keeps counting across a rekey and across a forwarder failover, so a jitter buffer sees consecutive numbers.
- **Timestamp** (u32): the sender's sample clock at 48 kHz. Frames sent without an explicit timestamp use 960 samples per sequence number, which is 20 ms.
- **Audio level** (u8): the RFC 6464 level, also in the clear as the first byte of the wire frame. The stamp copy is authenticated, and it is what a receiver reports.

The stamp is inside SFrame encryption, so a forwarder cannot change it, and a forged stamp fails the tag. Forwarders pass the bytes on unchanged, so failover needs no re-stamping. A frame recovered by redundancy carries its own stamp.

The cost is 9 bytes per frame, about 3.6 kbps at 50 frames a second, before SFrame's own header and tag.

API:

- Send: `send_audio_frame(frame)` derives the timestamp. `send_audio_frame_at(frame, timestamp)` takes the sender's clock. Participants take the level as well.
- Receive: `next_received_frame()` returns `ReceivedFrame { sender, seq, timestamp, audio_level, payload }`. The older `next_frame()` returns `(sender, payload)` and is a thin wrapper, kept for one release.

## What a forwarder sees

A forwarder is any peer that relays media for others, such as a peer-SFU. In the spec this is a member with good upload.

A forwarder terminates DTLS-SRTP with each peer, so it sees RTP headers in the clear. It sees:

- RTP sequence numbers, timestamps, and SSRCs, which identify streams.
- Packet sizes and timing, which show who is talking and roughly how loud.
- The SFrame header: the key ID, which names the sender's MLS member index, and the frame counter.

A forwarder does not see the MLS secret or any SFrame key. It cannot decrypt a single frame. The forwarder can route by sender and forward encrypted frames unchanged. This is the point of SFrame: SRTP protects each hop, and SFrame protects the content end to end.

Each frame also carries its audio level, one unencrypted byte of SFrame metadata. The forwarder reads it to choose speakers, and it is authenticated, so a forwarder cannot change it. The leak is described under Peer-SFU below.

## Mesh (implemented)

**Mesh (2 to about 6 video, about 15 audio).** `Mesh` holds one call per remote peer. All of them share the call's media key, and each peer's frames carry that peer's MLS member index. The implementation is in `crates/dissent-media/src/mesh.rs`.

- **Who offers.** The lower peer id offers and the higher peer id accepts. Each pair therefore has exactly one offer, so there is no glare.
- **Encrypt once.** A frame is SFrame-encrypted once, and the same bytes go to every peer. The sender pays one encryption per frame. Upload still grows with N-1 copies, which is the mesh cost the spec accepts.
- **Failed peers.** A peer whose link fails or closes is dropped from the mesh. The other peers keep working, and `next_frame` never blocks on a dead peer.

**Rekey.** `Mesh::set_key(new_key, new_epoch)` runs when the MLS group changes, for example after a ban or a join.

- The key id carries the low 8 bits of the MLS epoch. The new epoch must differ from the current one in those bits.
- Receivers keep the previous epoch's key for a 2 s grace period, then drop it. A frame from an older epoch fails to decrypt. Only one previous epoch is kept, so a rekey cannot leave two old keys alive.
- A removed peer does not get the new key, so frames sent under the new epoch are undecryptable for it.
- Each start of sending, on a tier move, a rejoin or a restart, puts a random context in its key id, so it has its own key and a key and counter never repeat. See `06-threat-model.md`, "Audio and video nonces".
- A sender's new start of sending has its own replay window, and takes over once a signed digest covers one of its frames, so someone who comes back in one epoch is heard about half a second later. See `06-threat-model.md`.
- A call whose frames arrive with none decrypting for 5 s logs a warning once, and the call screen says so in place of its route (`CallView::cannot_decrypt`). It watches the whole link, so one sender it cannot read among others does not show.
- A key id does not always name the key's epoch. Each new tier's leaves start at id 0 with the group's key as it reads then, so a device one commit behind at a tier move starts on the old key, and its rekey moves it to the commit's id while the others stay on id 0 with that same key. So a frame that does not open under its id's key gets one more try under the current key, and never under an older one. The key is derived for the frame's own id, the digests of that id are then accepted, and its replay state lasts until the next rekey. A client from before this does not do it, so it cannot hear a device in that state.
- Limit: a removed peer keeps every key it already held. It can still decrypt anything sent under the old epoch that it receives. Forward secrecy starts at the rekey, not at the removal.

**Tests.** A 4-peer mesh delivers all 3 x 50 frames to each peer, with correct sender ids. A removed peer leaves the rest of the mesh working. A removed peer whose link still runs after a rekey decrypts none of the new frames. A 2-peer mesh works over a real iroh link on loopback.

## Peer-SFU (implemented)

A peer-SFU is one participant that forwards the call for the others. The spike implements the election, the keyless forwarder, and failover. The code is in `election.rs`, `sfu.rs` and `participant.rs`.

**Election.** Every peer runs the same function on the same gossiped candidate set, so all peers agree without a vote. Candidates rank by these rules, in order:

1. not on battery,
2. wired,
3. higher upload,
4. CPU ok,
5. lower median RTT,
6. lower peer id, as the final tie-break.

A candidate is eligible only if its capacity covers the call. Capacity comes from the spec's bitrates. Video at 720p costs about 1.5 Mbps per stream, so 20 Mbps covers 13 streams. Audio costs three speakers at 32 kbps per listener, so 20 Mbps covers 208 listeners.

**Forwarding.** `Sfu` is built without a media key, and its constructor takes none. Each participant has one link to the forwarder. The forwarder writes each received frame, unchanged, to every other participant's link. In audio mode it forwards the audio of only the top three speakers, ranked by audio level. A frame counts as speech only if its level is 50 or lower on the RFC 6464 scale. Without that threshold, a forwarder that has just started can forward silence, because it has not yet heard the speakers. Video is not gated by speech: every camera and screen that is on is forwarded, and a viewer's budget decides its layer, or pauses it (see `13-forwarded-calls.md`, "Layers per viewer"). Video mode forwards all audio too.

**What the forwarder sees.** The forwarder reads the audio-level byte of every frame, the sender of each frame by link, the frame sizes and timing, the RTP headers, and the SFrame key id. The key id holds the sender's MLS member index and the epoch bits. It cannot read the audio. The level byte is SFrame metadata, so it is authenticated but not encrypted, and any change to it breaks decryption. This leak is deliberate: the forwarder needs the level to choose speakers. Who speaks, and how loudly, is therefore visible to every forwarder. That goes into the privacy review.

**Failover.** Each participant keeps links to a pool of four forwarders, so a backup is connected before it is needed. Only the active forwarder receives frames, so the backup stays idle. The participant switches when one of three things happens:

- the active forwarder's link closes, which is a link error,
- a send through it fails,
- no frame arrives from it for 500 ms, which is silence.

On a switch, the best remaining pool member becomes active and the next one becomes backup. The switch needs no handshake. The new forwarder learns the speakers from the frames that now arrive. The spike has no separate announcement message, so the switch is visible only through those frames.

**Measured.** The test runs 20 participants in audio mode, over in-memory links. Three of them speak. The primary forwarder is lost two seconds in. Recovery is the time from the fault until frames from every remaining speaker arrive again.

| Fault | Recovery, max | Recovery, median | Longest gap |
| --- | --- | --- | --- |
| Forwarder killed | 30 ms | 23 ms | 54 ms |
| Forwarder frozen | 545 ms | 535 ms | 560 ms |

Across runs, the kill case stayed between 30 and 37 ms. The freeze case stayed between 520 and 545 ms, which is the 500 ms silence timeout plus detection. Both cases had zero plaintext leaks at the forwarder and zero undecryptable frames at the participants. Both are well under the two-second exit criterion.

A two-participant call through one forwarder also ran over real iroh links on loopback. Each participant heard all 75 frames the other sent.


## Stages: cascaded forwarders (100+, implemented)

Calls of 100 participants and more use a forwarding tree. The code is in `cascade.rs`, `sfu.rs` and `participant.rs`.

**Shape.** The tree has two levels of forwarders: a root, and child forwarders under it. A frame from a speaker crosses at most three forwarders: the speaker's child, the root, and the listener's child. That is the hop count the spec's depth-3 limit allows.

**Election.** `plan` ranks the candidates with the same `elect` and `capacity` as a single forwarder. The best two become the root and its standby. The next `child_count` become children, and each child must carry its own share of listeners plus a sibling's share, because it takes over a failed sibling's listeners. Each listener gets a primary child and a standby child, round robin in id order, so a failed child's listeners fall to a sibling that already holds a share.

**Routing.** Each forwarder routes by the sender named in the unencrypted key id.

- A frame from a downlink (a listener or a child) whose sender is a top speaker at that forwarder goes to the other downlinks and to the active parent. The sender's own link never gets it back.
- A frame from the active parent goes to every downlink. The parent already chose it, and the sender's own link is skipped.
- Digests follow the same rules as frames, so every listener still verifies every speaker.
- A standby parent stays connected and sends nothing until it is promoted, so failover needs no handshake.

Speakers send to their own child. Listeners receive from their child only. Each listener also stays connected to its standby child, but only the active child's media is consumed. The standby's copy of a frame is dropped before any state sees it, so it cannot stand in for the active copy.

**Top speakers at each level.** Each forwarder picks its top three speakers from its own downlinks. The root picks the global top three from what the children send up. A listener can hear up to three local speakers and three remote ones when speakers are split across children, so in the worst split a listener hears six. With all three speakers under one child, or any split that leaves one child with fewer than three local speakers, it hears three.

**Failover.** A child's listeners move to their standby child, using the same failover as a flat forwarder. When the root fails, every child's active parent moves to the standby root, which is already connected, and the children re-parent without a handshake.

**Scheduling.** Forwarders poll their links from a rotating start, so a busy downlink cannot starve the upstream link. Without this, the upstream link never runs its handshake or timers, and its frames are dropped.

**Measured.** Release build, 150 participants, three speakers, five children, each with a standby, plus a root and standby root. Speakers talk for five seconds, and the fault comes two seconds in. Recovery is measured for the affected listeners, as in the flat failover test.

| Fault | Affected listeners | Recovery, max | Recovery, median |
| --- | --- | --- | --- |
| Child forwarder killed | 30 | 31 ms | 20 ms |
| Root killed | 150 | 33 ms | 17 ms |

Every listener heard all three speakers, and no listener heard a non-speaker, including the sender itself. The hop count is three by construction, and the test checks the topology before the call starts. Per-forwarder load was between 8,700 and 9,100 packets seen at each child, with about 800 at the root, and 13,600 at the child that absorbed a failed sibling's listeners. Authentication held end to end: no impersonation, no undecryptable frame, and no plaintext seen by any forwarder. In the honest run no frame went unauthenticated. The fault runs left about one batch unauthenticated per listener, which is the batch in flight when the forwarder died. Its digest was lost, so it counts as tolerated and mutes no one.

**Debug builds.** In a debug build the 150-participant run saturates the CPU. Digests then arrive after the 500 ms verification window, and honest frames are counted as unauthenticated. The same scenario in release has none. For that reason the 150-participant tests are marked ignored, and they run with `cargo test --release -p dissent-media --test cascade -- --ignored`. A 20-participant version runs in every debug pass.

**Not measured here.** The forwarders are dedicated peers in the test, not participants that also speak, and the test runs in memory, so latency over real networks is not measured. A child that is also a speaker needs a local path, which the spike does not build.

## Replay and sender authentication

This section answers findings 4 and the impersonation risk in the threat model. SFrame alone cannot tell members apart, because every member holds the same media key (RFC 9605 section 7.2). The design below adds a signature by each sender's device key. The code is in `auth.rs`.

**Digests.** A sender hashes every encrypted frame. After every ten frames, or 200 ms, whichever comes first, it sends a digest: the sender id, the epoch, the first counter, and the 16-byte blake3 hash of each frame in the batch. The digest is signed with the device key over the domain `dissent/sframe-auth/v1`. Digests travel on the same transport as frames, marked by a reserved first byte, and forwarders relay them unchanged.

**Receiving.** A receiver plays each frame as it arrives. When the digest for its batch arrives, the receiver checks the signature against the sender's device certificate, which chains to a root. Three outcomes follow:

- A frame whose hash matches its digest is verified. Its counter then enters the replay window.
- A frame that no digest covers within 500 ms counts as unauthenticated. A lost digest causes this. It is tolerated, and it never mutes anyone.
- A frame whose hash differs from the digest for its counter is a forgery. Its sender is flagged as impersonated and muted for the rest of the epoch. From then on the sender's frames play only after a digest verifies them. The real sender keeps playing, with up to one batch of delay.

A digest whose signature does not verify is also treated as a forgery in the sender's name.

**Replay.** The replay window counts only verified frames. A forged frame cannot move it, so it cannot block the real sender's later frames. The window is shared by every link of a participant, so a frame replayed on a second forwarder is also caught.

**Residual risk.** Forged audio can play for up to about 200 to 500 ms before it is flagged. The batch closes at ten frames, and the forgery is flagged when that batch's digest arrives. A forgery that reuses a counter the victim will send is flagged at that digest. A forgery more than 50 counters ahead of the last verified counter is held and never plays. It is counted as unauthenticated but not flagged, because a sender whose digests were lost looks the same for a while, and muting on that would punish honest senders. Frames that play before their digest also cannot be recalled after a flag.

**Cost.** Audio digests cover 25 frames, about 500 ms, with 8-byte frame hashes. A speaker's digest traffic measures 4.5 kbps, from the packets the sender writes over five seconds. That is above the 3 kbps target. Most of it is the 64-byte signature and the 8-byte hashes; four-byte hashes would bring it to about 2.9 kbps, at the cost of a weaker per-frame check. Video digests cover 10 frames, which the estimate does not include.

**Residual risk.** A forgery is flagged when its batch's digest arrives. With 25-frame batches that is about 500 ms after the forged traffic starts, and 25 forged frames can play before the flag. With 10-frame batches the flag comes after about 225 ms, with 10 forged frames played. The 25-frame case is measured in `auth_forgery.rs`.

**Tests.** The unit tests in `auth.rs` cover honest traffic, batch closing, a replayed frame before and after verification, out-of-order frames, too-old frames, a mismatch that mutes and still plays the real frame, a muted sender that plays only verified frames, a far-ahead frame, a lost digest, the 500 ms deadline, a forged digest signature, and plain links. The integration tests cover an honest authenticated mesh, an honest forwarded call, and an authenticated 1:1 call (`Call::offer_authenticated`), both with zero unauthenticated frames and zero flags. The forgery test runs a member under another member's sender id and a device key of its own. It is flagged 228 ms after the forged traffic starts, all 50 real frames play, and 10 forged frames played in the window before the flag.

**Limit of the cipher layer.** The cipher layer alone still lets any member send under another member's id. The `auth` layer is what detects it. A member with a device key can sign only its own digests, so it cannot forge another member's digest.

## Bandwidth, bitrate and layers

Each call runs a per-receiver estimator, `bwe.rs`. It takes the round-trip time that str0m reports, and the loss the peer reports, once per stats interval. It returns a target audio bitrate between 16 and 64 kbps.

- **Delay.** Queuing delay is the RTT above the lowest RTT seen. Above 40 ms the target falls by 15%. Below 10 ms and not rising, it rises 1 kbps.
- **Loss.** Above 10% the target falls by half the loss. Below 2% it rises 1 kbps.

The target reaches the audio pipeline through `Call::on_target_bitrate`, which fires each time the target changes. A clean in-memory call moved from 32 kbps to 41 kbps over three seconds, with five changes.

Forwarders choose a layer per listener with `pick_layer`, the highest layer under the listener's budget. Set the budget with `Sfu::set_listener_budget`. Simulcast frames are not carried yet, so the choice is ready but has nothing to switch between.

**Centrality.** `centrality` measures each candidate's median RTT from the other participants. `apply_centrality` writes it into the candidate's RTT, which `elect` uses after upload and CPU. Among otherwise equal forwarders, the most central one forwards.

## Audio redundancy

Each frame's payload starts with a flag. When redundancy is on, the flag is followed by the previous frame's counter, its hash, and its plaintext, so a receiver can recover a frame lost in transit. The forwarder does not change: the key ID and level byte stay where they were, and the extra data is inside the encrypted payload.

Redundancy turns on above 10% reported loss, and off again below 5%, so it does not flap. A test drops every fifth packet on a 1:1 call: without redundancy 238 of 250 frames arrived, and with it all 250 did. The cost is that each frame carries the previous one, so the payload roughly doubles.

## Video

Status: **phase 1 built**, in `crates/dissent-video`. The crate holds the capture sources, the AV1 codec pair, the bitrate policy and the send queue, each behind a trait. It is not wired into `dissent-media`, the desktop app or the UI. Phase 2 does that wiring.

### Codecs

- **AV1 encoder: SVT-AV1 v4.2.0**, through `svt-av1-sys`. The source is the `third_party/SVT-AV1` git submodule, pinned to commit `9292ec8e32bce26f781f277ec8739b53426c4300` (tag v4.2.0). `svt-av1-sys` builds it with CMake and generates bindings with bindgen, and `dissent-video` wraps the raw API. The old `shiguredo_svt_av1` crate is gone, because it fetched the source by tag at build time. The crate clones SVT-AV1 at build time with `git clone --depth 1 --branch v4.2.0` from gitlab.com. The tag is not checked against a commit or hash, so the source is pinned only as far as that tag is trusted. It builds with CMake, which the crate downloads from Kitware's GitHub releases and checks against a SHA-256 pinned in `shiguredo_cmake` 4.4.0. SVT needs NASM for its x86 assembly. The encoder sits behind the `svt-av1` cargo feature, which is off by default, so a plain build needs no NASM, libclang or CMake download. Without the feature a call offers H.264 only. Real-time coding at preset 12 is the measured choice for calls. rav1e is removed. It was 10 to 20 times slower and had no non-real-time use here.
- **AV1 decoder: rav1d 1.1.** A pure Rust port of dav1d, built for 8-bit with no assembly. dav1d's C library needs meson and NASM, so the Rust port is used instead. One thread and no frame delay, so a chunk yields its frame on the same call. The only `unsafe` in the crate is in `decode/av1.rs`, which wraps rav1d's dav1d-shaped API.
- **H.264 encoder and decoder: OpenH264** through the `openh264` crate. Its `openh264-sys2` build compiles the bundled OpenH264 source with `cc`. The build is pure C here: `OPENH264_NO_ASM=1`. Its NASM path compiles the assembly, but the objects never reach the static library. The link then fails with unresolved SSE symbols on MSVC. Pure C is slower, so a camera with AV1 available keeps H.264 to the lowest rung, 360p. A screen in a call without AV1 runs at its own size on H.264 (see "Screen share").
- **VP8: not built.** H.264 is the fallback instead.
- **Negotiation.** `codec::negotiate(ours, theirs)` returns the codecs both sides support, in preference order. AV1 comes first whenever both sides have it. H.264 is picked when a peer lacks AV1. An empty result means no call. `VideoAdapter::with_codecs` keeps only the rungs for the negotiated codecs.

**Build requirements.** Only with `--features svt-av1`. SVT-AV1 is built from source on every platform, so each one needs these:

| OS | Needs at build time |
| --- | --- |
| Windows (MSVC) | NASM, LLVM's libclang (bindgen), git with `core.longpaths` on, and the Visual Studio C++ toolchain. CMake is downloaded by the crate. |
| macOS (arm64, x64) | NASM (Homebrew), git, and the Xcode command-line tools (Apple's clang and libclang). CMake is downloaded by the crate. |
| Linux | NASM and libclang-dev, plus git and a C compiler. CMake is downloaded by the crate. |

Build time: a cold SVT-AV1 source build takes about ten minutes on this Windows machine and runs once per target directory. Later builds reuse it.

The release workflow's `codecs` job installs these per OS in a marked block. It builds and tests `dissent-video` on Windows, macOS arm64 and Linux. macOS Intel is not built. There is no pinned Intel runner.

**Hardware encoders are next, not now.** NVENC, Media Foundation, VideoToolbox and VAAPI would each need their own binding and a runtime probe. `VideoEncoder` is the seam they plug into. They are out of scope for this phase.

**CPU cost.** Release build through the integrated path (`encode::open`, the same call the app will make), 1280x720, 1000 kbps, 30 frames of the noisy test pattern, mean encode time per frame including the final flush:

| Codec | Encoder | ms per frame at 720p | Share of the 33 ms budget |
| --- | --- | --- | --- |
| AV1 | SVT-AV1 v4.2.0, preset 12, real-time, CBR | 9.9 | 30% |
| H.264 | OpenH264, pure C build | 12.4 | 38% |

This 24-thread Windows machine was shared with other builds, so the figures are rough. The test pattern has more detail than screen content, so real AV1 cost is likely lower.

Reference numbers for SVT-AV1 and the old encoder, measured on the same host:

- rav1e (removed) took 83 to 106 ms at 720p and 118 ms at 360p with its defaults. Eight tile columns and look-ahead 1 brought 720p to 73 ms. It never reached the budget, even with tuning.
- ffmpeg's `libsvtav1` at preset 12 on the easier `testsrc2` content took 2.9 ms at 720p, 300 frames. The gap to 9.9 ms is the content, plus the wrapper overhead.
- Linux Docker, 14 cores: `libsvtav1` took 2 ms at 360p and 5 ms at 720p. Its numbers are not from the integrated path.

**Quality and rate.** At 160x90 and 30 fps, the default test drops from 65 kbps to 17 kbps within a second of a `set_bitrate(40)` call. The encoder spends well under a low target at this size, so the test checks the relative drop instead of the absolute rate. `set_bitrate` changes the rate in place on both encoders, with no keyframe: SVT-AV1 takes a `RATE_CHANGE_EVENT` with the next picture (real-time low-delay CBR only, as here), and OpenH264 takes `ENCODER_OPTION_BITRATE`, after a higher `ENCODER_OPTION_MAX_BITRATE` when the rate rises. A rebuild, as before, sent a keyframe each time the estimate moved 10%, and a screen's keyframe is up to a megabyte.

**Two encoders in one process.** SVT-AV1 trips an assertion in its resource manager, which aborts the process, when one instance is set up or torn down during another's. A camera and a screen can do that together, so `encode/svt.rs` holds a lock for those two steps.

### Capture

- **Camera:** nokhwa 0.10. Media Foundation on Windows, AVFoundation on macOS. V4L2 on Linux. It asks for the closest mode to the requested size and fps. The source scales what the device delivers to the requested size.
- **Screen and window:** xcap 0.9, which wraps the platform capture APIs on Windows, macOS and Linux. It lists displays and visible titled windows, and paces capture to the frame rate. A target is looked up on every frame, because xcap's monitor handle is not `Send` on Windows. On Linux a display is a stream, and a window is grabbed per frame.
- **Cursor:** xcap draws no cursor. `Cursor::Excluded` is the only supported mode, and `Cursor::Included` returns `VideoError::Unsupported`. The option is kept so it can light up when a backend can draw the cursor.
- **Test source:** `PatternSource`, which is deterministic and needs no hardware. It drives the tests and CI.

On Linux, camera capture uses nokhwa's V4L2 backend, and screen capture uses xcap: the X11 root window, or the desktop portal's ScreenCast on Wayland, which shows the system's own picker. Both need libclang, PipeWire, xcb, Wayland, EGL and gbm development packages at build time. The Linux test and desktop jobs in the release workflow install them.

### Rate control

Audio always keeps its reserve, and video gets what is left:

```text
audio_reserve = audio_target * 1.25 + 16 kbps
budget        = max(0, available - audio_reserve)
```

`VideoAdapter::update` takes one sample per call and returns a `VideoPlan` with the rung, size, fps and encoder bitrate.

| Content | Ladder, best first (size, fps, bitrate range) |
| --- | --- |
| Camera | AV1 720p 30 fps, 1000-2500 kbps; AV1 720p 15 fps, 600-1000 kbps; AV1 360p 15 fps, 250-600 kbps; H.264 360p 15 fps, 150-400 kbps |
| Screen | Built for the source, see "Screen share" |

- **Order of steps.** Bitrate moves first within a rung. Then frame rate drops. Then resolution drops. Screen content drops frame rate before resolution, so text stays sharp.
- **Pause.** Below the lowest rung's minimum, which is 150 kbps for both camera and screen, video pauses at once. It does not wait for a streak, so audio is protected immediately.
- **Hysteresis.** A step down needs three samples below the rung's minimum. A step up needs five samples above the minimum plus 20%. A bitrate increase needs a 10% change, while decreases apply on the same sample. A budget that hovers at a threshold therefore does not flap. The unit tests cover this.
- **Invariant.** A non-paused plan never sends more than `budget`, so video plus the audio reserve never exceeds the available bandwidth.

### Screen share

A share goes out at the source's own size: a 1080p screen at 1080p, a 1440p screen at 1440p, a window at the window's size. It is never scaled up, and both sides are even. The bound is 3840x2160, because OpenH264 refuses anything larger (its level 5.2) and a call must be able to fall back to H.264. A larger source is scaled to fit, keeping its shape.

**Following the source.** `VideoSource::native_size` reports the picture's size on each frame. The capture thread passes a change to the budget, which builds the ladder again (`screen_ladder`), and the new plan applies without reopening anything, through `VideoSource::set_format`. A resize waits at most 2 s, so a dragged window does not send a keyframe for each step. The share's first move, from its 360p start, does not wait.

**The ladder.** Frame rates at the source's size, then 720p, then H.264 at 360p:

| Step | 1080p needs (kbps) | Note |
| --- | --- | --- |
| 60 fps | 3000 | AV1 only, and only up to 1080p's pixels. 1440p takes about 30 ms a frame on AV1, over the 16.7 ms a frame has. |
| 30 fps | 1600 | |
| 15 fps | 1200 | |
| 10 fps | 800 | |
| 5 fps | 500 | |
| 720p 10 fps, then 5 fps | 400, 250 | Only for a source larger than 720p. |
| 360p 10 fps, H.264 | 150 | For a slow encoder or a thin link. Never larger than the source. |

A step's need follows the square root of its pixels, so 1440p needs 4/3 of these, because screen content does not cost in proportion to its size.

**The bitrate.** A slider in the Screen Share dialog, which Stream settings opens during a share, chooses 1500 to 6000 kbps, 3000 by default, in steps of 250. The window keeps the choice in local storage and sends it to `Engine::set_screen_bitrate` a moment after the slider stops moving. It applies at once, with no keyframe unless it changes the frame rate. No step sends more than the choice, and a step the choice cannot reach, with the climb margin, is left out: 1500 kbps gives a 1440p screen 10 fps and a 1080p screen 15 fps. A screen that needs less than its bitrate, such as a still page, sends less.

**When the link can't carry it.** The target is the smaller of the choice and what the link leaves after the audio reserve. As the budget falls, the bitrate falls first, on the same sample. Then the frame rate steps down. The size goes only when 5 fps no longer fits, so text stays sharp. On a 1440p screen that is below about 670 kbps. Audio keeps its reserve throughout.

**Finding the link's size.** str0m's estimate never rises far above what was acknowledged, and a screen often sends far less than its bitrate, so a share believing the estimate would stay on low rungs however fat the link is. `ScreenLink` handles this. A share believes the estimate for its first 5 s, so that its first keyframe is made at a rate the link is known to carry. After that it picks its rung for its chosen rate, while its encoder stays at the estimate less the audio reserve (`Budget::held_to_link`) and raises the estimate by filling it. Without that hold, frames queued behind the pacer and the picture fell many seconds behind. An estimate that falls by 15% between samples means the link pushed back: the share believes the estimate for 10 s, doubling with each push back up to two minutes, until five minutes pass without one. A thin link therefore sees a retry at most that often.

Probing with `set_desired_bitrate` is not used. Measured before the timer fix below, it took the estimate from 1000 kbps to about 450 with no loss. It has not been tried since.

**Windows timers.** Windows wakes a sleeping thread only every 15.6 ms unless a process asks for better, and str0m's pacer sends one packet per wake-up when it runs behind. So every call on Windows carried about 800 kbps of video, whatever the link could do. A 650 KB keyframe took 6.4 s, and every frame behind it waited. Each `Call` now holds `timeBeginPeriod(1)` for as long as it lives. The same keyframe takes 1.3 s and a megabyte takes 1.4 s on loopback. This helps cameras too.

**The call loop.** Each 20 ms tick read and sent packets for only 1 ms, so a call topped out near 2 Mbps of video, on any platform. While video flows the tick now works the links for up to 10 ms (`VIDEO_PUMP`), and with none it stays at 1 ms. The forwarder's own pump is unchanged: it renews its 1 ms for each packet, so it does not have this limit.

**Keyframes.** A page of text is the worst case for a keyframe: 610 KB on H.264 at 1440p, and from 335 KB at 1500 kbps to 1.06 MB at 6000 kbps on AV1. So:
- A screen has a keyframe every 30 s, not every 2 s, since a receiver that lost a frame or just joined asks for its own.
- A request is answered no sooner than the last keyframe could have been sent at the current rate, from 200 ms to 10 s (`KEYFRAME_GAP_*`). A receiver asks again every 200 ms until one arrives, so without this one large keyframe would be followed by more.
- str0m keeps 4000 packets to send and resend (its default of 1000 is about a megabyte) and waits 15 s for the rest of a frame (its default is 2 s, after which a large keyframe is lost for good).
- Frames travel in order, so frames behind a keyframe wait for it. On a thin link this is a visible stall each time a keyframe is needed. No size cap exists yet: OpenH264 has no keyframe-only QP, and SVT-AV1's `max_qp_allowed` applies to every frame.

**H.264.** A screen uses OpenH264's screen-content mode. On a scrolling page at 1440p and 3000 kbps its camera mode codes 5 of 90 frames, each about 200 KB, and skips the rest to stay on rate. The screen mode codes 43 of 90, each about 10 KB. It costs far more CPU: see the table below. Thread settings make no difference, since the crate leaves one slice per frame.

**The screen's quantiser (January 2027).** Shared code in a call came out as an unreadable smear. The cause was the quantiser: the `openh264` crate's default range is 0 to 51, OpenH264 reads the 0 as "unset" and puts a screen on its own 26 to 35, and its first keyframe of a 1080p screen starts near QP 35 whatever the bitrate. A still screen then skips every frame after that keyframe, so the smear stays until the next one, 30 s later, at the same QP. A screen now runs at QP 12 to 26 (`encode::h264::SCREEN_QP`), so rate control meets the rate by skipping frames, not by blurring text. Measured with `tests/screen_quality.rs`, a page of 1-pixel strokes in 7x16 cells, luma PSNR of the decoded picture:

| 1080p, fps and kbps | Keyframe before | Keyframe after | Still after 2 s, before / after | Keyframe size, before / after |
| --- | --- | --- | --- | --- |
| 30 fps, 1000 | 32.8 dB | 37.6 dB | 33.0 / 39.9 dB | 394 / 542 KB |
| 15 fps, 3000 | 35.8 dB | 37.6 dB | 37.3 / 43.8 dB | 465 / 542 KB |
| 5 fps, 500 | 33.3 dB | 37.6 dB | 33.3 / 37.6 dB | 409 / 542 KB |

A ceiling of 22 gave no sharper keyframe for 15% more bytes, so 26 is the knee. The cost is a keyframe about 40% larger (960 KB at 1440p on this page), which a thin link takes longer to deliver, and fewer frames coded while a page scrolls on a low rate. A screen's lower simulcast layers now use the screen mode and this range too: in camera mode OpenH264 reaches QP 42 on text, which made the 720p layer a forwarded viewer gets unreadable. That costs more CPU on the sharer's capture thread, which the governor sees. SVT-AV1 (off by default) is unchanged.

**Decoding.** The window configures its decoders with level 5.1 strings (`avc1.42E033`, `av01.0.13M.08`), so that they cover any share up to 4K. A shared screen decodes in the window by default, because JPEG previews do not hold up at native size. Measured in the release app's real WebView2, two instances on loopback with the scrolling-page test picture, at the sharer's 6000 kbps, CPU of the viewer's whole process tree:

| Stream | WebCodecs: fps, CPU | JPEG previews: fps, CPU |
| --- | --- | --- |
| H.264 1080p | 11.9, 44% | 10.8, 122% |
| H.264 1440p | 6.4, 40% | 3.7, 86% |
| AV1 1080p | 31.5, about 60% | page frozen |
| AV1 1440p | 16.9, about 60 to 70% | page frozen |

No decoder errors in any run, and the picture came out at the full size. Edge energy, which measures sharpness on this picture, was within 4% between the two on H.264, so JPEG at the tile's full width is about as sharp while it runs. The cost is what rules it out. On AV1 the page stopped answering within 12 s of switching to previews. WebCodecs on AV1 output two pictures per frame in these runs, for a reason not found: frames are not lost, but each is drawn twice. The JPEG figures come from a test page drawing previews as the stage does, not the stage itself.

**Ceilings.** Nothing caps a share below its source. Server boosts set camera ceilings only (`12-boosts.md`), so a level 0 voice channel shares 1440p at 1440p, as a mesh and forwarded.

**Forwarded calls.** A direct call or a mesh gets the whole stream. In a forwarded call the layers are 180p, a middle layer, and the top rung, which is the source's size. A screen gets the layer its viewer's tile needs whether or not its sharer speaks: a presenter is often silent while others talk about the page, and the speaker rule had sent every viewer a silent sharer's 180p layer. Only cameras follow the speakers. The wire allows three layers and does not change, since the layer table is already (width, kbps). A screen taller than 720p uses 720p at 1000 kbps as its middle layer, because 360p text cannot be read and a viewer whose budget can't fit the top should still read the page. Lower layers are H.264. A camera's run in OpenH264's camera mode and a screen's in its screen mode (see above), and both cost extra CPU on the sender's capture thread, which the governor sees.

**Sound.** A sharer can add the computer's sound in the Screen Share dialog. It is off each time they go live. `dissent-audio::loopback` uses WASAPI process loopback (Windows 10 2004 and later) with this process and its children excluded, so the call's own voices and this app's sounds never go back into the call. Other platforms and older Windows report it as unavailable, and the dialog says so. ScreenCaptureKit and a PipeWire monitor stream would be the native paths there, and neither is built. Whole-device capture is not offered, since it would send the call back into itself.

It travels on the video carrier as 96 kbps mono Opus frames with the codec tag 3, under the same SFrame key as the picture. Every frame stands alone, so it passes no gate or layer, and the forwarder sends it to everyone. It comes off the video budget (110 kbps). A viewer mixes it into the call's playout (`ScreenAudioMix`), so it follows the chosen speaker and deafen, and the mic's echo canceller knows it. Each viewer has a volume for each sharer, from 0 to 200%, kept on the device.

Frames travel in order on the carrier, so a large keyframe holds the sound back with the picture. The mix drops what is more than 500 ms behind. **Released clients:** v0.1.22 and earlier refuse codec tag 3 in `uncarry`, before any gate or key sees it, and log it as malformed. A released viewer gets the picture without sound. A released forwarder does not pass the sound on, so nobody behind it hears it. That is from reading their code and a unit test of an unknown tag. A real older build was not run against this.

**Pop-out.** A viewer who decodes in the window can open a share in a window of its own (`stream-window.tsx`, Tauri label `stream`), resizable, with full screen and stay on top. The frames of that stream go to its channel, and the main stage shows a note with "Bring it back". Closing the window, the sharer stopping, or leaving the call closes it and returns the stage. It loads the same page and CSP with a query, draws only to a canvas, loads no pictures, and its capability file allows only setting its own full screen and stay on top. It needs WebCodecs in the webview, and the button is absent without it. The stage itself can stay on JPEG previews: the window takes only its own stream's encoded frames.

**Measured.** On this 24-thread Windows machine with other work running, in a release build, using the scrolling-page test picture only (`crates/dissent-video/tests/screen_cost.rs`, and `a_1080p_screen_is_shared_at_1080p`, `a_1440p_screen_is_shared_at_1440p` in `tests/it/video.rs`). No real screen was captured.

Encoding only, frames not paced, mean ms per frame, in the screen configuration:

| Picture | AV1 1080p | AV1 1440p | H.264 1080p | H.264 1440p |
| --- | --- | --- | --- | --- |
| Scrolling page, 6000 kbps | 12 | 29 | 62 | 106 |
| Noise, 6000 kbps | 20 | 31 | 36 | 73 |

Whole share through a DM call on loopback, what Bob received over 10 s of a scrolling page. The CPU governor sets the frame rate here:

| Stream | Chosen bitrate | Frame rate received | kbps received |
| --- | --- | --- | --- |
| AV1 1080p | 3000 | 30.0 | 3103 |
| AV1 1080p | 6000 | 30.0 | 4112 |
| AV1 1080p | 1500 | 14.9 | 1384 |
| AV1 1440p | 3000 | 14.9 | 2783 |
| AV1 1440p | 6000 | 14.9 | 4499 |
| AV1 1440p | 1500 | 10.0 | 1155 |
| H.264 1080p | any | 10 | 340 to 750 |
| H.264 1440p | any | 5 to 7.5 | 210 to 1120 |

So 1080p30 holds on AV1. 1440p on AV1 costs about 30 ms a frame, over the governor's 80% of 33 ms, so a scrolling page runs at 15 fps here. H.264 does not reach 30 fps at either size on moving text: this build has no assembly, and screen-content mode is slow. A still screen costs much less than this. The real fix is a hardware encoder or OpenH264's assembly, both still open.

**Drawing it (native app).** A viewer decodes the full stream and draws it with the `shader` widget (`apps/desktop-iced/src/video`). The textures have no mipmaps, so a single bilinear sample of a 1080p screen in a 500 px tile read 2x2 of the 4x4 source pixels each screen pixel covers, and thin strokes broke up. `yuv.wgsl` now averages a grid of bilinear taps over each pixel's footprint (up to 8 a side), and takes one tap when the picture is drawn at its size or larger. A sharer's own view of their share is the engine's JPEG preview of the capture. It was 320 px wide at quality 70, stretched over the stage. The window now reports its own tiles' physical widths (`VideoHub::set_own`, through `Engine::set_video_tile` with its own root), the capture makes its previews that wide, never wider than the picture, and a screen's previews use quality 88.

**On the stage.** `screen-stage.tsx`: a shared screen takes the stage by itself, whole (`object-contain`) on black, with everyone as a strip below, which can be hidden and which a short stage gives up. Others' shares come before your own, a second sharer does not take the stage, and a viewer picks from the strip. Full screen is a button or a double-click, using the browser's full screen and the window's. Escape comes back. A stay-on-top button pins the window. Both a DM call's divider and a voice channel's (new, drag, arrow keys, double-click to reset) resize the stage. A person shows LIVE on their tile and in the voice roster. That comes from `ParticipantView.screen`: a screen frame within the last 8 s, or a paused screen. There is no wire message for it, so a share shows as over 8 s after it stops.

**The dialog.** `share-dialog.tsx`: Applications and Screens tabs with thumbnails (`Engine::share_thumbnail`), then what is streaming, where to, and the quality: a preset (Better Readability is the source at 30 fps, Smoother Video is 1080p at 60), resolution 720, 1080, 1440 or Source, frame rate 15, 30 or 60, and the bitrate. During a share the same dialog changes any of these and the source without stopping.

**Not verified.** Real capture: xcap's grab time at 1440p is not in these numbers, since it was never run on a real screen. It runs on the capture thread, so a slow grab lowers the frame rate. A real WebView2 decoding a 1440p stream over WebCodecs: only the mock UI ran. A real thin link: every call measurement here is on loopback, so the pushback path is covered by unit tests only.

### Runtime downgrade

`CpuGovernor` decides from measured encode time whether the encoder keeps up at the current rung. It keeps an exponential average of encode time per frame. A run of ten frames with the average above 80% of the frame period moves the floor one rung down. A run of 60 frames where the next rung up would fit under 50% of its period moves it back up. Pixels times frame rate predicts the cost of the rung above. After each verdict the averages restart, since the encoder is rebuilt. `VideoAdapter::apply_cpu` raises or lowers the quality floor, and bandwidth still applies on top. The audio reserve is not changed.

The lowest rung of each ladder is H.264 at 360p. A slow AV1 encoder therefore falls back in three steps: frame rate, then resolution, then codec. Each step is one `CpuVerdict::Downgrade`. The floor only moves down the ladder, and an upgrade moves it back one rung at a time.

### Priority and pause

`SendQueue` is a pure component, with time passed in. Phase 2 puts it in front of the link.

- Audio is always sent before video and is never dropped for age.
- A video packet older than 200 ms is dropped, along with the frames before the next fresh keyframe. If no fresh keyframe exists, all queued video is dropped.
- After a drop, delta frames are refused until a keyframe arrives, since they depend on lost data.

### Bandwidth and SFrame

Video frames use the same SFrame media key and per-sender key IDs as audio (the sections above on keys and frame path). The frame header stays in the clear, so forwarders can still route by sender without decrypting. Video joins the sender-authentication digests: a digest batch covers ten frames or 200 ms, whichever is first. A keyframe can span many packets. A forwarder must forward a keyframe whole or not at all, which is the same rule as the queue's drop.

### Not built in this phase

- **Hardware encoders:** NVENC, Media Foundation, VideoToolbox and VAAPI. They are the next step. Each needs a binding and a runtime probe, and `VideoEncoder` is the seam.
- **VP8.** H.264 is the fallback instead.
- **Cursor capture.** xcap draws no cursor, so `Cursor::Included` returns `Unsupported`.

The wiring into `dissent-media`, the app and the UI was done in phase 2, below. SVT's log noise is handled there too: `dissent-video` sets `SVT_LOG=2` (error only) unless the caller already set it.


## Video phase 2 plan

Status: **phase 2 built.** `dissent-media` carries video over the H.264 carrier with BWE, the gate and the SFU routing. `dissent-core` runs the camera and the screen share in the call loop, sizes their bitrate from the link's estimate minus the audio reservation, and shows previews, including a self tile. The desktop app and ui-next show them. AV1 is negotiated in calls when every peer supports it (behind the `svt-av1` feature, which the desktop release enables). The lobby shows a preview of your own camera. The share button lists the displays and windows that `xcap` reports, and falls back to the primary display.

### What the sources showed before phase 2

This is the baseline phase 2 started from. The status above says what is built now.

1. **str0m packetizes AV1 and H.264 itself.** `Writer::write` runs the codec packetizer for the payload type (`str0m/src/packet/h264.rs`, `av1.rs`). Those packetizers parse NAL units or OBUs, so an SFrame ciphertext handed to them would come out mangled. Opus is the only pass-through: `OpusPacketizer` only splits at the MTU. Audio frames are one Opus packet and never fragment, which is why audio works today.
2. **The call negotiates Opus only.** `new_rtc` (`dissent-media/src/call.rs:115`) calls `clear_codecs()` and `enable_opus(true, false)`. The only media line is audio (`call.rs:273`). `MediaAdded` handling covers audio only (`call.rs:654`).
3. **Keyframe requests are not handled.** `on_event` (`call.rs:652`) ignores `Event::KeyframeRequest`. str0m emits it when a receiver sends PLI or FIR.
4. **str0m's congestion estimate is not used, and not enabled.** str0m emits `Event::EgressBitrateEstimate(BweKind)` (`str0m/src/lib.rs:1014`), and `on_event` drops it. The audio target comes from the RTT and loss estimator in `dissent-media/src/bwe.rs`. str0m's own estimate fires only when `enable_bwe` is set in the config, which `new_rtc` does not do.
5. **The forwarder treats every datagram as audio.** `forward` (`sfu.rs:271`) takes the sender from the key ID and reads an audio level for `Link::Down`. A video chunk cannot pass through that code unchanged.
6. **The desktop camera path stops at a stub.** `toggleCamera` (`ui/actions.js:749`) calls `set_camera` (`apps/desktop/src-tauri/src/part6.rs:267`), which calls `Engine::set_camera` (`dissent-core/src/calls.rs:2269`). That returns "video is not built yet" when the camera turns on. The lobby and incoming views leave video out (`ui/views/lobby.js:4`, `ui/views/incoming.js:3`). No screen-share control exists in the UI.
7. **macOS has no camera usage string.** `tauri.conf.json` has no `NSCameraUsageDescription`, and macOS refuses camera access without one.

### Decision: option E, an H.264 carrier on the writer path

Each encrypted video frame is one NAL unit on the video m-line, escaped so no start code can appear inside it. str0m fragments it into FU-A packets and reassembles it on the receiver. Audio stays on the writer path, unchanged.

The options that were rejected:

| Option | What it does | Verdict |
| --- | --- | --- |
| A. RTP mode | `set_rtp_mode(true)` makes the whole `Rtc` RTP-only, and `Writer::write` panics (`str0m/src/lib.rs:1466`). The mode is per `Rtc`, not per media line (`session.rs:216`), so audio would move too. | Rejected. Audio was just tuned and works today, and RTP mode would change its packetization. |
| B. Opus pass-through for video | Write video chunks through the Opus packetizer. | Rejected. The SDP would name the wrong codec. |
| C. Fork str0m | Add a pass-through video packetizer. | Fallback only. It costs a fork. |
| D. SCTP unreliable channel | Send video over a data channel with no retransmits. | Rejected. It loses RTP feedback, the pacer and PLI. |
| E. H.264 carrier | Escaped SFrame ciphertext as one H.264 NAL unit on the writer path. | **Chosen.** |

**Why the SDP says H.264.** The SDP label is only the carrier. str0m needs a codec with a packetizer that accepts an arbitrary NAL, and H.264 is the one that does. The real codec, AV1 or H.264, is chosen in our own signalling, after the connection is up, and rides in the clear chunk header. Nothing outside dissent reads these bytes as H.264. Interoperability with real H.264 or AV1 endpoints is not a goal for calls.

**The guard against str0m changes.** A str0m upgrade that starts parsing NAL contents would break option E silently. The spike's carrier tests (`escape`/`unescape` round trip, FU-A reassembly of a 50 KB NAL, 5% loss) move into `dissent-media` as regression tests, so CI fails on such an upgrade.

### Built in phase 2

- **Carrier and gate** (`dissent-media/src/video.rs`): option E as described above, a per-sender gate that drops deltas after a gap and asks for a keyframe (throttled to 200 ms), and a replay window per sender. The video key is derived from the media key, so video and audio never share a (key, counter) pair.
- **Negotiation:** every offer carries a video line. `m=video 0` in the answer leaves the call audio-only (`has_video()` is false), with no error. `enable_h264` and `enable_bwe` are in `new_rtc`.
- **Forwarder:** an SFU relays video for active senders only. A downlink starts at a keyframe for each sender, and a downlink's keyframe request restarts its stream.
- **Core and desktop:** `set_camera(true)` starts a capture thread (640x360, 15 fps, H.264 at the start rate, then whatever plan the budget picks), and the call loop sends its frames through the mesh or the forwarder. Received frames are decoded per sender and sent to the window as 320 px RGB previews, base64 encoded, in a `video_frame` event with the person's root id.
- **Linux:** camera and screen capture build with the same packages as the rest of the app, see the release workflow.
- **Bitrate follows the link:** each tick the call loop takes the smallest estimate across peers (str0m's BWE, which needs `enable_bwe`) and the largest audio target, and sizes each capture with `VideoAdapter`, so the audio reservation holds. A budget too small for video pauses it.
- **Previews:** each remote frame becomes a 320 px JPEG at quality 70, base64 in the `video_frame` event. About 116 KB/s per remote camera, measured on the test picture. Raw RGB base64 would be about 3.5 MB/s.
- **Datagram margin:** str0m's MTU is the RTP payload limit, so the transport's datagram limit is reduced by 128 bytes for the RTP header, extensions and SRTP tag. Without it, a full-size video packet exceeds the transport limit and the call drops the peer.
- **SVT-AV1 wrapper:** `svt-av1-sys` builds only with its `build` feature, which `dissent-video`'s `svt-av1` feature enables. The desktop release turns the feature on, and its CI installs NASM and libclang and checks out the submodule. SVT's own log is set to error-only (`SVT_LOG=2`) unless the caller already set `SVT_LOG`.

### Spike results

Measured in an in-memory harness on str0m 0.24.1, the same version as v0.1.4 and HEAD. Scratch crate outside the workspace.

- **Audio, writer path versus RTP mode.** Both deliver 50 of 50 Opus frames unchanged. RTP mode keeps 960-tick RTP timestamps and carries transport-cc sequence numbers. Neither mode emitted a bandwidth estimate in the audio-only run.
- **PLI through RTP-mode streams.** Works, and so does PLI on the writer path.
- **50 KB frames with 5% loss, RTP mode with NACK and RTX.** 3,744 of 3,750 packets were recovered. 57 of 60 frames were complete. The residual is why RTX is required and why PLI stays in the design.
- **H.264 carrier, writer path, 5% loss.** 60 of 60 frames match exactly after unescaping.
- **Bandwidth estimate.** `EgressBitrateEstimate` fired 17 times in 12 s of 1.36 Mbps video, with `enable_bwe(Some(1000 kbps))`. TWCC estimates rose from 1,000 to 1,555 kbps. With BWE off, zero events. TWCC was already negotiated on the video m-line by default. So `enable_bwe` goes in `new_rtc`, with an initial estimate.
- **Loss matrix, option E, 600 frames at 30 fps, 5 KB deltas and 25 KB keyframes every 30 frames.**

| Loss | With NACK and RTX: frames complete | Without RTX: frames complete | Without RTX: PLI sent | Without RTX: recovery p50 / p95 / max |
| --- | --- | --- | --- | --- |
| None | 600/600 | 600/600 | 0 | n/a |
| Random 1% | 600/600 | 248/600 | 39 | 0 / 0.92 / 1.08 s |
| Random 5% | 600/600 | 101/600 | 81 | 0.31 / 1.88 / 2.55 s |
| Random 10% | 600/600 | 15/600 | 98 | 4.07 / 5.04 / 5.04 s |
| Burst about 5% | 600/600 | 277/600 | 35 | 0.13 / 0.80 / 1.00 s |

Single runs with one seed each. Recovery was measured on the simulated clock.

**Conclusions from the spike:**
- **RTX on the carrier payload type is required.** Without it, PLI alone is too slow above 1% loss, because each recovery depends on one intact keyframe of about 21 packets.
- **`enable_bwe` goes in `new_rtc`, with an initial estimate.** Without it the estimate never fires.
- **str0m forces NACK on for every video payload type** (`add_config` sets `fb_nack` true). It cannot be turned off through the public API. With RTX absent, NACKs are sent but never answered.
- **Keyframes are capped at about 2× a delta frame.** Keyframes are the recovery bottleneck, so their size is limited. The encoder work must check the controls it has:
  - **SVT-AV1** (`svt-av1-sys`): `intra_refresh_type` (`KfRefresh` for closed-GOP; `FwdkfRefresh` is incompatible with CBR), `startup_qp_offset` (QP offset for the startup GOP only, not general keyframes), `max_qp_allowed`, and `intra_period_length`. A per-keyframe QP cap is not exposed, so the cap is enforced by `max_qp_allowed` on all frames or by a keyframe interval shorter than the current one.
  - **OpenH264** (`openh264` 0.9.9): `qp(QpRange)` applies to all frames, `intra_frame_period`, and `force_intra_frame`. There is no intra-refresh mode and no keyframe-specific QP. Keyframe size control needs a frame-size budget check and a re-encode with a higher QP, which is a later step.
  - Until the encoder work confirms otherwise, the keyframe cap is a target, not a guarantee.

### Wire format for option E

Each video frame is one NAL unit: a one-byte NAL header, then the escaped body. The body is:

- `frame_id` (u32): the sender's video frame counter.
- `flags` (1 byte): keyframe, plus the rest reserved.
- `codec` (1 byte): AV1 or H.264, the real codec, so the receiver knows what it is decoding. This is negotiated in our own signalling, not SDP.
- the SFrame ciphertext.

The SFrame header stays in the clear, so the forwarder still routes by key ID. Audio's wire format does not change. Since str0m fragments the NAL, there is no chunk index in our header. The forwarder can read the keyframe flag without decrypting, because it sits in the clear part of the body.

### Negotiation

- `new_rtc`: enable H.264 with `enable_h264(true)` and enable `enable_bwe(Some(initial estimate))`. Keep Opus. The payload type must have an RTX resend payload type, so `add_h264` or `add_config` is used for the video payload with `resend` set.
- Put the video m-line in the first offer with `Direction::SendRecv`, even when the camera is off. Turning the camera on then needs no renegotiation.
- **`m=video 0` means no video, not failure.** Spike 1 showed a str0m 0.24.1 answerer that lacks video answers `m=video 0`, and audio still completes (20 of 20 frames). The offerer must treat a rejected video m-line as "no video", and the call stays audio-only without an error. This must be tested in `dissent-media` (see the regression tests above).
- The real codec, AV1 or H.264, is chosen in our own signalling, from `codec::negotiate` (`dissent-video/src/codec.rs`). AV1 is preferred when both sides have it, H.264 otherwise.
- Receivers request keyframes with PLI or FIR, which map to `VideoEncoder::request_keyframe`. A resolution or fps change reopens the source and the encoder, because both are fixed per encoder. The capture thread reopens them at most once per 5 seconds, so a plan that flaps does not reopen the camera. A bitrate change goes to the open encoder. AV1 is planned only when every peer can decode it, and H.264 is the fallback.
- Handle `Event::MediaAdded` for video as well as audio.

### Forwarder routing

- `forward` takes the frame kind from the raw inbox, so video and audio get separate queues in `sfu.rs` and `link.rs`.
- Video is relayed only for the top speakers already picked (`is_active`). Each downlink gets a whole keyframe or none of its frames.
- Forwarders never decode, so their CPU cost stays at packet routing.
- A listener that starts receiving a new speaker's video requests a keyframe from the forwarder, through the same request path as PLI.
- Keyframe recovery: a downlink that sees a gap in `frame_id` drops delta frames and sends PLI upstream on its parent link, through `Writer::request_keyframe` on that link. A listener's PLI to its forwarder uses the same path. The receiver retries PLI every 200 ms until a keyframe arrives, as the spike did.
- Mesh fan-out (`mesh.rs`) sends each encrypted frame once and relays it, with no re-encryption.

### Bandwidth and congestion

- **The audio reservation does not change.** The audio target still comes from `bwe.rs` through `on_target_bitrate`. The reservation stays `audio_target * 5 / 4 + 16` (`VideoAdapter::update`, `dissent-video/src/adapt.rs`).
- **Video budget.** Handle `Event::EgressBitrateEstimate` in `call.rs`. The available bandwidth is str0m's estimate, and `VideoAdapter::update(available, audio_target)` gives the video budget after the reservation.
- **CPU.** The governor's `apply_cpu` runs on the encoder timing, as in phase 1.

### UI hooks

- **Camera.** `toggleCamera` and `set_camera` already exist. Phase 2 replaces the stub at `calls.rs:2269` with a call into the media session, which opens `CameraSource`, runs the encoder and drives the send queue. The lobby preview (`ui/views/lobby.js`) and the incoming answer (`ui/views/incoming.js`) change from "off" to the real state.
- **Remote video.** Decoded frames reach the UI through a Tauri `Channel`, one frame per message, as RGBA, drawn on a canvas tile per speaker. Remote video needs a new engine event beside `CallUpdated`.
- **Share screen.** Part of the first cut, built for the primary display on Windows and macOS. Linux shares through the same picker path, with the portal on Wayland. A window picker is still to do.
- **macOS.** Add `NSCameraUsageDescription` under `bundle.macOS` in `tauri.conf.json` before the first camera build.

### Files to touch

- `crates/dissent-media`: `call.rs` (codecs, BWE, video mid, events, `m=video 0` handling); new `video.rs` (the option E carrier, keyframe gating, PLI); `frame.rs` (video header); `sfu.rs` and `link.rs` (video queues, `forward`); `mesh.rs` (fan-out); `e2ee.rs` (video frames with the same keys); `auth.rs` (`for_video`, already present). `bwe.rs` and `election.rs` are unchanged. Regression tests from the spike live under `tests/`.
- `crates/dissent-media/Cargo.toml`: depends on `dissent-video`. `dissent-video` is a leaf, so the dependency direction holds.
- `crates/dissent-core/src/calls.rs`: a real `set_camera`, camera state, video events.
- `apps/desktop/src-tauri/src/part6.rs`: `set_camera` wiring, the frame channel, and screen share.
- `apps/desktop/src-tauri/tauri.conf.json`: `NSCameraUsageDescription`.
- `apps/desktop/ui-next/src`: `lib/actions.ts`, `lib/api.ts`, the lobby and incoming call components, the call view for tiles, `index.css` and `shell.css`.
- Not touched: `dissent-audio`, and the audio reservation in `adapt.rs`.

### Test plan

- **Carrier regression (in `dissent-media`, CI):** `escape`/`unescape` round trip; a 50 KB NAL survives FU-A fragmentation and reassembly; 5% loss delivers every frame intact with RTX; a str0m upgrade that parses NAL contents fails here.
- **Unit, no network:** a gap drops deltas and asks for a keyframe; the keyframe flag is read from the clear part; SFrame video round trip across a key rotation; the `for_video` digest covers ten frames.
- **Negotiation:** an offer with video from a peer without video answers `m=video 0`, and the call completes audio-only with no error. An audio-only offer to a video-capable answerer still completes.
- **Integration, networked, `#[ignore]`, through `scripts/fwtest.sh` with `loopback_only`:** two peers get a first frame within 2 s, and the audio frame count is unchanged with video on. Loss runs repeat the spike's matrix. Three peers with the forwarder: only top speakers are forwarded.
- **BWE:** with `enable_bwe`, `EgressBitrateEstimate` fires under sustained video; the video budget falls below the audio reservation's floor and never takes audio's share.
- **Audio regression:** audio packet sizes and the reservation are checked before and after the change.
- **Platform:** CI uses `PatternSource` for the video path, with no camera. A real camera and screen share are checked by hand on Windows and macOS.
- **Benchmark:** 720p with three peers, forwarder CPU measured against the budget in "CPU cost".

### Open decisions for the lead

1. Keyframe cap: which encoder control to use, `max_qp_allowed` on all frames or a shorter keyframe interval for SVT, and whether OpenH264 needs a re-encode check. Needs an encoder spike.
2. Screen share is in the first cut, as asked. It is built (see the phase 2 status).

## How a call ends (desktop UI)

The engine reports no end reason beyond `CallLeftAlone` and `CallDeclined`, so the calls area works it out from what it
saw (`dissent_ui_model::call_end`):

| Seen | Reason | Words |
|---|---|---|
| The engine sent `CallLeftAlone` | Alone | "Nobody else was here for 3 minutes, so Dissent hung up for you." |
| Leave pressed, others had left | They left | "Ana hung up." / "Everyone else had left." |
| Leave pressed in a direct call nobody answered | Cancelled | "You hung up before Ana answered." |
| Leave pressed | You left | "You hung up." / "You left #general." |
| A direct call went away with nobody ever in it, after the engine sent `CallDeclined` | Declined ("Call declined") | "Ana declined the call." |
| A direct call went away with nobody ever in it (rang out) | No answer | "Ana didn't pick up." |
| Anything else (the call went away on its own) | Dropped | "The connection was lost. Check your network, then try again." |

While this device is alone in a call, the stage shows a strip in place of the route banner: "Calling Ana…" for a
direct call still ringing, else who left and "The call ends in 2:41 unless someone joins", counting down to
`Timings::alone_leave_after` (`ALONE_AFTER_MS` in the area mirrors it). A direct call stays up after the other side
hangs up until then; whether a direct call should end at once when the other side hangs up is an open decision.

Declined or rang out, without a wire change: the callee answers both with the same `CallMsg::Decline`, sent at once
when the user presses Decline and a full `Timings::ring_timeout` after the invite arrived when the call rings out. The
caller's engine times a `Decline` for its unanswered direct call from when it made the room, before inviting anyone,
so no callee device can have started ringing earlier: one sooner than the ring timeout was pressed and is reported with
`CallDeclined` just before the `CallUpdated` that ends the call; one at or after it, and the caller's own ring-out,
read as no answer. Both sides ring for the same 45 seconds (pinned by a unit test in `timings.rs`; it is not a user
setting, and every release so far has used 45), so the rule holds against older clients too. A late user Decline (a
press in the last instant, or a slow path) reads as no answer: the error falls on the private side. A call the callee's
"Who can call you" setting refuses (`call_privacy::ring_quietly`) sends its `Decline` only after the full ring timeout,
so it always reads as no answer and never tells the caller they were turned away. Group and channel calls are
unchanged.

When the call ends the summary shows where the call was: a voice channel's board becomes a card (why, "Lasted 12:04 ·
With Ana and Ben", the faces, Rejoin and Dismiss); a direct or group call's conversation gets a strip across its top
with Call back or Rejoin. The summary is written the moment Leave is pressed, not after the engine has told every
peer, and goes when dismissed, when a new call starts, or when the user moves on from its place. The call bar keeps
saying "Call ended" for 6 seconds instead of vanishing under the pointer. An end the user did not cause (dropped,
alone, declined, no answer) is toasted when its place is not on screen. The join and leave sounds play on roster changes.

## Limits of the spike

- No Opus codec, audio devices, or video. Frames are synthetic.
- One synthetic candidate per side on iroh. Address-based ICE is therefore trivial, and no real address is ever learned.
- No trickle ICE. Candidates travel inside the offer and answer.
- No SFrame key rotation. The epoch is fixed at 0.
- Replay protection comes from SRTP only. SFrame's own validation hook is not wired in.
- Sender IDs are limited to 24 bits.
- Tests bind only to `127.0.0.1`, so Windows Firewall never prompts.

## Next steps

The spike's other next steps are built. 1:1 calls signal over the authenticated device RPC. The call key comes from the MLS exporter under the RFC label. `dissent-audio` carries Opus and the audio devices. The key ID carries the epoch, and the call rekeys when membership changes. Voice channel calls move to a forwarded call and a cascade (see "Tier migration"). Still open:

1. Test calls across a real relay path. The loopback test uses a direct path only, so the relay fallback is still unproven.

## Tier migration

A voice channel call starts as a mesh and moves between tiers as its live roster changes. The tiers are a mesh (up to six devices), a forwarded call (one elected forwarder relays between the others, from seven devices), and a cascade (a forwarded call above `cascade_at`, relayed through a tree of forwarders).

- **Live roster.** Each device keeps the devices that are in the call, by sender id. The roster grows on joins and answers, and shrinks on leaves and bans.
- **Hysteresis.** `TierPolicy::tier_for` moves a mesh up at seven devices and a forwarded call down at five, so a count that hovers at one edge does not flap. A device migrates only after its roster has wanted another tier for ten seconds.
- **Staged room.** A migration builds the room for the new tier beside the current one. The new room carries a generation id derived from the tier and the roster hash. Offers name that generation, so an acceptor matches an offer to the room it is for.
- **Link-ready swap.** The staged room links to every peer it should reach, and the call swaps to it once those links are up, or after twenty seconds if at least one link is up. It does not wait for a first frame: a staged room sends nothing until the swap, so two sides that each waited on the other's frames would deadlock. The old room carries the audio until the swap, and the audio state then moves to the new room.
- **Signed tier message.** The migrating device signs a tier announcement over the room, tier, forwarder and roster hash, and sends it to the others. A receiver applies it only if the signature is from a device in its own roster and the roster hash matches its own. A forged or unsigned message, or one that names a different roster, is ignored.

Migration is per device, so two devices can reach the same tier a little apart. The generation id and the tier message keep them in step.

## Webview decode with WebCodecs (built, on for shared screens)

**Why.** Today a remote frame is decoded in Rust, scaled by the box filter, encoded as a JPEG, base64-encoded into an event, and decoded again by the webview. Measured on one 720p30 H.264 tile, the Rust part (decode, scale and JPEG) costs 53 to 59% of a core at 1280 px, and the webview's base64 and image decode cost 5 to 7 ms per frame on its main thread. The JPEG step exists only to get pictures into the webview. `VideoDecoder` can decode the encoded frame in the webview, on the GPU or a hardware decoder, so the picture never needs a Rust decode, a scale or a JPEG.

**What moves.** The sender side does not change: frames are still encoded in Rust and sent through the mesh or the forwarder. Decryption (SFrame) stays in Rust, as now, so the webview gets plain codec bitstream and never a key. For each received frame the call loop hands the decrypted codec payload to the webview, instead of decoding it and sending a JPEG.

**Support, per webview.** Checked on 27 October 2026. Windows was checked on this machine. macOS and Linux rely on the published tables, and nothing was run on them.
- **Windows, WebView2 (Chromium 155, the build in the custom-protocol app).** `VideoDecoder` exists, and the page is a secure context under the app's `http://tauri.localhost` origin. `VideoDecoder.isConfigSupported` returns `supported: true` for H.264 `avc1.42E01F` at 1280x720 and for AV1 `av01.0.04M.08` at 1280x720, with `prefer-hardware` and with `prefer-software`. The result echoes the preference it was given, so it does not prove that hardware decoding is used. Measure the decode time before relying on the hardware path.
- **macOS, WKWebView (Safari engine).** [Can I Use](https://caniuse.com/webcodecs) lists Safari 16.4 to 18.7 as *partial* support, and Safari 26.0 onward as supported. Not run on a Mac from this machine. The WKWebView on a given macOS release may differ from the Safari version in that table, so check the target macOS version before relying on it.
- **Linux, WebKitGTK.** The [WebKitGTK 2.44 release post](https://webkitgtk.org/2024/03/27/webkigit-2.44.html) says "WebKitGTK now supports the WebCodecs API". It does not say whether that is on by default, behind a flag, or hardware-accelerated. Not run on Linux from this machine. Treat the default as unknown until a Linux build reports it.
- **Every platform.** [MDN](https://developer.mozilla.org/en-US/docs/Web/API/VideoDecoder) says the API is available only in secure contexts, and some browsers lack it. Detect it at run time: `typeof VideoDecoder !== 'undefined'`, then `VideoDecoder.isConfigSupported(...)` for the exact codec string. If either fails, the JPEG path runs. That fallback stays until the Linux and macOS checks above are done.

**Keyframes and layer changes.**
- A decoder must start from a keyframe. The webview configures a `VideoDecoder` with the codec string when the first keyframe arrives: `avc1.42E01F` for H.264 Baseline at 720p (the codec string depends on the level), and `av01.0.08M.08` for AV1 Main. Our H.264 is Annex B, and WebCodecs accepts Annex B without a `description`.
- A delta frame that arrives before its keyframe, or after a decode error, is dropped. The webview then asks Rust for a keyframe through the existing request path (`request_keyframe`, rate-limited to 200 ms). Rust already answers that request on the sender.
- A size or rate change (the 5-second reshape of the capture) puts a keyframe at the start of the new size. The webview calls `configure` again with the new size when the keyframe's size differs from the decoder's, and closes the old decoder first. The frame header carries the size, so the webview never guesses.
- A codec change (AV1 to H.264, when a peer joins or leaves) works the same way: the header names the codec, and a keyframe starts a decoder for it.

**Transport.** Encoded frames are small: on live webcam frames at 720p and 2 Mbit/s the average was 8.3 KB per frame for H.264 and 6.4 KB for AV1, and keyframes are larger. Send them as binary over a `tauri::ipc::Channel<InvokeResponseBody>`, because a JSON event would base64 them. The header is fixed: sender (u64), screen (bool), codec (u8), keyframe (bool), frame id (u32), width and height (u16), timestamp (u32, microseconds in the call clock). The payload follows, as raw bytes the webview receives as an `ArrayBuffer`. Keep the JPEG event as the fallback for webviews without WebCodecs, so a tile works on every platform.

**What still needs a Rust decode.**
- The JPEG preview on platforms without WebCodecs (Linux today).
- Thumbnails and recordings, if they arrive later. Neither exists now.
- The self tile never decodes: it shows the local capture, which is already in Rust.
- Nothing else in the call path. Audio is Opus and is decoded in `dissent-audio`, as before.

**CPU saved (estimate, to measure before relying on it).** For one 720p30 remote tile, today's path costs roughly: decode 3 ms, box scale 4 ms and JPEG 9 ms in Rust, about 16 ms a frame, or 48% of a core at 30 fps, plus 5 to 7 ms a frame of base64 and image decode in the webview. With WebCodecs the Rust side only copies the payload into the Channel, under 0.5 ms a frame, and the decode runs on the GPU or a hardware decoder, so the webview's main thread spends close to nothing on it. The saving is roughly 45 percentage points of a core per large tile and most of the webview's per-frame cost. Measure it on the target machines before the design is built: the figures above are from this Windows machine with a software H.264 decoder.

**Order of work.** First build the transport on Linux-free platforms behind the existing fallback, and measure the webview's main-thread time per frame on WebView2. Then the Rust side can stop decoding for tiles whose webview has WebCodecs, which the webview reports at start.

### Prototype and first numbers (28 October 2026)

**Built, behind a setting that is off by default.** Settings › Voice has a "Video" block with "Hardware video decoding (experimental)". The choice is kept per window in local storage.
- **Engine.** `Engine::set_encoded_video_sink` sends received camera and screen frames, decrypted but not decoded, to a sink. While a sink is set, `show_video` skips the Rust decode and the JPEG. `Engine::request_video_keyframes` sets a flag that the call pump turns into a keyframe request to every link (`Mesh::request_keyframes`, `Participant::request_keyframes`).
- **Desktop.** `subscribe_encoded_video(channel)` sends each frame as one binary `Channel` message: a version byte, flags (keyframe, screen, AV1), the frame id, the sender's root id, then the bitstream. `unsubscribe_encoded_video` restores the JPEG previews. `request_video_keyframes` asks the peers for a keyframe.
- **Window.** `lib/webcodecs.ts` decodes each tile with a `VideoDecoder` and draws it to a canvas. It detects support with `isConfigSupported` and falls back to the JPEG path when that fails. A keyframe starts a fresh decoder. A delta without a decoder, or a decoder error, asks for a keyframe, at most once a second. The first subscription also asks for one.
- **Layer change.** The sender already sends a keyframe at each change of size. The window starts a new decoder on every keyframe, so the new size decodes without a separate request.

**Measured on this machine.** The streams are the fake capture source's 720p30 pattern at 2 Mbit/s, 300 frames, 10 seconds. The JPEG path uses the 1280 px preview of the same frames.

| Path | Where | Cost |
|---|---|---|
| JPEG, H.264 | Rust, `show()` at a 1280 px tile | 48% of one core, 15.9 ms per frame |
| JPEG, AV1 | Rust, `show()` at a 1280 px tile | 60% of one core, 19.9 ms per frame |
| Encoded, either codec | Rust, copy of the payload | 0.0004 ms per frame, about 6 to 7 KB |
| JPEG event | Window, base64 parse, decode, draw | 4.5 ms per frame on the page's main thread; 0 late frames |
| WebCodecs, H.264 | Window, `decode()` call | 0.13 ms per frame; 0 errors, 0 late frames |
| WebCodecs, H.264 | Window, drawing each frame to a 2D canvas | 4.1 ms per frame |
| WebCodecs, AV1 | Window, `decode()` call | 0.11 ms per frame |
| WebCodecs, AV1 | Window, drawing each frame to a 2D canvas | 3.8 ms per frame |

The window numbers come from headless Edge with no GPU. The decoder runs off the page's main thread, so its decode time is not in the window's main-thread figures. Per-process browser CPU could not be sampled reliably, so it is not reported.

**What this says.** The engine saves 16 to 20 ms of CPU per 720p30 frame on this machine. The window's main-thread cost does not fall: drawing a decoded frame to a software canvas takes about 4 ms, about what the JPEG path's decode and draw take. A GPU-accelerated window, such as WebView2 with a GPU, should draw much faster. That is not measured here, so the flag stays off until it is.

**Still open.** The draw on a GPU window is measured below. The path stays opt-in. A window that cannot decode H.264 keeps the JPEG path.

### Measured in the app's WebView2 (28 October 2026)

The window's own bench ran inside the desktop app's WebView2 (Chromium with a GPU), 300 frames of 720p30 at 30 fps over 10 seconds, with CPU sampled for the app process and its WebView2 processes. Each figure is the CPU above an idle sample taken in the same pass, over three passes.

| Path | CPU above idle, 10 s | Draw in the page |
|---|---|---|
| JPEG previews (base64 event, decode, bitmap, draw) | 1.2 to 1.8 s | not split |
| WebCodecs H.264, `drawImage(videoFrame)` | 0.5 to 0.8 s | 0.32 ms a frame |
| WebCodecs H.264, `createImageBitmap(videoFrame)`, then draw | 0.4 to 0.6 s | 0.05 ms a frame, plus the asynchronous bitmap decode |
| WebCodecs AV1, `drawImage(videoFrame)` | 0.4 to 0.55 s | 0.3 ms a frame |

The two H.264 variants are within the noise of each other, so the simpler `drawImage` stays. Each frame is closed as soon as it is drawn, so no decoder waits on a frame the page still holds.

**Current state.** A shared screen always decodes in the window when it can, and falls back to JPEG previews if the decoder or codec fails. Cameras do so only if the viewer turns on the setting in Settings › Voice (`hardwareVideoWanted`). An earlier decision here made it the default for all video, and the code never did that. On a GPU-backed window this path costs about a third of the JPEG path's CPU, and the engine saves 16 to 20 ms a frame in Rust on top. Without WebCodecs or H.264 the window keeps the JPEG previews.

**Not measured.** Two instances in a live DM call with fake capture, and the app's whole-process CPU in that call. The desktop app has no fake capture switch, and the second instance needs contacts set up. The figures above come from the bench inside the app's own WebView2, plus the engine costs measured in Rust.
