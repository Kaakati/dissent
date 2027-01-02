<a id="top"></a>

<div align="center">

<img src="assets/icon/app_icon.svg" alt="Dissent logo" width="128">

# Dissent

### Your community's chat, owned by the people in it.

**No company in the middle. No accounts. Nobody who can read it, ban it or switch it off.**

[![Latest release](https://img.shields.io/github/v/release/Kaakati/dissent?label=release&color=d93f00)](https://github.com/Kaakati/dissent/releases/latest)
[![Release workflow status](https://github.com/Kaakati/dissent/actions/workflows/release.yml/badge.svg)](https://github.com/Kaakati/dissent/actions/workflows/release.yml)
[![Platforms: Windows, macOS, Linux](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-2b2d31)](#download-and-install)
[![Written in Rust](https://img.shields.io/badge/written%20in-Rust-2b2d31?logo=rust)](#build-from-source)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

[![Download Dissent](https://img.shields.io/badge/Download-Dissent-d93f00?style=for-the-badge)](https://github.com/Kaakati/dissent/releases/latest)
&nbsp;
[![Join the Dissent server](https://img.shields.io/badge/Join-our%20server-2b2d31?style=for-the-badge)][join]
&nbsp;
[![Read the security model](https://img.shields.io/badge/Read-the%20security%20model-2b2d31?style=for-the-badge)](#security-model)

[Why Dissent](#why-dissent) ·
[Get started](#get-started-in-three-steps) ·
[How it works](#how-it-works) ·
[Features](#features) ·
[Security](#security-model) ·
[Download](#download-and-install) ·
[Build](#build-from-source) ·
[Contribute](#contributing)

</div>

<p align="center">
  <img src="docs/screenshots/server-channels.png" alt="Dissent desktop app: a server with its channel list, the #general channel and a member's profile card" width="900">
</p>

> [!IMPORTANT]
> **Dissent is early-stage software and has not had a security audit.** Servers, encrypted chat, direct messages, calls and file sharing work today between people who run it, but please don't rely on it yet for anything sensitive. Read the [Security model](#security-model) and the [Known limits](#known-limits) first.

## Why Dissent

**Your community lives on someone else's computer.** On a hosted chat app, every message, invite and member list sits on one company's servers. That company writes the rules and can change them overnight. It can read or lose your history, ban you or your whole server, ask for an ID you never agreed to hand over, go down for everyone at once, or be blocked in your country.

**Years of conversation can disappear in an afternoon.** That's the channel history, the people who found you and the files you shared, and it can go because of a decision you had no say in. Every day a community runs on rented ground, that risk comes with it.

**Dissent moves the community onto the devices of the people in it.** Each member's app keeps the server's signed history, checks every permission itself and talks to the others directly, end-to-end encrypted. There is no central server to raid, sell or shut down, and if one person goes offline, everyone else keeps talking.

|  | Hosted chat app | **Dissent** |
|---|---|---|
| Who runs the server | A company | **The members' own devices** |
| Sign-up | Email or phone number | **None: you are a key on your device** |
| Who can read server messages | The provider, and anyone it hands data to | **Only current members (MLS group encryption)** |
| Who can ban a whole community | The provider | **Nobody outside it: bans and roles are checked by every member's app** |
| What happens if the company shuts down | The community goes with it | **Nothing: there is no company to shut down** |
| Price | Free, with paid tiers | **Free, no paid tier. Nothing is locked or sold** |
| Source code | Closed | **Open source (MIT or Apache-2.0)** |

> [!TIP]
> Dissent fits communities that can't afford to lose their home: open-source projects, activist and civic groups, gaming clans, study groups, and anyone who has watched a platform change the rules on them.

## Get started in three steps

1. **Download** the app for Windows, macOS or Linux from the [latest release](https://github.com/Kaakati/dissent/releases/latest).
2. **Open it.** Dissent creates your identity on the spot, with no sign-up, email or phone number. Write down the 24-word recovery phrase it shows you.
3. **Join a server** from an invite link, create your own, or add a friend by their address. To try it now, open **Join server** and paste the link to the Dissent project's own server:

   ```text
   dissent://invite/dss1pwq48a5vtxxfqgp8q23ztvvyx4wcnc7qewvpf7z3zex00sg66dnq0hf6cs.cmyq6evdjk6kl64a73qtdvqdkxhl646nu2mp3gggjhsxjbc56giq.0.gl4mkxwx4mqhyhjqhakel2j47u
   ```

<p align="right"><a href="#top">Back to top ↑</a></p>

## How it works

```mermaid
flowchart LR
    A["Your device<br/>(keys, encrypted history)"] <-->|"direct, end-to-end encrypted"| B["Maya's device"]
    A <-->|"direct"| C["Sam's device"]
    B <-.->|"via relay when direct fails<br/>(relay sees only ciphertext)"| C
    S["Seeder (optional)<br/>always-on member, holds no keys"] <-.-> A
    D[("Mainline DHT<br/>public peer-to-peer phone book")] -.->|"find each other"| A
    D -.-> B
    D -.-> C
```

| Idea | What it means for you |
|---|---|
| **You are a key, not an account.** | On first launch the app creates a root key and a key for each device it certifies. There is no sign-up and no list of users anywhere. A 24-word recovery phrase restores you on a new device; you can also link more devices, or pick guardians who can vouch for a new identity if the phrase is lost. |
| **Names are for people, keys are for trust.** | Display names can repeat, so each one carries a short tag from the person's key, such as `maya·k3f9q2xa`. Inside a server you can claim a handle such as `@maya`. Look-alike, hidden and direction-flipping characters are refused. |
| **A server is a signed history its members share.** | Every change (joins, roles, bans, channels, messages) is an event signed by its author and linked by hash to earlier events. Each member's app keeps a copy, checks every signature and permission, and replays it to the same result as everyone else, even when two people act at the same moment. Apps that come online swap only what the other is missing. |
| **Messages are encrypted for the members.** | Server messages are sealed with [MLS](https://www.rfc-editor.org/rfc/rfc9420) group encryption, so only current members can read them. Direct messages travel device to device over authenticated, encrypted connections. |
| **Peers find each other without a central directory.** | Server and address records live on the Mainline DHT, the peer-to-peer "phone book" shared by millions of computers. Server records are sealed under a key derived from the invite. When two devices can't connect directly, a relay passes along traffic it cannot read. Anyone can run one, and you choose yours in **Settings › Network**. |
| **Invites are links.** | Share an invite any way you like. The link itself proves that the server it points to is genuine. |

> [!NOTE]
> Out of the box, Dissent also uses number0's public relays and address lookup to find devices faster. Both are optional: run your own relays and switch the lookup off in **Settings › Network**.

## Features

Everything listed here is in the app today, free, with no paid tier.

<details open>
<summary><strong>Servers and channels</strong>: your space, your rules</summary>

- Create servers, join them from invite links, and reorder them on the side rail.
- Text and voice channels in categories, with slow mode, per-channel settings, unread markers and a "New messages" line. Channels with messages you haven't read show their name in bold white.
- Private channels visible only to chosen members and roles, sealed under the channel's own key.
- Voice channels join with one click and open straight into the call.
- Server profile: name, icon, banner (an image or a looping GIF), traits and description. The banner tops the channel list and folds into the header as you scroll.
- Invite links render as cards with the banner, icon, member and online counts; join, or open a server you're already in, straight from the card. A card loads its preview only when you click it, because loading one contacts the devices the link names.
- History for new members follows the server's setting: only messages after they joined, or the full history.
- Right-click any member (or press Shift+F10 or the Menu key) for their profile and the same actions as their profile card, under the same permission rules.
- Back and Forward through the places you've visited (Alt+Left, Alt+Right), and a live network line showing the DHT, your peers and their latency.
- **Earned boost levels:** a server's level rises with the number of members who host a working relay for it, verified by each member's own app. Levels raise call quality ceilings; nothing is ever locked or sold. See [`docs/design/12-boosts.md`](docs/design/12-boosts.md).

</details>

<details>
<summary><strong>Messages</strong>: everything you expect from modern chat</summary>

- Markdown in Discord's syntax, with spoilers, mentions (including `@everyone` for owners and admins), replies, reactions, edits, pins, forwarding and message links.
- Code blocks with syntax highlighting; the language is guessed when the block names none, and Enter inside an open ```` ``` ```` block adds a line instead of sending.
- **Polls** in channels, DMs and groups: up to 10 answers, a duration from 1 hour to 2 weeks, one or several choices. Votes are sealed like messages, you can change or remove yours while the poll is open, and its author can end it early.
- **Press Up** in an empty message box to edit your last message in place; Enter saves and Esc cancels.
- Link previews are fetched by the sender, so readers never contact the website.
- External links open in your browser only after a confirmation that shows the full address, with its host in bold and a stronger warning when the link's text names another site. Only `http`, `https` and `mailto` links open.
- Saved messages, reminders, full scroll-back history and per-server notification levels.
- A message shows in grey until it's sent, then in normal text in the same place. Emoji and reaction pickers open over the chat without moving it.

</details>

<details>
<summary><strong>Direct and group messages</strong>: private by default</summary>

- Encrypted one-to-one and group conversations, delivered to every device of each participant.
- Messages to someone offline are held and retried, or left at an offline inbox.
- Friends, friend requests, blocking, contact links, and `dissent://` links that always ask before acting.
- Profiles with avatar, banner, status and mutual servers; safety numbers, with a warning when a contact's key changes.
- Avatar decorations you upload show around your avatar everywhere, animated where the avatar is large.

</details>

<details>
<summary><strong>Voice, video and screen share</strong>: encrypted end to end, even through forwarders</summary>

- Voice calls one to one, in groups and in voice channels, with noise suppression, echo cancellation, automatic gain, push-to-talk and a mic test.
- Camera video and screen sharing with the shared screen's audio. Video uses AV1 when every participant can decode it, H.264 otherwise.
- **Screen shares keep small text readable:** the stream drops frames rather than blur, small tiles are downscaled properly, and in larger calls a sharer's screen stays at full quality even while they're silent.
- Small calls connect everyone directly. Larger calls elect a member to forward the encrypted streams, with a backup if it drops, and an owner can let the server's seeder forward calls.
- Media is encrypted with SFrame under keys from the server's MLS group, so **forwarders can't decrypt what they pass along.**
- Calls heal themselves: a dead link is dialled again, a device left without working links rejoins its peers' room, and an unanswered voice-channel join is retried. Quality climbs back after a network dip or a CPU spike.
- Mute, deafen, camera, screen share and leave respond on the first click.
- Choose who can call you: everyone, friends only or no one (**Settings › Contacts & privacy**). A refused call doesn't ring; the conversation shows a quiet missed call.
- An incoming call plays Dissent's own ringtone until you answer, decline or it rings out (turn it off in **Settings › Notifications & sounds › Ringtone**).
- A call you're alone in ends after 3 minutes, with a countdown, and a peer whose app crashed is dropped after about 90 seconds.
- When a call ends, a short summary says why in plain words (you hung up, they declined, no answer, the connection was lost…), how long it lasted and who was there, with **Call back** or **Rejoin**.

</details>

<details>
<summary><strong>File sharing and the tracker</strong>: big files, many sources, no upload server</summary>

- Encrypted attachments downloaded from several members at once, resumed after a restart, with up to 30 days for a large transfer and stall timeouts that catch a dead link.
- Several pictures show in boxes of four, and a message with several files ends with **Download all**.
- Transfers keep the link busy: requests are sized to each source's speed, free upload slots go to waiting downloaders at once, and a download from one or two sources asks each for up to three parts at a time.
- **One honest progress bar everywhere** (chat, Transfers, Files): percentage, size, speed and time left, or a plain word when it's paused, looking for a source, failed (with Retry) or stalled.
- The sender sees its side too: "Preparing" while a file is encrypted, "Uploading" with percentage and speed, and "Delivered to N devices".
- Size limits: your own upload and download limits (**Settings › Downloads**) and a per-server limit (**Server Settings › Files**), each from 1 MB to 1 TB, 10 GB by default. Members on versions before v0.1.37 don't receive files over 10 GB.
- An optional **Remove details** switch strips location, time and device metadata from photos and videos before sending.
- File data is served only to people who can read the message it belongs to.
- **Files area (tracker):** a server can keep a catalog of files that members list in categories, with tags, filters and search. Downloads come from every member who holds a file, members seed back under their own limits, a category can be linked to a folder on the lister's computer, and reputation comes from signed receipts for what members deliver. See [`docs/design/14-file-tracker.md`](docs/design/14-file-tracker.md).

</details>

<details>
<summary><strong>Roles and moderation</strong>: enforced by every member, not by a company</summary>

- Built-in owner, admin and moderator roles; bans and unbans checked by every member's app.
- Custom roles with a name, colour, position and permission bits, assigned in Server Settings.
- Bot identities that hold roles. Webhooks that post through them are designed ([`docs/design/15-webhooks.md`](docs/design/15-webhooks.md)) but not built yet.

</details>

<details>
<summary><strong>Privacy and security</strong>: built in, not bolted on</summary>

- No accounts, no phone numbers, no central server.
- Server messages, reactions and private channels sealed with MLS; control events (membership, roles, handles) sealed under the server's secret, and optionally under the MLS group with member-only mode.
- **Post-quantum** hybrid key exchange (X25519 + ML-KEM-768) for connections and for server encryption.
- Messages sent while you were offline open when you come back, even after many key changes. If the app can no longer open one, it asks the author's device to resend it, or (from v0.1.52) any member who read it. The author's device signs a commitment to each text, so a resent text is checked to be exactly what the author wrote.
- Your identity, messages and profile data are sealed on disk under a key held in the OS credential store.
- **Hide my IP address** (**Settings › Network**), in two strengths:
  - **Behind relays:** the app binds no IP socket and every connection goes through a relay, so the people you talk to see only the relay's address. Everything that would show your IP to strangers is off too: the DHT, local discovery, number0's DNS lookup, router port mapping, link previews and update checks.
  - **Through Tor:** everything also goes through Tor, by default the Tor built into Dissent (arti, the Tor Project's Rust Tor, nothing to install), or your own Tor service or Tor Browser. It fails closed: if Tor stops, Dissent goes offline rather than connecting directly. It's slow; voice may lag and video isn't practical.
- Inbound connection limits, and a connection gate that refuses banned and revoked devices on every protocol.
- Invisible mode, notification previews that hide message text by default, and opt-in public DNS lookups for website-verified handles.
- **Signed updates:** Dissent checks shortly after launch and every six hours (not while your IP is hidden without Tor). When one is ready, a green download tile appears at the end of the server dock.

</details>

<p align="right"><a href="#top">Back to top ↑</a></p>

## Security model

The full analysis is in [`docs/design/06-threat-model.md`](docs/design/06-threat-model.md): what each part protects against, which findings are fixed, and what remains. In summary:

| Property | Mechanism |
|---|---|
| **Transport** | Every connection is QUIC with TLS 1.3 (via [iroh](https://iroh.computer)), authenticated by the device's Ed25519 key, preferring a hybrid X25519 + ML-KEM-768 key exchange. Relays forward ciphertext only and cannot impersonate a device. |
| **Integrity** | Every event, address record and device certificate is Ed25519-signed with a domain-separated context and verified on receipt. Every member re-derives permissions from the signed history. |
| **Server messages** | MLS (RFC 9420) with the hybrid post-quantum ciphersuite from `draft-ietf-mls-pq-ciphersuites`. There is no plaintext fallback. Commits are checked against the history, so a malicious member cannot add an outsider. |
| **Calls** | SFrame (RFC 9605) with keys exported from MLS, plus per-sender signed digests, so a call member cannot impersonate another for more than about half a second. |
| **Inbound connections** | A request is read only as it arrives, and every exchange has a deadline. At most 64 requests are served at once (8 per device), and the slowest sender gives up its slot first. After the handshake, one gate on every protocol closes devices a server revoked or whose user is banned; strangers share at most 256 connections and any device holds at most 32, so members never wait on strangers. |
| **Data at rest** | Identity, MLS state, messages and the rest of the profile sealed with XChaCha20-Poly1305 under a data key held in the OS credential store (passphrase fallback on headless machines). |

Out of scope: someone with access to your unlocked computer, malware running as you, and a compromised root key.

### Known limits

> [!WARNING]
> These come from the threat model and design notes. They are the honest current state, not a complete list.

- **No security audit has been done.**
- **Group splits are detected but not yet recovered.** If two members change a server's encryption group at the same moment, the group can split, and messages sealed on one branch show as locked on the other. Devices detect and log a split; recovery is designed ([`05-encrypted-servers.md`](docs/design/05-encrypted-servers.md#forks-proposal-not-built)) but not built.
- **Members see metadata.** Everyone in a server sees its member list, roles, handles, who is online and who is typing in channels they can read, and the author, time and channel of messages. A forwarder in a large call sees who is speaking. Anyone holding an invite link can see the same without appearing in the member list.
- **Structure is visible to whoever holds the history.** Event ids, authors, timing and payload sizes stay in clear; seeders and other storage members can read control events made before member-only mode is turned on.
- **Leavers keep some access for a while.** A member who leaves or is banned can't read new messages once their devices are removed from the group, but keeps the server secret until it is rotated; rotation on leave needs every remaining device on a recent version. See [Leaving and the secret](docs/design/05-encrypted-servers.md#leaving-and-the-secret).
- **People you connect to directly see your IP address**, and long invite and contact links carry your public address. Hide my IP address avoids this at the cost of speed. Behind relays, every relay you use sees your IP and which devices you exchange traffic with, when and how much. Through Tor, Tor's entry guard sees your IP, and relays still see that traffic metadata. The built-in Tor keeps its state (entry guards and a directory cache) unencrypted in the profile folder, and other programs on your computer can use its local port. While hidden, short invite and address links don't open (full links do), since they need the DHT. An outdated Dissent whose built-in Tor the network no longer accepts shows "Tor stopped: update Dissent" and stays offline until you update.
- **Connection limits have edges.** Each handshake still costs some CPU, fresh device ids cost an attacker nothing, and a crowd of strangers that fills their shared pool delays real joiners and invite previews until it thins. A connection already open when its device is banned isn't closed by the gate.
- **The MLS ciphersuite is an IETF draft**, and its wire format may change before it becomes an RFC.
- **History needs someone online.** You can only catch up when another member, or a seeder, is reachable.
- **Real-world testing is limited.** Most testing has been on one machine and between a few copies over the internet; measurements across many networks and mobile carriers are still to come.
- **No mobile app yet.**

## Download and install

<div align="center">

[![Download the latest release](https://img.shields.io/badge/Download-latest%20release-d93f00?style=for-the-badge)](https://github.com/Kaakati/dissent/releases/latest)

</div>

| Platform | Package |
|---|---|
| **Windows 10/11** (x64) | `_x64-setup.exe` installer or `_x64_en-US.msi`; `_x64_portable.zip` runs without installing |
| **macOS** (Apple Silicon) | `_aarch64.dmg` |
| **macOS** (Intel) | `_x64.dmg` |
| **Linux** (x64) | `_amd64.AppImage`, `_amd64.deb` or `.x86_64.rpm` |

> [!WARNING]
> **The installers are not code-signed** with an Apple or Microsoft certificate, so Windows SmartScreen and macOS Gatekeeper warn on first launch. On Windows choose *More info › Run anyway*. On macOS, right-click the app and choose *Open*, or run `xattr -dr com.apple.quarantine /Applications/Dissent.app`.

- **Linux** builds need Ubuntu 24.04 or newer, or another distribution of the same age (glibc 2.39, PipeWire 1.0); on older systems, build from source. The tray icon needs `libayatana-appindicator3-1` (the .deb asks for it), and `dissent://` links open the app through `Dissent.desktop`.
- **Updates** are offered inside the app, verified against Dissent's update signing key, and installed the way the app was installed. Installs of the earlier Tauri-based app update in place to the native app, keeping their data, shortcuts and settings. The portable build updates by unpacking the new zip over the old folder.
- **macOS** builds are added to each release after Windows and Linux, so a Mac is offered an update only once its own download is there.

### First launch

1. Read and accept the [disclaimer](DISCLAIMER.md). The app shows it on first start and again whenever it changes.
2. Dissent creates your identity. **Write down the 24-word recovery phrase** and keep it somewhere safe.
3. Join a server from an invite link, create your own, or add a friend by their address or contact link.
4. On Windows, allow Dissent through the firewall when asked, so friends can reach you directly rather than only through a relay.

> [!CAUTION]
> **Nobody else holds a copy of your recovery phrase.** There is no "forgot password": lose the phrase and every linked device, and only guardians you picked in advance can vouch for a new identity.

<details>
<summary><strong>Portable mode (Windows)</strong></summary>

Unzip the portable build anywhere, for example on a USB stick, and run `Dissent.exe`. Data stays in a `DissentData` folder beside it, protected by a passphrase you choose. On first run you can use this computer's installed profile, link the stick as a new device (recommended), copy your profile, or start fresh.

</details>

### Disclaimer

Dissent is peer-to-peer software. Nobody owns, runs or moderates the network it forms, and the developers have no access to, or control over, what people share on it. Read the full [Disclaimer and Limitation of Liability](DISCLAIMER.md) before using Dissent.

## Optional helpers anyone can run

Dissent works with no servers at all. These optional programs make it better. They ship for Windows, macOS and Linux in the `dissent-tools` archive on each release.

| Tool | What it does | Guide |
|---|---|---|
| `dissent-seeder` | An always-on member that keeps a server's encrypted history and files available while everyone else is offline. It holds no keys and cannot read anything. | [`apps/seeder/README.md`](apps/seeder/README.md) |
| `dissent-relay` | Passes encrypted traffic between devices that can't connect directly, and tells clients their public address so they can connect directly instead. With `--join <invite>` it serves one of your servers and counts toward its boost level. | [`apps/relay/README.md`](apps/relay/README.md) |
| `dissent-probe` | Measures whether two devices on different networks connect directly or through a relay, and how fast. | [`apps/probe/README.md`](apps/probe/README.md) |
| `dissent-push-relay` | Prototype content-blind relay that wakes phones with an empty push notification. | [`apps/push-relay/README.md`](apps/push-relay/README.md) |

To run the seeder or relay as a service with systemd, launchd or a Windows service, see [`packaging/README.md`](packaging/README.md).

<details>
<summary><strong>Notes for relay operators</strong></summary>

- **Ports:** TCP 443 (relay traffic over HTTPS, and the Let's Encrypt certificate), TCP 3340 (optional captive-portal probe) and **UDP 7842** for QUIC address discovery, which tells clients the public address their packets come from so they can connect directly. Without UDP 7842 the relay still carries traffic, but its clients are less likely to connect directly. Turn it off with `--no-qad`, or move it with `--qad-bind`.
- **Default caps:** every relay, open or members-only, allows at most 16 connections (`--max-connections`) and 2 MiB/s in total (`--bandwidth`), shared equally. Raise both if you run an open relay for many people.
- **Members only:** `--join <invite>` (repeatable, or comma-separated; needs `--data-dir`) carries traffic only for the members of those servers. Without it, the relay is open to any device that has its URL.
- **Metrics:** `--metrics-bind 127.0.0.1:9090` serves Prometheus metrics. Keep that address private.

The full flag list is in [`apps/relay/README.md`](apps/relay/README.md).

</details>

<p align="right"><a href="#top">Back to top ↑</a></p>

## Build from source

### Prerequisites

- [Rust](https://rustup.rs) (stable).
- **Windows:** Microsoft C++ Build Tools.
- **macOS:** Xcode Command Line Tools (`xcode-select --install`).
- **Linux (Debian/Ubuntu):** the same packages the release build installs:

  ```sh
  sudo apt-get install -y libgtk-3-dev libasound2-dev libclang-dev libpipewire-0.3-dev libspa-0.2-dev \
    libxcb1-dev libxcb-randr0-dev libwayland-dev libegl-dev libgbm-dev
  ```

- **Optional, for AV1 encoding** (the `svt-av1` feature, which release builds enable): NASM and libclang (on Windows `choco install nasm llvm`, on macOS `brew install nasm`, on Linux `nasm libclang-dev`), and the SVT-AV1 submodule: `git submodule update --init`. Without the feature, the app sends video as H.264.

### Build and run

```sh
git clone https://github.com/Kaakati/dissent.git
cd dissent

# Run the desktop app
cargo run -p dissent-desktop-iced

# Or build a release binary (target/release/dissent-iced)
cargo build --release -p dissent-desktop-iced
```

> [!TIP]
> `DISSENT_DATA_DIR=<dir>` runs a separate profile, and `DISSENT_LOOPBACK=1` stays on 127.0.0.1 with no relays or DHT, which is handy for running several copies side by side. The built-in Tor is a separate program, arti, built with `scripts/build-arti.sh` (into `target/arti`); the app looks for it beside its exe, or at `DISSENT_ARTI`.

<details>
<summary><strong>Installers, tools and tests</strong></summary>

**Installers.** The release workflow builds them. Locally, after a release build and `scripts/build-arti.sh`, run `scripts/package-windows.sh <version>` (NSIS setup and MSI), `scripts/package-macos.sh <version> <target>` (.app, DMG and the update archive) or `scripts/package-linux.sh <version>` (deb, rpm and AppImage). They write to `target/dist`. On Windows, run the `scripts/*.sh` helpers from Git Bash.

**Tools.**

```sh
cargo build --release -p dissent-seeder -p dissent-relay -p dissent-probe -p dissent-push-relay
```

**Tests.**

```sh
cargo test --workspace                           # unit and integration tests
scripts/fwtest.sh dissent-core it --ignored      # networked tests, loopback only
cargo clippy --workspace --all-targets -- -D warnings
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full testing guide.

</details>

## Architecture

Dissent is a Cargo workspace. The crates never depend on a UI toolkit, and the desktop app, native on [Iced](https://iced.rs) with no webview, is a thin layer over `dissent-app` and `dissent-core`.

```mermaid
flowchart LR
    identity[dissent-identity] --> events[dissent-events]
    identity --> net[dissent-net]
    identity --> discovery[dissent-discovery]
    events --> core[dissent-core]
    net --> core
    discovery --> core
    mls[dissent-mls] --> core
    media[dissent-media] --> core
    files[dissent-files] --> core
    core --> app[dissent-app]
    app --> desktop[apps/desktop-iced]
```

<details>
<summary><strong>Crate and app map</strong></summary>

| Path | Purpose |
|---|---|
| `crates/dissent-identity` | Ed25519 root, device and community keys, device certificates, recovery phrase, keystore |
| `crates/dissent-events` | Signed, hash-linked event DAG, hybrid logical clock, permission state replay |
| `crates/dissent-net` | iroh endpoint wrapper: dial by device id, gossip per channel; Tor bridge and built-in Tor |
| `crates/dissent-discovery` | pkarr community records on the Mainline DHT, invite links |
| `crates/dissent-core` | The engine: multi-community state, gossip, sync, DMs, calls, files, persistence |
| `crates/dissent-mls` | OpenMLS group encryption for server messages |
| `crates/dissent-media` | Call transport: str0m (sans-IO WebRTC) sessions with SFrame end-to-end media encryption |
| `crates/dissent-files` | Encrypted file sharing: encrypt-then-chunk, content-addressed transfer via iroh-blobs |
| `crates/dissent-audio` | Voice pipeline: capture and playback, noise suppression, echo cancellation, Opus with FEC, jitter buffer |
| `crates/dissent-video` | Call video: capture, AV1 (SVT-AV1 encode behind the `svt-av1` feature, rav1d decode) and H.264 (OpenH264), bitrate ladder |
| `crates/dissent-ui-model` | The desktop UI's pure logic (formatting, chat rules), without a window |
| `crates/dissent-app` | Frontend-agnostic app services: profile, vault, engine lifecycle, network and Tor, settings, update checks |
| `apps/desktop-iced` | The desktop app; `packaging/` holds its installers' templates, icons and the updater key |
| `apps/seeder` | Headless always-on member that keeps community history available |
| `apps/relay` | Open-source iroh relay server |
| `apps/probe` | Connectivity probe: direct vs relayed paths, RTT, time to direct |
| `apps/push-relay` | Content-blind wake-up relay prototype for mobile push |

</details>

**Design documents:** the [architecture spec](docs/Decentralized%20Discord%20Alternative%20%E2%80%94%20Architecture%20Spec.md) covers the overall design and roadmap, and [`docs/design/`](docs/design/) has one note per feature: [communities and DMs](docs/design/02-communities-and-dms.md), [recovery and safety](docs/design/03-recovery-and-safety.md), [calls](docs/design/04-calls.md), [encrypted servers](docs/design/05-encrypted-servers.md), [threat model](docs/design/06-threat-model.md), [files](docs/design/08-files.md), [audio](docs/design/09-audio.md), [DM delivery](docs/design/10-dm-delivery.md), [private channels](docs/design/11-private-channels.md), [boosts](docs/design/12-boosts.md), [forwarded calls](docs/design/13-forwarded-calls.md), [file tracker](docs/design/14-file-tracker.md), [webhooks](docs/design/15-webhooks.md), [server roles](docs/design/17-server-roles.md) and [the built-in Tor](docs/design/19-built-in-tor.md).

## Project status

Dissent is early-stage and moves fast: every change merged to `main` that passes the test suite ships as a new patch release. It is usable day to day between people who run it, but expect rough edges, on-disk and wire formats that are still evolving (older versions are kept able to read newer data where possible), and features that older clients don't show until they update.

**Roadmap**, roughly in order:

- [ ] Recover split encryption groups
- [ ] Retire old clients, so every server gets secret rotation on leave
- [ ] Close the remaining privacy gaps in the threat model
- [ ] Measure direct connections across real home and mobile networks
- [ ] Mobile push and a mobile app
- [ ] An independent security review

## Contributing

**Dissent gets better with every person who runs it.** Bug reports, testing on real devices and networks, documentation and code are all welcome, and testing across different home and mobile networks helps most right now. Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request, and open an issue to discuss larger changes first. Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

### Reporting a vulnerability

> [!CAUTION]
> Please do **not** open a public issue for security problems. Report them privately through [GitHub's private vulnerability reporting](https://github.com/Kaakati/dissent/security/advisories/new). See [SECURITY.md](SECURITY.md) for what to include and what to expect.

## License

Dissent is dual-licensed under the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option. Unless you state otherwise, any contribution you submit for inclusion is dual-licensed the same way, without additional terms.

Bundled third-party assets: interface icons from [Lucide](https://lucide.dev) (ISC License), the Google Sans Flex typeface (SIL Open Font License, in `apps/desktop-iced/assets/fonts`), and the [Opus](https://opus-codec.org) codec (BSD license, in `crates/dissent-audio/vendor/libopus`).

## Acknowledgements

Dissent stands on the work of many open-source projects, including:

- [iroh](https://github.com/n0-computer/iroh), iroh-gossip and iroh-blobs: connections, relays, gossip and content-addressed transfer
- [pkarr](https://github.com/pubky/pkarr) and the Mainline DHT: decentralized address records
- [OpenMLS](https://github.com/openmls/openmls): MLS group encryption
- [str0m](https://github.com/algesten/str0m): sans-IO WebRTC
- [Opus](https://opus-codec.org), [cpal](https://github.com/RustAudio/cpal) and [nnnoiseless](https://github.com/jneem/nnnoiseless): voice
- [SVT-AV1](https://gitlab.com/AOMediaCodec/SVT-AV1), [rav1d](https://github.com/memorysafety/rav1d) and [OpenH264](https://github.com/cisco/openh264): video
- [Iced](https://iced.rs) and [wgpu](https://wgpu.rs): the desktop app; the installers start from [Tauri](https://tauri.app)'s NSIS and WiX templates, which the earlier desktop app was built with
- The RustCrypto and dalek-cryptography projects, [BLAKE3](https://github.com/BLAKE3-team/BLAKE3) and [postcard](https://github.com/jamesmunns/postcard)

<div align="center">

**Own your community's home.** [Download Dissent](https://github.com/Kaakati/dissent/releases/latest) · [Join our server][join] · [Star the repo](https://github.com/Kaakati/dissent)

<a href="#top">Back to top ↑</a>

</div>

<!-- The join badge's landing page. This is a placeholder until GitHub Pages is enabled for the repository: change this line. -->
[join]: https://kaakati.github.io/dissent/invite/#dss1pwq48a5vtxxfqgp8q23ztvvyx4wcnc7qewvpf7z3zex00sg66dnq0hf6cs.cmyq6evdjk6kl64a73qtdvqdkxhl646nu2mp3gggjhsxjbc56giq.0.gl4mkxwx4mqhyhjqhakel2j47u
