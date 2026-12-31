# 20 — Native UI on Iced (replacing Tauri)

Status: in progress on branch `iced`. Owner decision 2026-12-29: remove Tauri and the webview UI completely, move the
desktop app to [Iced](https://iced.rs) 0.14, with one reactive state store, and make CPU use, memory use and leaks a
first-class requirement. The parity checklist is `20-iced-parity-inventory.md`.

## Why

- One language and one process model. Today every UI action crosses IPC as JSON (`serde_json` on both sides), the
  React UI keeps a second copy of the engine's state, and 31.7k lines of TypeScript hold logic the Rust side also has.
- Memory: a WebView2/WebKit process tree costs 150–400 MB before the app draws anything. Iced on wgpu is one process.
- CPU: video frames are decoded in the webview (WebCodecs) after crossing IPC; natively they go decoder → GPU texture.
- Fewer moving parts to ship: no webview runtime, no asset protocol, no CSP, no `ui-next` build step in releases.

## Shape

```
crates/dissent-app        frontend-agnostic app services: profile and data dir, vault, identity, engine lifecycle
                          (start, restart, shutdown), network and Tor, voice and mic test, settings stores, pictures,
                          attachments defaults, updates check, device conditions. No UI types. Replaces the logic half
                          of src-tauri; the Tauri half is deleted at cutover.
apps/desktop-iced         the Iced app: store, views, widgets, OS integration (tray, notifications, deep links,
                          single instance, autostart, global shortcuts, badge), packaging config.
```

Dependency direction: `dissent-core ← dissent-app ← desktop-iced`. `dissent-app` never depends on Iced.

## State: one store, sliced, with a keyed query cache

Iced's Elm architecture already is a single reactive store: one `App` value owns all state, every change is a
`Message` through `update`, and `view` is a pure function of state. We keep that, and add two things on top so it
scales to a chat app without becoming a god object or a refetch storm.

1. **Slices.** `App { services, store: Store, windows }`, and `Store` is a struct of domain slices:
   `session` (identity, me, status), `nav` (route + history), `communities` (summaries, channels, members of the open
   server), `convs` (DMs and groups), `timeline` (the open conversation's message window), `composer` (drafts),
   `calls`, `transfers`, `files` (tracker), `settings` (user, shell, network, voice), `toasts`, `dialogs` (modal stack),
   `media` (image and avatar handles). Each slice has its own `Msg` enum and `fn update(&mut self, Msg, &Ctx) ->
   Task<Message>`; the root `update` only routes. A slice never reaches into another slice's fields; cross-slice
   effects go through returned `Task`s/messages, so data flow stays one-way and testable.
2. **Keyed queries (engine data).** Engine reads are `Query<K, V>` entries: value, `generation`, and the in-flight
   task's abort handle (`Task::abortable`). An `EngineEvent` marks keys stale; stale keys refetch after a short
   coalescing window (one frame, ~16 ms), so a burst of 200 gossip events causes one refetch per key, not 200. A
   result whose generation is older than the key's current one is dropped, so a slow response never overwrites a
   newer one. Navigating away aborts in-flight work for keys no view needs.

No global or `static` state. Services are an `Arc<Services>` handle passed into tasks; they hold no reference back to
the UI, so there are no `Arc` cycles.

### Engine bridge

`Engine::subscribe()` → `Subscription::run_with(engine_generation, ..)` yields `Message::Engine(EngineEvent)`. The
subscription is keyed by the engine's generation, so an engine restart (identity import, network change) drops the old
stream and starts a new one; nothing keeps a dead receiver alive. A lagged broadcast receiver triggers a full
invalidation instead of silently missing events.

## CPU and memory rules

- **Redraw only on change.** No timer subscriptions unless something on screen needs them (call duration, typing
  indicator expiry, transfer rates); each such subscription exists only while its view is visible.
- **Bounded everything.** Every cache is an LRU with a byte budget: decoded images (64 MB), avatars (16 MB), per-
  conversation timelines (the open one plus the 4 most recent), drafts (200), toasts (8). Budgets live in one
  `limits.rs` and a unit test pins them.
- **Message lists are windowed.** The timeline keeps at most ~300 messages in memory around the viewport and pages
  older/newer from the engine (`*_messages_before`), and only the visible rows are laid out (`lazy` rows keyed by
  message id + edit version).
- **Images decode off the UI thread** into `image::Handle`s once, at display size, then are reused by id. Pictures in
  the sealed store are decrypted in `dissent-app` and never written to disk in clear.
- **Video goes straight to the GPU.** Call tiles use Iced's `shader` widget with a persistent texture per stream,
  updated in place from `dissent-video`'s decoder output (no per-frame `Handle` allocation, no RGBA copies through the
  widget tree). Hidden tiles stop decoding (the engine already supports layer selection).
- **Leak checks are tests.** A headless soak test (`iced_test`) navigates servers, opens and closes 1,000
  conversations, calls and windows, and asserts every cache and every subscription count stays within its budget; a
  Linux CI job runs the app headless for N minutes and fails if RSS grows past a set slope.

## Tauri features and their replacements

| Tauri | Replacement |
|---|---|
| webview + React UI | Iced views and widgets |
| `invoke` commands (311) | direct `dissent-app`/`Engine` calls in `Task::perform` |
| events (`dissent://event`, ringing, status) | `Subscription` on `Engine::subscribe()` |
| `dimg` URI scheme, asset protocol | in-process decode to `image::Handle` |
| WebCodecs decoding | `dissent-video` decoders → `shader` texture |
| tray | `tray-icon` (+ `muda` menus) |
| notification | `notify-rust` (Linux/macOS), WinRT toasts on Windows |
| dialog | `rfd` |
| opener | `open` |
| global-shortcut | `global-hotkey` |
| single-instance + deep-link | own: a lock file plus a local socket (`interprocess`) that forwards argv/URLs to the running instance; OS scheme registration at install (Windows registry via the installer, macOS `CFBundleURLTypes`, Linux `.desktop` `MimeType`) |
| autostart | `auto-launch` |
| updater + process | own: `areas/updates` (feed, minisign check, install, restart) on `dissent_app::updates`; same key and `latest.json`, so existing Tauri installs update into the Iced app. See "Packaging and updates" |
| bundler | own: Tauri's NSIS and WiX templates rendered for Dissent, and scripts (`scripts/package-{windows,macos,linux}.sh`) for the MSI, NSIS setup, `.app`/DMG/`.app.tar.gz`, AppImage, deb and rpm. See "Packaging and updates" |
| externalBin (arti) | shipped beside the executable, resolved from `current_exe()` |
| window zoom | Iced `scale_factor` |
| multi-window (stream pop-outs) | `iced::daemon` windows |

## Data and upgrade compatibility

- Same data dir, identity, vault and store files: `dissent-app` uses the same paths and the same sealing, and
  `upgrade_compat` keeps loading old profiles.
- UI preferences the webview kept in `localStorage` (see the inventory) move into a sealed `ui_prefs.bin` in the
  profile. Values that cannot be read from the old webview profile fall back to defaults; nothing security-relevant
  lives there.
- The last Tauri release and the first Iced release share the updater key and `latest.json` format, so in-app update
  moves users across. The installer keeps the same install path and exe name (`dissent-desktop`).

## Packaging and updates

Goal: an installed Tauri Dissent (v0.1.20 to v0.1.41, all on `tauri-plugin-updater` 2.14) updates to the native app
through its own update dialog, and lands where it was: the same exe path, bundle, package and AppImage file, so the
Start menu shortcut (AUMID `chat.dissent.desktop`), the sign-in entry (`Dissent` with `--background`), the dissent://
handler and the data stay valid. After that the native app updates itself from the same feed.

### What the Tauri updater does (read from its 2.14.0 source)

It fetches `latest.json`, takes `platforms["<os>-<arch>-<bundle type>"]` (the bundle type patched into its exe at
bundling: `nsis`, `msi`, `deb`, `rpm`, `appimage`; `app` on macOS) and falls back to `platforms["<os>-<arch>"]`,
downloads the URL, checks the minisign signature against the public key compiled in, and installs by file content:

| Install | Tauri updater runs | Native file must be |
|---|---|---|
| Windows NSIS (per user, `%LOCALAPPDATA%\Dissent`) | `setup.exe /P /UPDATE /R /ARGS <args>`, then exits | an NSIS setup.exe that installs `dissent-desktop.exe` to the same folder, keeps the uninstall key `HKCU\…\Uninstall\Dissent`, the shortcuts and `Run\Dissent` under `/UPDATE`, and restarts the app under `/R` |
| Windows MSI (per machine) | `msiexec /i <msi> /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS=…` | an MSI with the same UpgradeCode `{CE75FC82-4835-5183-932F-327F13240D9E}` and Path component GUID, so it is a major upgrade over the Tauri MSI |
| macOS `.app` | unpacks the `.app.tar.gz` without its first folder and swaps it with the installed bundle | a tar.gz holding `Dissent.app` only, executable `dissent-desktop`, bundle id `chat.dissent.desktop` |
| Linux AppImage | writes the new file over `$APPIMAGE` | an AppImage |
| Linux deb / rpm | `pkexec dpkg -i` / `pkexec rpm -U` | package `dissent` with `/usr/bin/dissent-desktop` |

It requires no signed version (`require_signed_version` is off in `tauri.conf.json`), and checks nothing about the
installer itself, so a native installer with the same names is accepted.

### What ships (per release, the same 22 assets as v0.1.41)

`Dissent_<v>_x64-setup.exe`, `Dissent_<v>_x64_en-US.msi`, `Dissent_<v>_x64_portable.zip`, `Dissent_<v>_aarch64.dmg`,
`Dissent_<v>_x64.dmg`, `Dissent_aarch64.app.tar.gz`, `Dissent_x64.app.tar.gz`, `Dissent_<v>_amd64.AppImage`,
`Dissent_<v>_amd64.deb`, `Dissent-<v>-1.x86_64.rpm`, a `.sig` beside each of the 7 update files, `latest.json`,
`CHANGELOG.md` and the three tool archives. `latest.json` has the same 11 platform keys as v0.1.41
(`windows-x86_64` = MSI, `-msi`, `-nsis`; `darwin-{aarch64,x86_64}` and `-app`; `linux-x86_64` = AppImage,
`-appimage`, `-deb`, `-rpm`); its URLs name the release's tag rather than `latest`, so a file always matches the
signature beside it. The macOS files and the four darwin keys are added after publishing by `.github/workflows/release-macos.yml`, so a release has 7 keys until that run finishes (or none for macOS if it is cancelled); `dissent_app::updates::parse_feed` offers a release only to a system that has an entry in it.

- **Windows.** `packaging/windows/installer.nsi` is Tauri's NSIS template (bundler 2.10.4) rendered for Dissent, with
  the WebView2 section removed and arti and a `bundle-kind` marker added; `utils.nsh`, `English.nsh` and the
  `nsis_tauri_utils` plugin (v0.5.3) are Tauri's, unchanged. `main.wxs` is Tauri's WiX template rendered the same way,
  with the GUIDs read from the v0.1.41 MSI. NSIS 3.13 and WiX 3.14 are downloaded at the hashes the bundler pins.
  The exe is installed as `dissent-desktop.exe` (the cargo bin is `dissent-iced`).
- **macOS.** `packaging/macos/Info.plist` has Tauri's keys (bundle id, `CFBundleURLTypes` for dissent://, camera and
  microphone strings); arti is in `Contents/MacOS`. Ad hoc signed, as the Tauri builds were, unless the Apple
  secrets are set (then Developer ID with the hardened runtime, notarized and stapled).
