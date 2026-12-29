# Wiring the Settings area

What the app (`app.rs`, `desktop.rs`, `views/`) must do to run `areas::settings`. The area itself only edits files under
`areas/settings/` and reads the engine and `dissent_app::Services` through `Cx`.

## State and messages

- Keep one `settings::State`, made with `settings::State::new(Hooks { set_start_at_login: os::autostart::set_start_at_login, audio: true })`.
  Tests use `Hooks::default()` (no sign-in entry, no audio devices).
- Add `Message::Settings(settings::Msg)`; route it with `with_cx` like the chat area.
- After boot (`Message::Booted` with services), send `settings::Msg::Boot`. It loads the sealed UI prefs and answers
  `Out::PrefsChanged`, so the look and scale apply before Settings is ever opened.
- Engine events: call `state.on_event(&event)`; when it returns true, run `state.flush(&cx)`.
- `subscription()`: add `state.subscription().map(Message::Settings)`. It is empty while Settings is closed; open, it
  listens for Escape, the push-to-talk binder's key, the mic levels (Voice page, while the mic runs) and the Network
  page's 15 s and 5 s refreshes.

## Opening and showing

- `Msg::Open(None)` opens at the last page (My identity the first time); `Msg::Open(Some(Page::Updates))` etc. opens a
  page. Send it for Ctrl+, , the user bar's settings button, the title bar's update reminder (`Page::Updates`) and the
  tray's settings item.
- A `dissent://link/<code>` deep link: send `Msg::DeviceLink(code)`; it opens Devices with the code in the box.
- While `state.is_open()`, draw `state.view(&cx, &kit)` as a full-window layer over the shell (it brings its own
  dialogs: the confirms and the disclaimer viewer). `view` takes the `Kit` as a second argument because `Cx` has none.
- Global shortcuts should not fire while Settings is open (Ctrl+K, Alt+arrows), as in the web UI.

## `Msg::Out(Out)`: what the app does

| Out | App action |
|---|---|
| `Closed` | Settings closed (Esc or the close button). Give focus back to the shell. |
| `Toast(text)` / `Error(text)` | Show an info / error toast. |
| `ShellChanged(view)` | `shell.json` changed: sync the tray's "Mute notifications" check (`Desktop` tray `sync_mute(view.notifications_muted)`), send the chat area `SetConvertEmoticons(!view.emoticons_as_text)`, and use `keep_running` for the close-to-tray rule. |
| `PrefsChanged(prefs)` | `kit.set_mode(if prefs.look == Look::Light { Mode::Light } else { Mode::Dark })`; window scale factor `prefs.scale_factor()` (return it from the app's `scale_factor`); density `prefs.density` to the chat timeline; `prefs.sounds` to the alerts area (enabled, per-kind switches, volume 0..100, notification content); `prefs.hardware_video` to the video hub. |
| `PushToTalk(settings)` | A new push-to-talk key: `desktop.ptt.bind(settings.ptt_binding())` first; if that fails answer `Msg::VoiceSaved(Err(reason))`. Otherwise `voice_settings::set_voice_settings(services.voice(), settings.clone())` off the UI thread, then `desktop.ptt.apply(&change)` and answer `Msg::VoiceSaved(Ok(settings))` (or `Err`). |
| `Restarted(engine)` | Identity import, device link or network save restarted the engine: replace the booted engine and generation (`services.generation()`), invalidate the store, rebuild what holds the old engine (video hub, bridge subscription), then `state.flush`. |
| `MeChanged` | Our name, avatar, banner, theme or decoration changed: invalidate the store's `me` (there is no engine event for name, banner or theme). |
| `CheckForUpdates` | Run the update check (phase 5: the updater plugin over `updates::route`), call `updates::note_check(data_dir)`, answer `Msg::UpdateChecked(Ok(Some(info)) / Ok(None) / Err(reason))`. |
| `ViewUpdate(info)` | Open the update dialog for this release (install is phase 5). |
| `OpenLink(url)` | Open an https link through the app's external-link confirm. |
| `RecoverAccount` | Open the recovery dialog that recovers a lost account (4.17). |
| `OpenRecoveryLink(link)` | Open a friend's `dissent://recover/` link in the recovery dialogs (4.17). |

## Persistence

Where each setting lives, unchanged from the Tauri app unless noted:

- Engine stores: profile (name, avatar, banner, theme, decoration), address discovery, call policy, link previews,
  friends shared, devices, guardians, inboxes and hosting, size limits, download folder.
- `dissent-app` files: `shell.json` (keep running, start at login, notifications muted, emoticons as text, photo
  details, DNS fallback; through `Services::apply_shell`, with the start-at-login hook), `audio.json` (voice settings and
  devices), `network.json` (through `Services::set_network_settings`), `website-handle.json`, `update-check.json`.
- New: `ui-prefs.bin` (`areas/settings/prefs.rs`) in the running identity's profile folder, for what the web UI kept
  in `localStorage`: `dissent.appearance.v1` (density, font scale), `dissent.sounds.v1` (sounds, volume, notification
  content), `dissent.hardwareVideo`, plus the native light or dark look. Sealed like the engine's store files:
  `DSF\x01` + the vault's `dissent/store/v1` subkey sealing postcard bytes with AAD
  `dissent/store-file/v1/ui-prefs.bin`; written via a temp file and rename. A damaged file reads as the defaults.
  It sits in the profile folder so a vault change reseals it with the store.

## Module registration

`areas/mod.rs` declares `pub mod settings;` (one line, committed with this area). Nothing else outside
`areas/settings/` was changed.