- **Linux.** `Dissent.desktop` with `MimeType=x-scheme-handler/dissent;` and `Exec=dissent-desktop %u`; deb and rpm
  built with `dpkg-deb` and `rpmbuild` under the package name `dissent`; the AppImage with the linuxdeploy (07333c6),
  AppRun and gtk plugin Tauri's bundler used, pinned by hash.
- arti is always beside the exe as `arti[.exe]`, where `dissent_app::tor::arti_program` looks.
- Every installer records how it installed in a `bundle-kind` file (`nsis`/`msi` beside the exe on Windows,
  `/usr/lib/dissent-desktop/bundle-kind` for deb/rpm); the AppImage is known by `$APPIMAGE` and the bundle by its
  path. The native updater takes exactly `<os>-<arch>-<kind>` and refuses when it cannot tell (a source build or a
  portable copy), pointing at the release page instead.

### The native updater (`apps/desktop-iced/src/areas/updates`)

The check stays `dissent_app::updates::check` (routed through the Tor bridge in Tor mode). Installing reads the feed
again on the same route, picks this copy's entry, downloads it (at most 1 GB, progress shown), checks the minisign
signature against `packaging/updater-key.pub` (the key from `tauri.conf.json`) and, stricter than Tauri, that the
signed trusted comment names the announced version, so an older signed file cannot be replayed as an update. Then:
Windows runs the same installer command lines as Tauri after `prepare_install` (which stops the engine and the
built-in Tor, whose exe the installer replaces) and quits; macOS swaps the bundle (an admin prompt when
`/Applications` needs one); the AppImage is replaced by rename; deb/rpm go through `pkexec`. The new version starts
once this process has ended, with the same `--` options (`--background`).

`scripts/update-signer` signs in the exact format of `cargo tauri signer sign` (prehashed minisign, trusted comment
`timestamp:…\tfile:…\tversion:…`, base64) with `TAURI_SIGNING_PRIVATE_KEY`/`_PASSWORD`, and checks each signature
against the app's public key before the release uploads it. It reads v0.1.41's signatures (a test).

### Why not cargo-packager

It was the plan. It does not fit: its NSIS template, registry keys and WiX GUIDs differ from Tauri's, so an update
would install a second copy beside the first instead of replacing it; it has no rpm; and its updater has no install
kinds of Tauri's and no signed-version check. The pieces needed are small and Tauri's own templates are MIT/Apache, so
the release renders them and scripts the rest.

### Not yet done (owner steps)

- No Authenticode signing on Windows and no Developer ID on macOS today (neither did the Tauri releases). The
  workflow signs macOS when `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` (and for
  notarization `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`) are set.
- Updating a real Tauri install was checked by reading the updater's source and the v0.1.41 artifacts, not end to
  end. Before the cutover release: install v0.1.41 on a Windows VM (NSIS and MSI), a Mac and a Linux VM (AppImage,
  deb, rpm), point them at a test release, and update.

## Measured (2026-12-29, Windows 11, this repo's dev machine)

- Release build, idle on the first-run screen with the engine running (loopback): 0.11 s of CPU in 60 s (0.18% of
  one core), working set 218 MB and private memory 259 MB, flat across the minute (sampled every 10 s). Most of the
  baseline is the GPU renderer and driver plus the engine (iroh, MLS, stores); the UI state itself is small.
- Leak check by the OS's own count (`testing::ui::navigating_two_thousand_times_does_not_grow_process_memory`, run on
  its own through `scripts/fwtest.sh`): after a 300-navigation warm-up, 2000 more navigations across servers,
  channels with history, DMs, settings and file pages moved private memory from 77 MB to 79 MB (+1.4 MB, about
  0.7 KB per navigation, allocator noise). The test fails above 16 MB.
- Bounded caches by the app's own count (`two_hundred_navigations_keep_every_cache_within_budget`): timelines,
  drafts, server views, file catalogs, toasts and avatar bytes stay within their limits, and no video decoder thread
  runs once no call is on screen.
- Video decode per frame (release): H.264 1.2 ms at 720p, 2.9 ms at 1080p; AV1 11.4 ms and 21.6 ms.

## Tests

`iced_test` (headless, no GPU) replaces the CDP driver. Each driver section becomes a test module over the same mock
engine data. Unit tests cover every slice's `update`. The soak and budget tests above run in CI.

### Driver sections without a native test yet

The React UI's browser driver (52 sections, deleted with `ui-next`; see the inventory, 4.23) has no direct successor.
Checked against the native tests on 2026-12-29:

- **No native test** (16): previews (link preview cards and consent), nomentions, unreaddms (unread DMs on the rail),
  netlatency (title bar latency), animatedicon, decorations, volunteers (seeder call forwarding), voicestate (voice
  roster, speaking rings), memberonly (member-only history switch and warnings), filedrop, nativemenu, folderlisting,
  shortsidebar, videothumbs, invitecards, tooltips.
- **Partial** (19): core, friends, calls, startup, rail, messages, dmclose, membermenu, consistency, websitehandles,
  channelorder, callclicks, toasts, scrub, filecategories, paste, dmmentions, inbox, watching.
- **Covered** (17): markdown, serverprefs, deeplink, shell, emoticons, hideip, activebadge, oldpin, scrollback,
  disclaimer, filepages, downloadfolder, externallinks, safefiles, attachments, recovery, privacy.

## Phases

0. This doc, the inventory, `dissent-app` with engine lifecycle, the store skeleton, the engine bridge, the shell
   (server rail, channel list, read-only chat), and the headless test harness.
1. Messaging: composer, markdown, mentions, replies, edits, reactions, attachments and picture boxes, DMs, groups,
   paging, typing, unread and mentions badges.
2. Server settings, roles, invites, members, moderation; user settings pages.
3. Files/tracker, transfers, saved, contacts, recovery, onboarding, portable profiles.
4. Calls: voice, video tiles on the GPU, screen share, stream windows, call privacy.
5. OS integration, packaging and updater, prefs migration, release workflow, README; then delete `src-tauri`,
   `ui-next` and every Tauri dependency.
   Status 2026-12-29: packaging, updater, release workflow and README done, and `apps/desktop` (Tauri app and React
   UI) deleted with every Tauri dependency; see "Packaging and updates".

Each phase lands on `iced` with its tests green; main keeps shipping the Tauri app until phase 5 is done and the
cutover release is cut.
