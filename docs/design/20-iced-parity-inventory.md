# 20. Iced parity inventory: what the Tauri desktop app does today

Status: inventory, 2026-12-29, branch `main` at `5984007`. Input for replacing `apps/desktop/src-tauri` + `apps/desktop/ui-next` with a native Iced 0.14 app.

Sources read: `apps/desktop/src-tauri/src/*.rs` (9447 lines), `tauri.conf.json`, `capabilities/*.json`, `Cargo.toml`, `.github/workflows/release.yml`; `apps/desktop/ui-next/src` (lib 8507 lines, components ~134 .tsx, `mock/mock.js` 2772 lines); `ui-next/tests/driver.mjs` (6987 lines).

## 0. Numbers

| What | Count |
|---|---|
| `#[tauri::command]` registered in `lib.rs` `generate_handler!` | 311 (in 30 modules) |
| ... pure thin (parse ids, call one `Engine` method, map error to `String`) | 185 |
| ... thin plus a small translation (enum strings, base64, `for_ui`, mentions, confirmed devices) | ~85 |
| ... with real app-side logic (flagged APP LOGIC / APP STATE, plus dialogs, file IO, cpal, autostart) | ~40 |
| Registered but never invoked by the UI | 13 (list in 1.3) |
| `api.ts` wrappers never called | 5 |
| Tauri events emitted by Rust | 20 names (section 2) |
| `EngineEvent` kinds | 32 |
| Tauri plugins | 9 (+ tray, asset protocol, custom `dimg` scheme, webview zoom, overlay icon) |
| UI `localStorage` keys | 14 (section 6) |
| App-owned files in the data folder | 11 (section 6.2) |
| driver.mjs sections / static `check(` sites | 52 / 1292 (~1345 at run time, loops) |

Conventions shared by every command (port once, not 311 times):
- `engine(&state)`: clones `Engine` out of `AppState.engine: tokio::RwLock<Option<Engine>>`; `None` while an identity import / network change restarts it -> error "the engine is restarting, try again". `part6.rs` has its own copy of `engine`/`err`/`parse` (says "bad X" instead of "invalid X").
- Ids arrive as base32 strings, parsed with `FromStr` (`CommunityId`, `ChannelId`, `RootId`, `DeviceId`, `EventId`, `ConvId`, `CategoryId`). An Iced app keeps typed ids end to end and drops this layer.
- Errors are `String` (`err = to_string`). UI shows them in toasts.
- `avatar_cmds::for_ui` walks the serialized JSON and rewrites keys `avatar, icon, icon_poster, banner, banner_poster, decoration_image, decoration_poster` holding absolute paths into `dimg` URLs. Used by `me`, `user_profile`, `list_communities`, `community_view`, `list_conversations`, `list_contacts`, `avatar_decoration_recents`. Iced: call `Engine::open_picture(path)` and build `image::Handle::from_bytes`, cached.
- Pictures/binary in: base64 strings (`set_avatar`, banners, icons, decorations, `stage_pasted_file`, animated GIF+poster). Iced passes `Vec<u8>`.

App-side managed state (all must exist in the Iced app's state):

| State | File | Holds |
|---|---|---|
| `AppState { data_dir, vault: Arc<Vault>, identity: Mutex<Identity>, engine: RwLock<Option<Engine>> }` | `commands.rs` | the engine and identity; `restart_engine` swaps it |
| `Voice` | `voice.rs` | `audio.json` prefs, voice worker thread, mic test, `ptt_held` AtomicBool |
| `ShellState` | `shell_cmds.rs` | `shell.json` settings + start-at-login note |
| `LastInput(Mutex<Instant>)` | `status_cmds.rs` | auto-idle clock (10 min, checked every 15 s) |
| `deep_link::Queue { pending, ui_ready }` | `deep_link.rs` | links before the UI is ready |
| `tor::Tor` | `tor.rs` | running SOCKS bridge + arti sidecar or own Tor |
| `HandleChecks` | `website_handle_cmds.rs` | website-handle DNS check cache for this run |
| `SecretClipboard(Mutex<Option<arboard::Clipboard>>)` | `secret_clipboard.rs` | kept alive (X11 serves the selection) |
| `PendingLink(Mutex<Option<PendingDevice>>)` | `part6.rs` | new-device link request incl. secret key, memory only |
| `profile::Locked` / `Chooser` / `Refusal` / `ProfileLock` | `profile.rs` | portable passphrase gate, first-run chooser, refused second launch, `.lock` file |
| `tray::TrayMenu` | `tray.rs` | status + mute check items |
| statics `MAIN_CHANNEL`, `STREAM_WINDOW`, `JPEG_TILES`, `ENCODED_CAMERAS` | `part6.rs` | encoded-video routing (section 7) |

Startup order (`lib.rs::run` -> `setup` -> `profile::open_profile`): tracing filter `info,mainline=error,mainline::rpc=off` -> `profile::claim_early` (lock custom/installed/portable profile before any window) -> register `dimg` scheme -> single-instance + deep-link plugins (default profile only) -> other plugins -> `links::build_main_window` (main window from config with navigation/new-window guards, starts hidden) -> profile mode branch (chooser / portable locked / default: keychain vault `profile::open_vault`, `keystore::load_or_create`) -> `open_profile`: `storage::migrate_legacy`, `harden_folder`, `network::load`, `tor::proxy_for` (Tor bridge first in Tor mode), `Engine::start_with_options(identity, profiles/<root>, node_config, vault, Timings::default(), download_dir)`, `attachments::prepare_engine` (asset scope), `fake_capture` (`DISSENT_FAKE_CAPTURE`), `voice::prepare`, `restore_ptt`, `ShellState`, `set_keep_photo_metadata`, `device_conditions::watch` (60 s), `forward_events`, `forward_notification_clicks`, `start_idle_watch`, `tray::install`, `updates::start_background` (10 s, then 6 h), `attachments::install` (drag-drop), show window unless `--background` + keep_running. Exit: `RunEvent::Exit` shuts the engine down and stops Tor; refused launch keeps the loop alive until its message box closes. Fatal errors: native message box (`MessageBoxW` on Windows, `rfd` elsewhere) then exit 1.

Env vars the app reads: `DISSENT_DATA_DIR` (custom profile), `DISSENT_LOOPBACK=1` (loopback node, no relays/DHT, no update checks), `DISSENT_FAKE_CAPTURE` (`1` or `WxH`, debug or `fake-capture` feature), `DISSENT_TEST_PICK_FOLDER_FILE` (`test-folder-hook` feature), `DISSENT_ARTI` (arti path for dev), `RUST_LOG`. Cargo features: `custom-protocol`, `svt-av1`, `fake-capture`, `test-folder-hook`.

## 1. Tauri commands

Column "Engine / crate calls" lists the `dissent_core` (mostly `Engine`) methods the body calls, extracted by script from each body and checked by hand for the non-thin ones; free functions are shown with their path. "thin" = parse ids/enums, call, map error.


### 1.1 App-side logic outside commands (must be re-homed)

| Module | Lines | Logic |
|---|---|---|
| `profile.rs` | 874 | Profile modes `Default` / `Custom` (`DISSENT_DATA_DIR`) / `Installed` / `Portable` (`DissentData` beside exe + `portable`/`dissent-portable` marker) / `Undecided`; `portable-choice` file (installed, link, copy, fresh); keychain vault names (`open_vault`, legacy names); `.lock` file lock per profile; `single_instance` plugin callback (focus + forward deep links); `claim_early`; `fatal` / `show_message` native boxes; Argon2 passphrase vault + `vault.salt`; `copy_installed` (locks the installed profile, re-seals with `copy_profile`); `open_profile` (startup wiring above). |
| `network.rs` | 649 | `network.json` (`NetworkSettings`: public relays, custom relays, LAN discovery, pinned, disabled, community relays, `hide_ip`, `tor`, `tor_builtin`, `tor_socks`), validation/normalisation of relay URLs, `relay_choice`, `node_config`, `RelayStatus` merge for Settings > Network. |
| `voice.rs` | 636 | Call audio: OS thread per call, cpal mic on its own thread (5 ms pump), 20 ms / 960-sample frames to the engine, playout of engine mix, retries every 2 s, counters, `dissent://mic-level` at 20 Hz, push-to-talk state, `sync` on every `CallUpdated` (open devices only in a joined call; capture only when unmuted), `audio.json`. |
| `voice_settings.rs` | 335 | `VoiceSettings` (profile, volumes, noise suppression mode, echo cancellation + engine choice, AGC, auto sensitivity / threshold dB, push-to-talk + key) -> `ChainSettings` for `dissent-audio`; PTT accelerator parse + global shortcut (re)registration. |
| `website_handles.rs` + `_cmds.rs` | 573 | Domain handles: TXT `_dissent.<domain>` = `dissent-root=<root>` via `dissent_discovery::check_dns_handle`; staleness / due rules; IDNA; `website-handle.json`; optional Cloudflare fallback (`dns_public_fallback`). |
| `attachments.rs` | 326 | Pickers, paste staging (`<data>/pasted/<nanos>/<name>`), saved-file validation (canonicalise, must be in `saved_files()`), dangerous-file refusal, asset-protocol scope allow-list, window drag-and-drop forwarding. |
| `updates.rs` | 257 | Updater policy (no auto check while IP hidden via relays; via Tor bridge in Tor mode; remind after 14 days), background loop, `update-check.json`, install + restart. |
| `pictures.rs` | 210 | `dimg` scheme handler (`Engine::open_picture`, `Cache-Control: no-store`, 403/404). |
| `tray.rs` | 193 | Tray icon/menu, theme-following glyph, close-to-tray, one-time "still running in the tray" notification, quit. |
| `tor.rs` | 191 | Tor mode: arti sidecar (`dissent_core::TorSidecar`, program `arti[.exe]` beside the app or `DISSENT_ARTI`, folder `<profile>/tor`) or own SOCKS; `SocksBridge::follow`; `PrivacyStatus` for the indicator. |
| `links.rs` | 184 | `external_url` validator; `is_app_url` navigation guard; `build_main_window`. |
| `badge.rs` | 166 | `badge_count`; Windows overlay dot; toast-history clearing. |
| `mic_test.rs` | 165 | Settings > Voice mic test on its own thread. |
| `shell_settings.rs` / `shell_cmds.rs` | 338 | `shell.json`; autostart; photo metadata; tray mute sync. |
| `deep_link.rs` | 137 | Link acceptance (`dissent://`, <= 4096 bytes, no control chars), queue, scheme registration (release builds only). |
| `events.rs` | 134 | Event forwarding and payload translation (section 2). |
| `device_conditions.rs` | 107 | Metered network + on-battery (Windows APIs), pushed to the engine every 60 s. |
| `disclaimer.rs` | 99 | `disclaimer.json` acceptance date. |
| `status_cmds.rs` | 98 | Auto-idle watch. |
| `storage.rs` | 72 | `profiles/<root_id>/` layout, legacy migration. |

### 1.2 Commands by module (311)

#### `attachments.rs` (4)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `pick_files` | - | native multi-file dialog (plugin-dialog `blocking_pick_files`) on blocking thread; stat + `mime_guess` per file -> `PickedFile{path,name,size,mime}` |
| `stage_pasted_file` | - | base64-decodes pasted bytes, writes `<data>/pasted/<nanos>/<sanitised name>`, returns `PickedFile` |
| `reveal_attachment` | saved_files | canonicalises path, must match an engine `saved_files()` entry; opener `reveal_item_in_dir` |
| `open_attachment` | saved_files | same saved-file check; refuses executables via `dissent_core::danger_of_path`; opener `open_path` |

#### `avatar_cmds.rs` (16)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `set_avatar` | set_avatar | base64 decode (app-side `decode`) then forward |
| `clear_avatar` | clear_avatar | thin (parse ids, forward) |
| `set_profile_banner` | set_profile_banner | base64 decode |
| `set_profile_banner_preset` | set_profile_banner_preset | thin (parse ids, forward) |
| `clear_profile_banner` | clear_profile_banner | thin (parse ids, forward) |
| `set_profile_theme` | set_profile_theme | thin (parse ids, forward) |
| `clear_profile_theme` | clear_profile_theme | thin (parse ids, forward) |
| `set_avatar_decoration_builtin` | set_avatar_decoration_builtin | thin (parse ids, forward) |
| `set_avatar_decoration` | set_avatar_decoration | base64 decode |
| `avatar_decoration_recents` | recent_decorations | `for_ui` rewrites picture paths to `dimg` URLs |
| `set_avatar_decoration_recent` | set_avatar_decoration_recent | thin (parse ids, forward) |
| `clear_avatar_decoration` | clear_avatar_decoration | thin (parse ids, forward) |
| `set_community_icon` | set_community_icon | base64 decode |
| `clear_community_icon` | clear_community_icon | thin (parse ids, forward) |
| `prepare_animated_icon` | prepare_animated_icon | base64 decode in, base64 gif/poster out |
| `set_community_icon_animated` | set_community_icon_animated | base64 decode gif+poster |

#### `badge.rs` (2)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `set_unread_badge` | - | APP LOGIC: `badge_count` (sum unread, max(unread,mentions), muted -> mentions only, skip `viewing`); Windows overlay red dot RGBA 16px, else `set_badge_count` |
| `clear_message_notifications` | - | APP LOGIC: `request_user_attention(None)`; Windows: WinRT `ToastNotificationManager::History().ClearWithId(identifier)` (skipped in cargo build dirs); Linux: `remove_all_active` |

#### `commands.rs` (44)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `identity_status` | me | reads `identity.root.is_some()` from AppState |
| `identity_export_phrase` | mnemonic::export | APP LOGIC: `mnemonic::export(root)` from in-memory identity; errors if no root |
| `identity_import_phrase` | me; mnemonic::import, keystore::save | APP LOGIC: `mnemonic::import`, new `DeviceKey`, `root.certify`, `keystore::save` (vault-sealed), `restart_engine` |
| `get_network_settings` | crate::network::load | reads `network.json` (app-owned file, not engine) |
| `set_ui_zoom` | - | webview `set_zoom(scale.clamp(0.9,1.1))` - no engine |
| `set_network_settings` | crate::network::save | APP LOGIC: `network::save` (validate/normalize relays, Tor), then `restart_engine` |
| `relay_status` | joined_community_relays, hosted_relays, relay_report; crate::network::load, crate::network::status | APP LOGIC: merges `network.json` + engine relay report into `RelayStatus` (`network::status`) |
| `app_version` | - | `CARGO_PKG_VERSION` |
| `me` | me | `for_ui` (picture paths -> dimg URLs) |
| `set_display_name` | set_display_name | thin (parse ids, forward) |
| `contact_link` | contact_link | thin (parse ids, forward) |
| `add_contact` | add_contact | thin (parse ids, forward) |
| `user_profile` | user_profile_full | `for_ui` |
| `list_communities` | communities | `for_ui` |
| `set_server_order` | set_server_order | parses id list |
| `create_community` | create_community | thin (parse ids, forward) |
| `create_invite` | create_invite | thin (parse ids, forward) |
| `create_full_invite` | create_full_invite | thin (parse ids, forward) |
| `join_community` | join_community | thin (parse ids, forward) |
| `invite_preview` | invite_preview | thin (parse ids, forward) |
| `leave_community` | leave_community | thin (parse ids, forward) |
| `community_view` | community_view | `for_ui` |
| `create_channel` | create_channel | thin (parse ids, forward) |
| `moderate` | moderate | string -> `ModAction` |
| `member_only_status` | member_only_status | thin (parse ids, forward) |
| `set_member_only` | set_member_only_confirmed | `confirmed` device id list |
| `set_channel_access` | set_channel_access | `access_of`: role strings admin/moderator -> `Role`, member ids |
| `create_private_channel` | create_private_channel | `access_of` |
| `channel_access` | channel_access | thin (parse ids, forward) |
| `set_history_visibility` | set_history_visibility_confirmed | "all"/"since_join" -> `HistorySetting`; confirmed devices |
| `claim_handle` | claim_handle | thin (parse ids, forward) |
| `channel_messages` | channel_messages | thin (parse ids, forward) |
| `send_message` | send_message_with | `MentionsArg{users,everyone}` -> `Mentions` |
| `edit_message` | edit_message | thin (parse ids, forward) |
| `delete_message` | delete_message | thin (parse ids, forward) |
| `send_reply` | send_reply_with | mentions arg |
| `react` | react | thin (parse ids, forward) |
| `unreact` | unreact | thin (parse ids, forward) |
| `list_conversations` | sidebar_conversations | `for_ui` |
| `dm_messages` | dm_messages | thin (parse ids, forward) |
| `send_dm` | send_dm_with | mentions arg |
| `retry_message` | retry_message | thin (parse ids, forward) |
| `net_status` | net_status | thin (parse ids, forward) |
| `safety_number` | me; dissent_identity::safety_number | APP LOGIC: `dissent_identity::safety_number(me.root, user)` |

#### `contacts_cmds.rs` (23)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `list_contacts` | list_contacts | `for_ui` |
| `send_contact_request` | add_contact | thin (parse ids, forward) |
| `address_discovery` | address_discovery | thin (parse ids, forward) |
| `set_address_discovery` | set_address_discovery | thin (parse ids, forward) |
| `friends_shared` | friends_shared | thin (parse ids, forward) |
| `set_friends_shared` | set_friends_shared | thin (parse ids, forward) |
| `accept_contact` | accept_request | thin (parse ids, forward) |
| `decline_contact` | decline_request | thin (parse ids, forward) |
| `cancel_contact_request` | cancel_contact_request | thin (parse ids, forward) |
| `remove_contact` | remove_contact | thin (parse ids, forward) |
| `block_user` | block_user | thin (parse ids, forward) |
| `unblock_user` | unblock_user | thin (parse ids, forward) |
| `peer_contact_link` | peer_contact_link | thin (parse ids, forward) |
| `dm_policy` | dm_policy | thin (parse ids, forward) |
| `set_dm_policy` | set_dm_policy | thin (parse ids, forward) |
| `call_policy` | call_policy | thin (parse ids, forward) |
| `set_call_policy` | set_call_policy | thin (parse ids, forward) |
| `pinned_conversations` | pinned_conversations | thin (parse ids, forward) |
| `create_group` | create_group | thin (parse ids, forward) |
| `group_messages` | conversation_messages | thin (parse ids, forward) |
| `send_group_message` | send_to_conversation_with | mentions arg |
| `add_group_members` | group_add | thin (parse ids, forward) |
| `leave_group` | group_leave | thin (parse ids, forward) |

#### `conv_cmds.rs` (10)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `dm_reply` | dm_reply_with | mentions arg |
| `dm_react` | dm_react | `dm_react(.., true)` |
| `dm_unreact` | dm_react | calls `dm_react(.., false)` |
| `dm_edit` | dm_edit | thin (parse ids, forward) |
| `dm_delete` | dm_delete | thin (parse ids, forward) |
| `group_reply` | conv_reply_with | mentions arg |
| `group_react` | conv_react | `conv_react(.., true)` |
| `group_unreact` | conv_react | calls `conv_react(.., false)` |
| `group_edit` | conv_edit | thin (parse ids, forward) |
| `group_delete` | conv_delete | thin (parse ids, forward) |

#### `deep_link.rs` (1)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `take_deep_links` | - | APP STATE: drains `deep_link::Queue`, sets `ui_ready` so later links go as `dissent://deep-link` events |

#### `disclaimer.rs` (3)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `disclaimer_accepted` | - | reads `disclaimer.json` (app file) |
| `accept_disclaimer` | - | writes `disclaimer.json` {updated} |
| `quit_app` | crate::tray::quit | `tray::quit`: engine shutdown + `app.exit(0)` |

#### `inbox_cmds.rs` (6)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `inbox_settings` | inbox_stats, hosted_inboxes, inbox_notices | composes `inbox_stats`+`hosted_inboxes`+`inbox_notices` + consts MAX_INBOXES/MAX_HOSTED |
| `inbox_status` | inbox_status | thin (parse ids, forward) |
| `inbox_candidates` | inbox_candidates | thin (parse ids, forward) |
| `set_inboxes` | set_inboxes | parses device ids |
| `set_serve_inbox` | set_serve_inbox | thin (parse ids, forward) |
| `host_inbox_for` | host_inbox_for | thin (parse ids, forward) |

#### `links.rs` (1)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `open_external` | - | APP LOGIC: `links::external_url` (http/https/mailto only, no control chars/whitespace, requires `//host`), opener `open_url` |

#### `mic_test.rs` (2)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `mic_test_start` | mpsc::channel | APP LOGIC: refuses during a call; spawns `dissent-mic-test` OS thread running the call mic chain (cpal + dissent-audio), playback flag, emits `dissent://mic-level`; waits for device open |
| `mic_test_stop` | - | stops thread, releases devices |

#### `paging_cmds.rs` (3)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `channel_messages_before` | channel_messages_before | thin (parse ids, forward) |
| `dm_messages_before` | dm_messages_before | thin (parse ids, forward) |
| `group_messages_before` | group_messages_before | thin (parse ids, forward) |

#### `part6.rs` (60)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `capabilities` | - | `dissent_core::CAPABILITIES` const |
| `set_note` | set_note | "note"/"nickname" -> `NoteKind` |
| `pin_conversation` | pin_conversation | thin (parse ids, forward) |
| `mark_read` | mark_read | thin (parse ids, forward) |
| `mark_mentions_read` | mark_mentions_read | thin (parse ids, forward) |
| `pinned_messages` | pinned_messages | thin (parse ids, forward) |
| `pin_message` | pin_message | thin (parse ids, forward) |
| `mark_safety_verified` | mark_safety_verified | thin (parse ids, forward) |
| `start_call` | call_dm, call_state | `call_dm` then returns `call_state()` |
| `join_call` | join_call, call_state | + `call_state()` |
| `leave_call` | leave_call | thin (parse ids, forward) |
| `create_voice_channel` | create_voice_channel | thin (parse ids, forward) |
| `update_channel` | update_channel | visibility string -> `ChannelVisibility`; relay "automatic" -> ""; builds `ChannelPatch` |
| `delete_channel` | delete_channel | thin (parse ids, forward) |
| `reorder_channels` | reorder_channels | two id lists |
| `set_channel_layout` | set_channel_layout | thin (parse ids, forward) |
| `list_invites` | list_invites | thin (parse ids, forward) |
| `revoke_invite` | revoke_invite; dissent_core::parse_invite_id | `dissent_core::parse_invite_id` |
| `call_state` | call_state | thin (parse ids, forward) |
| `set_muted` | set_mute | thin (parse ids, forward) |
| `set_deafened` | set_deafened | thin (parse ids, forward) |
| `set_camera` | set_camera | thin (parse ids, forward) |
| `set_video_tile` | set_video_tile | thin (parse ids, forward) |
| `subscribe_encoded_video` | - | APP STATE: stores Tauri `Channel` in static `MAIN_CHANNEL`; installs `EncodedSink` routing (stream window > JPEG_TILES > ENCODED_CAMERAS > main channel); frames framed with `video_header` |
| `set_encoded_cameras` | - | static AtomicBool `ENCODED_CAMERAS` |
| `open_stream_window` | - | APP LOGIC: closes old, builds `stream` WebviewWindow `index.html?stream=<root>&name=<name>` 1280x720 min 320x180, nav guards; on Destroyed clears slot and `emit_to(main, dissent://stream-window-closed)` |
| `subscribe_stream_window` | - | stores `(root, Channel)` in static `STREAM_WINDOW`; reinstalls sink |
| `close_stream_window` | - | closes `stream` window, clears slot |
| `set_jpeg_tiles` | - | static `JPEG_TILES` list (tiles kept on JPEG previews) |
| `unsubscribe_encoded_video` | set_encoded_video_sink | clears main channel; removes engine sink unless stream window open |
| `request_video_keyframes` | request_video_keyframes | thin (parse ids, forward) |
| `set_camera_preview` | set_camera_preview | thin (parse ids, forward) |
| `set_screen_share` | set_screen_share | thin (parse ids, forward) |
| `set_screen_bitrate` | set_screen_bitrate | thin (parse ids, forward) |
| `set_screen_quality` | set_screen_quality | thin (parse ids, forward) |
| `screen_audio_available` | dissent_core::screen_audio_available | free fn |
| `set_screen_audio` | set_screen_audio | thin (parse ids, forward) |
| `set_screen_volume` | set_screen_volume | thin (parse ids, forward) |
| `share_thumbnail` | share_thumbnail | blocking grab, base64 JPEG out |
| `list_share_sources` | dissent_core::list_share_sources | free fn `dissent_core::list_share_sources` |
| `send_call_message` | send_call_message | thin (parse ids, forward) |
| `list_guardians` | guardians | thin (parse ids, forward) |
| `sign_guardians` | set_guardians | parses root ids |
| `list_devices` | devices | thin (parse ids, forward) |
| `revoke_device` | revoke_device | thin (parse ids, forward) |
| `link_device_code` | link; dissent_core::start_device_link | APP STATE: `dissent_core::start_device_link(default_device_name())` (COMPUTERNAME/HOSTNAME), keeps `PendingDevice` (secret) in `PendingLink` |
| `approve_device` | approve_device | thin (parse ids, forward) |
| `finish_device_link` | finish; keystore::save | APP LOGIC: `PendingDevice::finish(grant)`, `keystore::save`, `restart_engine` |
| `accept_call` | accept_call | thin (parse ids, forward) |
| `join_group_call` | join_group_call, call_state | + `call_state()` |
| `join_dm_call` | call_dm, call_state | `call_dm` + `call_state()` |
| `decline_call` | decline_call | thin (parse ids, forward) |
| `complete_first_run` | complete_first_run | thin (parse ids, forward) |
| `read_markers` | read_markers | thin (parse ids, forward) |
| `close_conversation` | close_conversation | thin (parse ids, forward) |
| `reopen_conversation` | reopen_conversation | thin (parse ids, forward) |
| `closed_conversations` | closed_conversations | thin (parse ids, forward) |
| `ignore_user` | ignore_user | thin (parse ids, forward) |
| `unignore_user` | unignore_user | thin (parse ids, forward) |
| `ignored_users` | ignored_users | maps RootId -> String |

#### `profile.rs` (4)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `vault_status` | - | APP LOGIC: profile mode: chooser / locked / new_profile / choice / installed_profile |
| `choose_profile` | - | APP LOGIC: writes `portable-choice` next to exe, `app.restart()` |
| `unlock_profile` | rand::random, keystore::load_or_create | APP LOGIC: portable passphrase: Argon2 `Vault::from_passphrase` + `vault.salt`; choice copy -> `copy_installed` (locks installed profile, `copy_profile` re-seal); link -> keeps vault pending; else `keystore::load_or_create` + `open_profile` |
| `finish_portable_link` | finish; keystore::save | APP LOGIC: pending vault + `PendingLink.finish(grant)`, `keystore::save`, `open_profile` |

#### `recovery_cmds.rs` (7)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `begin_recovery` | begin_recovery | thin (parse ids, forward) |
| `recovery_status` | recovery | thin (parse ids, forward) |
| `add_recovery_link` | add_recovery_link | thin (parse ids, forward) |
| `finish_recovery` | finish_recovery | thin (parse ids, forward) |
| `cancel_recovery` | cancel_recovery | thin (parse ids, forward) |
| `inspect_recovery_request` | inspect_recovery_request | thin (parse ids, forward) |
| `answer_recovery_request` | answer_recovery_request | thin (parse ids, forward) |

#### `roles_cmds.rs` (9)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `roles_view` | roles_view | thin (parse ids, forward) |
| `create_role` | create_role | thin (parse ids, forward) |
| `update_role` | update_role | thin (parse ids, forward) |
| `delete_role` | delete_role | thin (parse ids, forward) |
| `assign_role` | assign_role | thin (parse ids, forward) |
| `create_bot` | create_bot | thin (parse ids, forward) |
| `unregister_bot` | roles_view, register_bot | looks up bot name in `roles_view`, calls `register_bot(.., false)` |
| `set_custom_role_perms` | set_custom_role_perms_confirmed | confirmed devices |
| `custom_role_perms_status` | custom_role_perms_status | thin (parse ids, forward) |

#### `saved_cmds.rs` (7)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `add_bookmark` | add_bookmark | thin (parse ids, forward) |
| `remove_bookmark` | remove_bookmark | thin (parse ids, forward) |
| `list_bookmarks` | list_bookmarks | thin (parse ids, forward) |
| `add_reminder` | add_reminder | thin (parse ids, forward) |
| `list_reminders` | list_reminders | thin (parse ids, forward) |
| `remove_reminder` | remove_reminder | thin (parse ids, forward) |
| `mark_unread` | mark_unread | thin (parse ids, forward) |

#### `secret_clipboard.rs` (2)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `copy_secret` | - | APP LOGIC: arboard with exclude-from-history/cloud (Win), ConcealedType (mac), KDE password hint (Linux); clipboard handle kept alive |
| `clear_secret` | - | clears only if clipboard still holds the secret |

#### `server_prefs_cmds.rs` (3)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `get_server_prefs` | server_prefs | thin (parse ids, forward) |
| `set_server_prefs` | set_server_prefs | thin (parse ids, forward) |
| `server_alerts` | server_alerts | thin (parse ids, forward) |

#### `server_settings_cmds.rs` (15)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `rename_community` | rename_community | thin (parse ids, forward) |
| `set_community_banner` | set_community_banner | base64 decode |
| `clear_community_banner` | clear_community_banner | thin (parse ids, forward) |
| `set_community_banner_preset` | set_community_banner_preset | thin (parse ids, forward) |
| `set_community_profile` | set_community_profile | thin (parse ids, forward) |
| `prepare_animated_banner` | prepare_animated_banner | base64 decode in, base64 gif/poster out |
| `set_community_banner_animated` | set_community_banner_animated | base64 decode gif+poster |
| `set_profile_banner_animated` | set_profile_banner_animated | base64 decode gif+poster |
| `set_hosted_relays` | set_hosted_relays | thin (parse ids, forward) |
| `set_members_host_relays` | set_members_host_relays | thin (parse ids, forward) |
| `get_seeder_forwards_calls` | seeder_forwards_calls | thin (parse ids, forward) |
| `set_seeder_forwards_calls` | set_seeder_forwards_calls | thin (parse ids, forward) |
| `grant_storage` | grant_storage | thin (parse ids, forward) |
| `storage_grant_asks` | storage_grant_asks | thin (parse ids, forward) |
| `check_relay` | relay_check | thin (parse ids, forward) |

#### `shell_cmds.rs` (2)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `shell_settings` | - | reads `ShellState` (`shell.json`) |
| `set_shell_settings` | - | APP LOGIC: autostart enable/disable (refused for portable/dev), save `shell.json`, engine `set_keep_photo_metadata`, tray mute check, emits `dissent://shell-settings` |

#### `status_cmds.rs` (3)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `set_status` | set_status | parses status; touches `LastInput` |
| `get_status` | status | thin (parse ids, forward) |
| `record_activity` | set_auto_idle | touches `LastInput`; `set_auto_idle(false)`; missing engine is OK |

#### `tor.rs` (1)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `privacy_status` | network::load | APP LOGIC: Tor sidecar/bridge state + settings -> `PrivacyStatus` |

#### `tracker_cmds.rs` (34)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `files_view` | files_view | thin (parse ids, forward) |
| `create_category` | create_category | thin (parse ids, forward) |
| `update_category` | update_category | thin (parse ids, forward) |
| `delete_category` | delete_category | thin (parse ids, forward) |
| `pick_category_folder` | set_category_folder | folder dialog (`ask_folder`, test hook `DISSENT_TEST_PICK_FOLDER_FILE`) |
| `unlink_category_folder` | set_category_folder | thin (parse ids, forward) |
| `set_category_auto_import` | set_category_auto_import | thin (parse ids, forward) |
| `pick_listing_files` | allow_paths, describe_paths | file dialog, `allow_paths`, `describe_paths` |
| `scan_category_folder` | new_files_in_folder, describe_paths | `new_files_in_folder` + `describe_paths` |
| `start_file_check` | start_file_check | thin (parse ids, forward) |
| `cancel_file_check` | cancel_file_check | thin (parse ids, forward) |
| `pick_listing_folder` | allow_paths | folder dialog + `allow_paths` |
| `scan_listing_folder` | scan_folder | thin (parse ids, forward) |
| `list_folder` | list_folder | `parse_limit` |
| `folder_contents` | folder_contents | thin (parse ids, forward) |
| `download_folder` | download_folder_with | thin (parse ids, forward) |
| `folder_download_files` | folder_download_files_of | thin (parse ids, forward) |
| `relist_folder` | relist_folder | thin (parse ids, forward) |
| `plan_file_drop` | plan_file_drop | thin (parse ids, forward) |
| `list_files` | list_files_in_place, list_files | `in_place` flag picks `list_files_in_place` vs `list_files`; `parse_limit` |
| `update_listing` | update_listing | thin (parse ids, forward) |
| `remove_listing` | remove_listing | thin (parse ids, forward) |
| `download_listing` | download_listing_with | thin (parse ids, forward) |
| `listing_swarm` | listing_swarm | thin (parse ids, forward) |
| `listing_live` | listing_live | thin (parse ids, forward) |
| `set_reputation_rules` | set_reputation_rules | thin (parse ids, forward) |
| `reset_reputation` | reset_reputation | thin (parse ids, forward) |
| `seeding_view` | seeding_view | thin (parse ids, forward) |
| `set_seeding_settings` | set_seeding_settings | thin (parse ids, forward) |
| `set_seed_limit` | set_seed_limit | `parse_blob`, `parse_limit` |
| `pause_seed` | pause_seed | `parse_blob` |
| `stop_seed` | stop_seed | `parse_blob` |
| `pause_all_seeds` | pause_all_seeds | thin (parse ids, forward) |
| `set_utc_offset` | set_utc_offset_min | thin (parse ids, forward) |

#### `transfers_cmds.rs` (31)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `transfer_settings` | transfer_settings | thin (parse ids, forward) |
| `set_transfer_settings` | set_transfer_settings | thin (parse ids, forward) |
| `pick_download_dir` | transfer_settings, set_download_dir; crate::tracker_cmds::ask_folder | folder dialog then `set_download_dir(Some)` |
| `reset_download_dir` | set_download_dir | thin (parse ids, forward) |
| `store_stats` | store_stats | thin (parse ids, forward) |
| `inspect_files` | inspect_files | thin (parse ids, forward) |
| `send_files` | send_files_with_options | `to_files` (per-file scrub choice, length check), mentions, `seed` default true; then `allow_saved` asset scope |
| `send_dm_files` | send_dm_files_with | `to_files`; `allow_saved` |
| `list_transfers` | transfers | thin (parse ids, forward) |
| `download_attachment` | download_attachment_with | optional community id |
| `size_limits` | size_limits | thin (parse ids, forward) |
| `set_size_limits` | set_size_limits | thin (parse ids, forward) |
| `set_server_file_size_limit` | set_server_file_size_limit | thin (parse ids, forward) |
| `pause_transfer` | pause_transfer | thin (parse ids, forward) |
| `resume_transfer` | resume_transfer | thin (parse ids, forward) |
| `retry_transfer` | retry_transfer | thin (parse ids, forward) |
| `cancel_transfer` | cancel_transfer | thin (parse ids, forward) |
| `remove_transfer` | remove_transfer | thin (parse ids, forward) |
| `create_group_invite` | - | alias of `group_invite_link` |
| `group_invite_link` | - | alias of `create_group_invite` |
| `revoke_group_invites` | revoke_group_invites | thin (parse ids, forward) |
| `join_group_by_invite` | join_group_by_invite | thin (parse ids, forward) |
| `group_join_requests` | group_join_requests | thin (parse ids, forward) |
| `approve_group_join` | approve_group_join | thin (parse ids, forward) |
| `decline_group_join` | decline_group_join | thin (parse ids, forward) |
| `pending_group_joins` | pending_group_joins | thin (parse ids, forward) |
| `link_previews` | link_previews | thin (parse ids, forward) |
| `link_previews_blocked` | link_previews_blocked | thin (parse ids, forward) |
| `set_link_previews` | set_link_previews | thin (parse ids, forward) |
| `link_preview_prompted` | link_preview_prompted | thin (parse ids, forward) |
| `mark_link_preview_prompted` | mark_link_preview_prompted | thin (parse ids, forward) |

#### `typing_cmds.rs` (3)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `typing` | typing | `TargetArg` {kind channel|dm|group, camelCase ids} |
| `stop_typing` | stop_typing | TargetArg |
| `typing_in` | typing_in | TargetArg |

#### `updates.rs` (4)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `update_policy` | crate::network::load | APP LOGIC: `update-check.json` + hide-IP mode -> automatic/remind (14 days) |
| `check_update` | - | APP LOGIC: updater (via Tor proxy in Tor mode, refused if Tor down), notes check time |
| `open_release_page` | - | opener `open_url` GitHub releases |
| `install_update` | install, shutdown; profile::is_portable_exe, crate::tor::stop | APP LOGIC: refuses portable; download with `dissent://update-progress`; stops Tor sidecar; install; engine shutdown; `app.restart()` |

#### `voice.rs` (4)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `audio_devices` | - | APP LOGIC: cpal device enumeration (blocking) + saved prefs (`audio.json`) |
| `get_cascade_at` | - | reads `audio.json` prefs |
| `set_cascade_at` | set_cascade_at | range 3..=500, saves `audio.json`, engine `set_cascade_at` |
| `set_audio_devices` | - | saves `audio.json`; restarts voice thread (`stop`+`sync`) |

#### `voice_settings.rs` (2)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `voice_settings` | - | reads `audio.json` prefs |
| `set_voice_settings` | - | APP LOGIC: validate, clamp threshold, re-register PTT global shortcut (`move_ptt`), save `audio.json` |

#### `website_handle_cmds.rs` (5)

| Command | Engine / crate calls | Beyond thin wrapper |
|---|---|---|
| `website_handle_setup` | website_handles::load | `website-handle.json` + own root -> setup view |
| `set_website_handle` | website_handles::save | `handle_for` (IDNA punycode), saves `website-handle.json` |
| `check_website_handle` | website_handles::load | runs DNS TXT check (`_dissent.<domain>`), optional Cloudflare fallback |
| `remove_website_handle` | website_handles::load, website_handles::save | clears file + cached check |
| `website_handle_status` | - | APP LOGIC: in-memory check cache (`HandleChecks`), staleness; with `verify` spawns DNS checks, results via `dissent://website-handle` |

### 1.3 Dead or unwired commands

- Registered, never invoked from `ui-next/src` (no string literal outside `mock/`): `identity_status`, `get_cascade_at`, `set_cascade_at`, `create_group_invite` (alias of `group_invite_link`), `revoke_group_invites`, `join_group_by_invite`, `group_join_requests`, `approve_group_join`, `decline_group_join`, `pending_group_joins`, `dm_policy`, `set_dm_policy`, `closed_conversations`. The engine features behind them (group join requests, DM policy, cascade threshold) have no UI today: decide per feature whether the Iced app gets a screen or the command is dropped.
- `api.ts` wrappers that exist but are never called: `reorder_channels` (superseded by `set_channel_layout`), `add_group_members`, `read_markers`, `list_reminders`, `remove_reminder` (reminders fire but cannot be listed or removed in the UI).
- `set_ui_zoom` is missing from `mock/mock.js` (the browser preview ignores it).

## 2. Events pushed from Rust to the UI

### 2.1 Tauri event names

| Event | Emitted by | Payload | UI handler (file) -> action |
|---|---|---|---|
| `dissent://event` | `events.rs::forward_events` (every `EngineEvent` not listed below); `commands.rs::restart_engine` and broadcast `Lagged` emit `communities_changed` | translated `EngineEvent` (2.2) | `lib/events.ts startShellEvents` -> `useShell.handleEngineEvent`, `onMessageEvent` (alerts + `chat.reloadForEvent`), `onStorageAskEvent`, `onRecoveryEvent`, `onInboxEvent`; also `call-host.tsx`, `inbox-page.tsx`, `files.ts checkFiles` |
| `dissent://call-state` | `part6::emit_call_state` after every `CallUpdated` and `CallSpeaking`, and on `Lagged` | `Option<CallView>` | `handleCallEvent`; store subscribers play join/leave sounds, end outgoing ring |
| `dissent://call-ringing` | `events.rs::emit_ringing` on `IncomingCall` | `part6::ringing_payload`: `{call_id, scope: dm\|group, peer\|group_id, name, caller{root_id,display_name}, verified, in_call, total, members_in[]}` | `call-host.tsx` -> `ringIncoming` -> `IncomingCallDialog` + ringtone |
| `dissent://status-changed` | `StatusChanged` (also moves tray check marks) | `{status, until_ms}` | `applyStatus` |
| `dissent://typing-changed` | `TypingChanged` -> `typing_cmds::emit_typing` | `{target{kind,communityId,channelId\|peer\|groupId}, names: engine.typing_in}` | `applyTyping` -> `typing[typingKey]` |
| `dissent://avatar-changed` | `AvatarChanged` | `{root_id}` or `{community_id}` | `avatarChanged`: reload me, conversations, contacts, community |
| `dissent://notification-click` | notification plugin `on_action` (window unminimize/show/focus first) | `{conv}` (from notification `extra.conv`) | `reminder:<id>` -> `openReminderMessage`; else `openNotifiedConversation` |
| `dissent://deep-link` | `deep_link::offer` once UI called `take_deep_links` | `string[]` | `handleDeepLinks` |
| `dissent://external-link` | `links::ask_ui` from navigation / new-window guard | `string` URL | `installLinkGuard` -> `confirmExternalLink` |
| `dissent://files-dropped` | window `DragDrop::Drop` | `PickedFile[]` (regular files only) | `lib/chat.ts` -> `stageFiles` (if chat can attach, not on Files page) |
| `dissent://paths-dropped` | same, after `engine.allow_paths` | `PathBuf[]` incl. folders | `lib/events.ts` -> `dropOnFiles` (Files page) |
| `dissent://drag-over` / `dissent://drag-leave` | `DragDrop::Enter/Over` / `Leave`, `Drop` | `()` | drop overlays (`useFileAdds.dropOver`, `useChat.setDropping`) |
| `dissent://shell-settings` | `shell_cmds::apply` (page or tray) | `ShellView` | `useShellPrefs.apply` |
| `dissent://update-available` | background update loop | `UpdateInfo{version,current_version,date,notes,portable}` | `setUpdate` (header button) |
| `dissent://update-progress` | `install_update` download callback | `{downloaded,total}` | `update-dialog.tsx` progress bar |
| `dissent://mic-level` | voice thread / mic test, <= 20 Hz | `MicLevel{db, threshold_db}` | `voice/mic-monitor.ts` meter |
| `dissent://website-handle` | `website_handle_cmds` after a DNS check | `CheckView` | `website-handles.ts noteHandleCheck` |
| `dissent://stream-window-closed` | `emit_to("main")` when the `stream` window is destroyed | `()` | `screen-stage.tsx setPopped(null)` |
| `deep-link://new-url` | deep-link plugin (macOS) - consumed in Rust, not by the UI | `string[]` | `deep_link::offer` |
| Tauri `Channel<InvokeResponseBody>` (not an event) | `install_encoded_sink` | raw bytes, header in section 7 | `lib/webcodecs.ts`, `call/stream-window.tsx` |

Dead listener: `lib/events.ts:99` listens to `dissent://transfers`; nothing in Rust emits it (transfers arrive as `transfers_changed` + polling every 1 s).

### 2.2 `EngineEvent` (`crates/dissent-core/src/views.rs:447`, serde `tag = "kind"`, snake_case)

| Kind (fields) | Rust-side handling in `events.rs` | Reaches UI as | UI action |
|---|---|---|---|
| `communities_changed` | also sent on lag and after engine restart | as is | reload communities, `refreshUnread` |
| `avatar_changed {root_id?, community_id?}` | -> `dissent://avatar-changed` | separate event | reload profile data |
| `community_updated {community_id}` | | as is | reload open community, storage asks |
| `message {community_id, channel_id}` | | as is | unread dot (not open, not voice), `alertForChannelMessage` (sound + OS notification), `clearMentions` if viewing, reload channel |
| `messages_changed {community_id, channel_id}` | | as is | reload open channel |
| `dm {peer}` | | as is | load conversations, unread, `alertForDm`, reload |
| `dm_changed {peer}` | | as is | reload if open |
| `group {group_id}` | | as is | load conversations, unread, `alertForGroup`, reload |
| `conversation_changed {id}` | TRANSLATED: looks up `engine.conversations()`; kind `dm` -> `{kind:"dm", peer}`, else `{kind:"group", group_id}` | `dm` / `group` | handled like `dm` / `group` (alert path runs; `firstAlert` dedupes by newest message id) |
| `group_join_request {conversation, user}` | | as is | NOT handled |
| `transfers_changed` | first `attachments::allow_saved(saved_files())` (asset scope) | as is | reload transfers; reload conversation showing a file in progress |
| `file_check {job, path, done, total, result?}` / `file_check_done {job}` | | as is | `files.ts checkFiles` progress |
| `attachment_changed {message_id, attachment_id}` | | as is | reload open conversation |
| `attachment_progress {message_id, attachment_id, progress}` | | as is | update in place |
| `recovery_changed` | | as is | `loadRecovery` |
| `contact_request {user}`, `contacts_changed` | TRANSLATED -> `{kind:"contacts"}` | `contacts` | load contacts |
| `identity_changed {user, reason}` | | as is | NOT handled (key-change banner comes from views) |
| `call_updated` | then `emit_call_state` + `voice::sync` (open/close devices) | as is + `call-state` | via `call-state` |
| `incoming_call {call_id, from, scope, conv?}` | first `emit_ringing` | as is + `call-ringing` | via `call-ringing` |
| `call_missed {call_id, from}`, `call_answered_elsewhere {call_id}` | | as is | `dismissRinging` |
| `status_changed {status, until_ms}` | tray check marks; -> `dissent://status-changed` | separate event | `applyStatus` |
| `presence_changed {user}` | TRANSLATED -> `{kind:"presence"}` (user dropped) | `presence` | reload conversations + open community |
| `typing_changed {target}` | -> `dissent://typing-changed` with names | separate event | typing row |
| `video_frame {sender, root_id, screen, av1, width, height, jpeg(base64)}` | | as is | `videoFrames[root or root:screen]` JPEG tile |
| `reminder_due {reminder}` | | as is | toast with Jump + OS notification |
| `net_latency {dht_ms?, relay_ms?}` | | as is | title-bar network line |
| `storage_grant_asked {community_id, community_name, root_id, display_name}` | | as is | toast + `loadStorageAsks` |
| `call_speaking` | then `emit_call_state` (no device sync) | as is + `call-state` | speaking rings via `call-state` |
| `inbox_host_changed {root_id, display_name, device_id, on}` | | as is | toast + Inbox page reload |

Iced: subscribe to the engine's `broadcast::Receiver<EngineEvent>` directly as an `iced::Subscription`; handle `Lagged` as "reload everything + call state + voice sync"; keep the call-state/voice-sync side effects and the `allow_saved` step only if an image cache needs it.

## 3. Tauri plugins and Tauri-only features

Config: `tauri.conf.json` (identifier `chat.dissent.desktop`, `withGlobalTauri: true`, CSP `default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' data: blob: asset: http://asset.localhost dimg: http://dimg.localhost`, `bundle.active: false` locally). Capabilities: `default` (window `main`: `core:default`, `updater:default`, `process:allow-restart`, `dialog:allow-open`, `notification:default`, `global-shortcut:default`, window minimize / toggle-maximize / close / start-dragging / is-maximized / is-minimized / is-focused / set-fullscreen / set-always-on-top), `stream` (window `stream`: set-fullscreen, set-always-on-top).

| Feature | Crate / config | Where and how | Iced replacement notes |
|---|---|---|---|
| Updater | `tauri-plugin-updater`; conf `plugins.updater.pubkey` (minisign), endpoint `https://github.com/Kaakati/dissent/releases/latest/download/latest.json`, `windows.installMode: passive`; release CI sets `createUpdaterArtifacts` + `TAURI_SIGNING_PRIVATE_KEY` | `updates.rs`: `app.updater()` or `updater_builder().proxy(tor)`; `check`, `download(progress)`, `install`, `app.restart()`; background loop 10 s / 6 h, skipped when IP hidden via relays, debug, loopback | Need own updater: fetch `latest.json`, verify minisign signature with the same pubkey (or keep format for continuity), download through the Tor bridge when in Tor mode, run NSIS/MSI passive installer / replace .app / AppImage, restart. Installers themselves are built by `tauri-action` today. |
| Process | `tauri-plugin-process` | `process:allow-restart` capability only; restarts done in Rust via `app.restart()` (`choose_profile`, `install_update`) | `std::process::Command` self-relaunch. |
| Dialog | `tauri-plugin-dialog` | `attachments::pick_files` (multi file), `tracker_cmds::ask_folder` (folder; test hook), `pick_listing_files`, `pick_download_dir`, `pick_category_folder`, `pick_listing_folder` | `rfd` (already a non-Windows dep). |
| Opener | `tauri-plugin-opener` | `open_external` (`open_url`, http/https/mailto only), `open_release_page`, `open_attachment` (`open_path`), `reveal_attachment` (`reveal_item_in_dir`) | `open` / `opener` crate; reveal-in-folder per OS. |
| Notification | `tauri-plugin-notification` (notify-rust / WinRT) | UI invokes `plugin:notification\|notify {title, body, extra:{conv}}` (`lib/osnotify.ts`); Rust: tray notice (`tray.rs`), `on_action` click -> focus + `dissent://notification-click` (`events.rs`), `remove_all_active` on Linux (`badge.rs`) | `notify-rust` (Linux/macOS), WinRT toasts with activation on Windows (AUMID registration needed for clicks and for `ClearWithId`). Click-to-open is Windows-only while on screen today. |
| Global shortcut | `tauri-plugin-global-shortcut` | Push-to-talk only: `voice_settings::move_ptt` registers the accelerator (e.g. `Control+KeyV`); handler `voice::on_shortcut` sets `ptt_held` on press/release | `global-hotkey` crate (same author family as Tauri's); needs press AND release events. |
| Single instance | `tauri-plugin-single-instance` (default profile only) | `profile::single_instance`: focus main window, forward `dissent://` args to `deep_link::offer`; plus own `.lock` file per profile | Own IPC (named pipe / local socket) to hand argv to the running copy; keep the `.lock`. |
| Deep link | `tauri-plugin-deep-link`; conf `plugins.deep-link.desktop.schemes: ["dissent"]`; `Info.plist` | `deep_link::start`: `register_all()` (release builds), `get_current()` (Windows/Linux argv), listen `deep-link://new-url` (macOS Apple Event) | Windows: registry `HKCU\Software\Classes\dissent`; Linux: `.desktop` `MimeType=x-scheme-handler/dissent`; macOS: `CFBundleURLTypes` + Apple Event handler (winit does not expose open-URL; needs objc glue). |
| Autostart | `tauri-plugin-autostart` (`MacosLauncher::LaunchAgent`, arg `--background`) | `shell_cmds::set_start_at_login` (`enable`/`disable`); only Default profile; launch with `--background` stays in tray when keep_running | `auto-launch` crate with the same arg. |
| Tray | `tauri` feature `tray-icon`, `image-png` | `tray.rs`: icon `icons/tray@2x.png` / `tray-dark@2x.png` by theme (template on macOS), tooltip, menu Open Dissent / Status (Online, Idle, Do Not Disturb, Invisible; check items) / Mute notifications (check) / Quit Dissent; left click shows window; `ThemeChanged` swaps glyph | `tray-icon` + `muda` crates (what Tauri uses), on the main thread with the winit loop; Iced 0.14 has no built-in tray. |
| Close-to-tray | window `CloseRequested` -> `prevent_close` | hide when keep_running, else `tray::quit` | `iced::window::close_requests()` subscription + `window::change_mode(Hidden)`; `exit_on_close_request: false`. |
| Asset protocol | conf `assetProtocol.enable: true, scope: []`; tauri feature `protocol-asset` | Allow-list per saved download (`attachments::allow_saved`, on startup, on `transfers_changed`, after sends); UI `convertFileSrc(path)` for downloaded pictures in `chat/attachments.tsx` | Not needed: read the file in Rust (only paths in `saved_files()`), decode with `image`. |
| Custom URI scheme `dimg` | `register_asynchronous_uri_scheme_protocol` | `pictures.rs`: sealed avatars/icons/banners/thumbnails/link-preview pictures via `Engine::open_picture`, `no-store` | Call `open_picture` directly; in-memory LRU of decoded handles; keep plaintext off disk. |
| Webview zoom | `Webview::set_zoom` | `set_ui_zoom(scale.clamp(0.9,1.1))` from `lib/appearance.ts` (90/100/110) | `iced` `scale_factor`. |
| Badge / overlay icon | `WebviewWindow::set_overlay_icon` (Windows, 16 px red dot `#E5484D`), `set_badge_count` (macOS/Linux) | `badge.rs` | Windows: `ITaskbarList3::SetOverlayIcon` via `windows` crate on the winit HWND; macOS: `NSApp.dockTile.badgeLabel`; Linux: Unity LauncherEntry D-Bus (best effort). |
| Attention / toast clear | `request_user_attention(None)`; WinRT `ToastNotificationManager::History().ClearWithId` | `clear_message_notifications` on window focus | `winit` `request_user_attention`; WinRT call kept. |
| Clipboard | `arboard` (not a Tauri plugin) | `secret_clipboard.rs` (history/cloud exclusion); ordinary copies are web `navigator.clipboard` | `arboard` for both; Iced `clipboard::write` lacks the privacy marks. |
| Window chrome | conf `decorations: false`, `shadow: true`, 1100x720, `visible: false`, `create: false` | custom title bar (`shell/titlebar.tsx`): drag region, min / max-restore / close, double-click maximise | Iced `window::Settings { decorations: false }` + `window::drag`, `minimize`, `maximize`/`toggle_maximize`; Windows snap layouts need care. |
| Fullscreen / always-on-top | window plugin via `invoke('plugin:window\|set_fullscreen'...)` | screen stage (main) and stream pop-out | `window::change_mode(Fullscreen)`, `window::change_level(AlwaysOnTop)`. |
| Multiple webviews | `WebviewWindowBuilder` label `stream` | `open_stream_window` | Iced 0.14 multi-window (`iced::daemon`, `window::open`). |
| Navigation / popup guards | `on_navigation(is_app_url)`, `on_new_window -> Deny` | main and stream windows | Not applicable (no webview); keep `external_url` validation before opening links. |
| externalBin arti sidecar | release CI only: `bundle.externalBin: ["binaries/arti"]` injected by `release.yml` after `scripts/build-arti.sh`; not in `tauri.conf.json` | `tor.rs::arti_program` looks for `arti[.exe]` beside the app exe (or `DISSENT_ARTI`); `dissent_core::TorSidecar` runs it; stopped before installing an update and on exit | Packaging must still place `arti` beside the exe in every installer (cargo-packager / cargo-bundle / WiX / NSIS) and in the portable zip. |
| Window state persistence | none (no window-state plugin) | - | optional |
| Release bundling | `tauri-action`, NSIS/MSI, dmg/app, AppImage/deb/rpm, `latest.json` | `.github/workflows/release.yml` | Biggest non-UI port item: replace bundler + updater artifact generation. |


## 4. Screens and areas

Paths relative to `ui-next/src`. `lib/api.ts` (467 lines, 250 wrappers) names each wrapper as the camelCase of its command (`api.fooBar` -> `foo_bar`); every response passes `pictureUrls` + `noteImages`. Four modules call `invoke` with their own wrapper names: `lib/files.ts` (`filesApi`, `seedingApi`), `lib/limits.ts` (`limitsApi`), `lib/roles.ts` (`rolesApi`). Commands below are snake_case.

Feature flags (`lib/features.ts`, from the `capabilities` command, i.e. `dissent_core::CAPABILITIES`): groups, contacts, calls, guardians, transfers, multi_source, offline_delivery, embeds, key_change, safety, devices, pins, notes, mute, onboarding, topics, close_dm, ignore, status, avatars, mentions, server_prefs, private_channels, member_only, channel_order, channel_categories, dm_mentions. A surface whose flag is absent is hidden. Iced: read `CAPABILITIES` directly or drop the gating.

### 4.1 Boot, gate, disclaimer, onboarding

| Area | Features | Files | Lib | Commands |
|---|---|---|---|---|
| Boot | appearance/zoom; link guard + context-menu guard; `?stream=` renders only StreamWindow; vault gate; capabilities; App; shell events; disclaimer -> `boot` -> `loadStatus` -> first run; auto-idle activity (<= every 30 s) | `main.tsx`, `App.tsx` | store.ts (`boot`), events.ts, disclaimer.ts, features.ts | `vault_status`, `capabilities`, `me`, `list_communities`, `list_conversations`, `community_view`, `list_contacts`, `ignored_users`, `list_transfers`, `call_state`, `get_status`, `app_version`, `take_deep_links`, `record_activity` |
| Gate (portable) | chooser: use this computer's profile / link as new device / copy profile into portable folder / start fresh or restore; passphrase create+repeat / unlock (min 8, strength hint); link screen (copy code, paste grant, Finish linking); not dismissable | `startup/gate.tsx` | passphrase.ts, clipboard.ts | `choose_profile`, `unlock_profile`, `link_device_code`, `finish_portable_link` |
| Disclaimer | first-launch gate: summary, full text scroll box, "I have read and accept", Continue / Quit; Esc/outside ignored; re-shown when bundled `DISCLAIMER.md` "Last updated:" differs; read-only from About | `startup/disclaimer.tsx` | disclaimer.ts | `disclaimer_accepted`, `accept_disclaimer`, `quit_app` |
| Onboarding | stepper: 1 display name, 2 save recovery phrase (24 words, Copy, "I wrote these words down"), 3 join or add contact; Restore from phrase; "Continue and recover with guardians" | `startup/onboarding.tsx` | store.ts (`startFirstRun`, `finishFirstRun`, `restoreIdentity`), clipboard.ts | `identity_export_phrase`, `identity_import_phrase`, `complete_first_run`, `copy_secret`, `clear_secret` |

### 4.2 App shell

| Area | Features | Files | Lib | Commands |
|---|---|---|---|---|
| Layout | titlebar + grid (rail, sidebar, main, right); user bar floats over rail+sidebar; right mode none/members/wide/profile; full-page overlays Settings, ChannelSettings, ServerSettings; hosts EmojiPicker, Onboarding, Disclaimer, Dialog, Call, ContextMenu, ProfileCard, QuickSwitcher, KeyboardShortcuts, Toaster | `App.tsx`, `shell/main-area.tsx`, `shell/right-panel.tsx` | store.ts | - |
| Main routing | page `transfers` / `contacts` (Friends) / `saved` / `files`; call board (`call`/`lobby`); chat; EmptyPane; header extras TransfersTabs / FriendsTabs / FilesTabs; PrivacyIndicator, UpdateReminderButton, UpdateButton | `App.tsx`, `call/call-mode.ts` | store.ts, calls.ts | - |
| History | Back/Forward stacks (max 50) over places (home, page, server, dm, group); replays not recorded | `lib/store.ts` (`navigate`, `travel`) | store.ts | - |
| Titlebar | 30 px drag region; Back (Alt+Left) / Forward (Alt+Right) with history tooltip; context label; network line; "Mock backend" badge; min, max/restore (double-click), close | `shell/titlebar.tsx` | store.ts | window API |
| Network line | dot; nodes, peers, relay host, DHT/relay latency; drops parts by `FIT_STEPS` to fit; tooltip; hidden while backend silent | `network/net-status.tsx`, `network/format.ts` | dials.ts | `net_status` (15 s), `net_latency` event |
| Privacy indicator | shield while Hide my IP (relays/Tor); red when Tor unreachable; opens Settings > Network | `shell/privacy-indicator.tsx` | store.ts | `privacy_status` (polled) |
| Update | header button; reminder after 14 days unchecked while IP hidden | `settings/update-dialog.tsx`, `settings/update-reminder.tsx` | store.ts | `check_update`, `update_policy`, `install_update`, `open_release_page` |

### 4.3 Server rail
- Home button (DM unread badges, "More unread conversations"); server buttons (icon or initials on id hue, animated icon -> poster when unfocused, active pill, unread dot, mention count, muted); "+" Add a Server.
- Reorder: pointer drag, Alt+Shift+Up/Down on focused server; optimistic, rollback on failure.
- Right-click / Shift+F10 -> server menu (4.20).
- Files `shell/server-rail.tsx`, `menus/server-rail-menu.tsx`; lib store.ts (`moveServer`), server-prefs.ts, mutes.ts, images.ts, banners.ts, target.ts; commands `set_server_order`, `get_server_prefs`.

### 4.4 Sidebar

| Part | Features | Files | Lib | Commands |
|---|---|---|---|---|
| Home sidebar | "Find or start a conversation" (switcher); Friends (request badge), Invite links, Transfers (active badge), Saved Messages; Direct Messages header + New conversation menu (Add contact, Create a group); Pinned section; DM/group rows (avatar / GroupAvatar, presence, unread dot/count, mentions, muted); row menu | `shell/sidebar.tsx`, `shell/sidebar-rows.tsx`, `menus/conversation-menu.tsx` | store.ts, mutes.ts, unread.ts | `list_conversations`, `reopen_conversation` |
| Server sidebar | header (banner, boost label, options button); Invite people, Files, Transfers; channel tree | `shell/sidebar.tsx`, `menus/server-menu.tsx` | store.ts, banners.ts, boosts.ts | - |
| Channel tree | uncategorised + categories (collapse per device); text rows (unread, mentions, lock, muted); voice rows with members (Muted, Deafened, LIVE); pointer drag of channels/categories; Alt+Shift+Up/Down moves row; voice click joins; menus; "No channels yet." | `shell/channel-tree.tsx` (587) | channel-layout.ts, calls.ts, server-prefs.ts, mutes.ts, menu.ts | `set_channel_layout`, `join_call` |
| User bar | avatar+name+status; menu: Edit Profile, status (Online, Idle, DND, Invisible x 15 min, 1 h, 8 h, 24 h, 3 days, Forever); mic toggle + input chevron; deafen + output chevron; Settings; Disconnect in a call | `shell/user-bar.tsx`, `voice/voice-menus.tsx` | store.ts, voice.ts | `set_status`, `set_muted`, `set_deafened`, `leave_call`, `audio_devices`, `set_audio_devices`, `voice_settings` |
| Voice menus | input/output device radios (system default + devices); input profile (Standard, Voice Isolation, Studio, Custom); volume slider; Voice Settings link | `voice/voice-menus.tsx` | voice.ts | `audio_devices`, `set_audio_devices`, `set_voice_settings` |

### 4.5 Chat

| Part | Features | Files | Lib | Commands |
|---|---|---|---|---|
| View model | normalises channel/DM/group messages; title fallback name -> opened name -> short address | `chat/use-chat-view.ts` (206) | chat.ts, store.ts | `channel_messages`, `dm_messages`, `group_messages` |
| Header | #channel + topic / person + Verified / group + members; Members only marker; DM voice + video call, add friends to group, profile toggle; group More; member list toggle; Pinned popover (jump); client-side search (Esc clears) | `chat/chat-header.tsx` | chat.ts, calls.ts, right.ts, menu.ts | `pinned_messages`, `start_call`, `join_group_call`, `set_camera` |
| Message list | day dividers; "New messages" line; grouping by author within 7 min (not across replies/system); welcome block; key-change banner; age gate; "No matches"; older paging; skeletons; scroll anchoring (ResizeObserver); at-latest tracking; Up/Down, R reply, Menu/Shift+F10 | `chat/message-list.tsx`, `chat/chat-notices.tsx`, `chat/parts.tsx` | chat.ts, viewing.ts, unread.ts | `*_messages_before`, `mark_read`, `mark_mentions_read` |
| Message row | avatar/time gutter; author (profile card) + time; website-handle mark; markdown with mention pills, search highlights, spoilers; reply ref (jump); attachments; embeds; invite cards; message links; reactions; hover actions (react, reply, edit, delete with Shift skip-confirm, more); inline editor; failed send + Retry; system/notice rows; ignored collapsed ("click to show") | `chat/message-row.tsx`, `chat/markdown.tsx`, `chat/message-link.tsx` | chat-actions.ts, mentions.ts, markdown.ts, code-highlight.ts, emoticons.ts, website-handles.ts | `edit_message`, `dm_edit`, `group_edit`, `delete_message`, `dm_delete`, `group_delete`, `retry_message`, `website_handle_status` |
| Composer | auto-grow; Enter send / Shift+Enter newline; text restored on failure; reply bar (Esc); @ autocomplete incl. @everyone; emoticon conversion; Ctrl+B/I/U, Ctrl+Shift+X; paste files (<= 256 MiB); staged chips + Remove details toggle; "+" menu (Upload, Copy contact link, Create invite); emoji button; one-time link-preview prompt; typing signals | `chat/composer.tsx` (357), `chat/mention-list.tsx`, `chat/scrub-toggle.tsx` | chat-actions.ts, typing.ts, mentions.ts, emoticons.ts, attachments.ts, scrub.ts, limits.ts, clipboard.ts | `send_message`, `send_dm`, `send_group_message`, `send_reply`, `dm_reply`, `group_reply`, `send_files`, `send_dm_files`, `pick_files`, `stage_pasted_file`, `inspect_files`, `typing`, `stop_typing`, `link_previews`, `set_link_previews`, `link_preview_prompted`, `mark_link_preview_prompted`, `contact_link`, `create_invite` |
| Typing row | fixed height, 1-4 names then "and N more" | `chat/typing-row.tsx` | typing-words.ts | `typing_in`; typing-changed event |
| Attachments | cards (glyph, size, E2E badge); pictures in boxes of four; Download / Open / Show in folder; pause/cancel; Retry; "Waiting for a source"; fingerprint note; danger note; "Cannot show this picture here"; Download all; card opens file-detail panel | `chat/attachments.tsx` (369) | chat-actions.ts, transfers.ts, attachments.ts, right.ts, pictures.ts | `download_attachment`, `open_attachment`, `reveal_attachment`, `pause_transfer`, `cancel_transfer` |
| Reactions | pills with count + mine; who-reacted tooltip; + picker; local quick-reaction counts | `chat/reactions.tsx`, `chat/emoji-picker.tsx` | chat-actions.ts, emoji.ts, quick-reactions.ts | `react`, `unreact`, `dm_react`, `dm_unreact`, `group_react`, `group_unreact` |
| Emoji picker | curated grid (32), search, arrows, Enter, Esc | `chat/emoji-picker.tsx` | emoji.ts | - |
| Embeds | sender-supplied fields only; local image; client never fetches | `chat/embeds.tsx` | - | - |
| Invite cards | `dissent://invite` in messages; "Show preview"; ServerCard + Join | `chat/invite-card.tsx`, `server-card.tsx` | actions.ts | `invite_preview`, `join_community` |
| Pins | Pin/Unpin (menu, per device); header list | `chat/message-menu.ts`, `chat/chat-header.tsx` | - | `pin_message`, `pinned_messages` |
| Forward | pick DM/group/channel; sent as quote; no attachments | `chat/forward-dialog.tsx` | chat-actions.ts | `community_view`, `send_message`, `send_dm`, `send_group_message` |
| Jump | open place, poll <= 4 s for the message, scroll | `chat/jump.ts` | chat.ts, osnotify.ts | - |
| Drop overlay | drag files onto chat -> stage or Share dialog | `chat/chat-body.tsx` (`ChatOverlay`) | chat.ts | files-dropped / drag events |
| Notices | Welcome; KeyChangeBanner (Compare); AgeGate (per device); EmptyPane | `chat/chat-notices.tsx` | chat.ts | - |

### 4.6 DMs and groups
- DM: chat as 4.5; Esc -> Friends; profile panel (banner, 80 px avatar + presence, name, tag, mutual friends/servers, Member Since, Request pending, More, View Full Profile). Files `dm/dm-panel.tsx`, `profile/mutual-*.tsx`; lib right.ts; `user_profile`.
- Group: title + members; right column members (Creator badge, Relay host), Copy group invite link, Leave group. `right/right-column.tsx`; `group_messages`, `send_group_message`, `group_invite_link`, `leave_group`.
- New group dialog: >= 3 contacts (chips, search, paste address), name, member count. `dialogs/new-group-dialog.tsx`; `create_group`.

### 4.7 Friends / contacts (Home default page)

| Part | Features | Files | Commands |
|---|---|---|---|
| Tabs | Online, All, Pending (count), Blocked (when any); Add Friend | `friends/friends-page.tsx` (`FriendsTabs`), `friends/friends-state.ts` | - |
| Body | search; friend rows (presence, name, tag, status/call line, Message, More); request rows (Accept, Ignore / Cancel); blocked rows (Unblock); "It's quiet for now" | `friends/friends-page.tsx`, `friends/friend-rows.tsx` | `accept_contact`, `decline_contact`, `cancel_contact_request`, `unblock_user`, `reopen_conversation` |
| Add Friend | paste address or contact link; Send Friend Request; Copy contact link | `friends/add-friend.tsx` (address.ts) | `send_contact_request`, `contact_link` |
| Active Now aside | friends up or in calls (wide right column) | `friends/friends-page.tsx` (`FriendsAside`) | - |

### 4.8 Saved
- Saved page: bookmarks newest first as read-only rows, Jump, Remove, "No saved messages". `saved/saved-page.tsx`; saved.ts; `list_bookmarks`, `remove_bookmark`, plus message loads to resolve.
- Message menu: Bookmark / Remove Bookmark; Create Reminder (20 min, 1 h, 3 h, Tomorrow 9:00); Mark Unread. `add_bookmark`, `remove_bookmark`, `add_reminder`, `mark_unread`.
- `reminder_due` -> toast + OS notification with Jump (`chat/jump.ts reminderFired`). No reminders list UI.

### 4.9 Calls

| Part | Features | Files | Lib | Commands |
|---|---|---|---|---|
| Call mode | board `call` / `lobby` / none | `call/call-mode.ts` | calls.ts | - |
| Call host | ringing listener, join/leave sounds, incoming dialog | `call/call-host.tsx` | calls.ts, sounds.ts | call-ringing |
| Incoming | Answer, Answer with video, Decline; start muted; quick replies ("Can't talk?"); E2E + verified marks; Enter answers, Esc declines | `call/incoming.tsx` | calls.ts | `accept_call`, `decline_call`, `call_state`, `send_dm`, `send_group_message` |
| Lobby | "Call in progress" + Join; self preview; mic meter (getUserMedia!); mic/speaker selects; route note; roster In / Not in the call | `call/lobby.tsx` (372) | calls.ts, voice.ts | `audio_devices`, `set_audio_devices`, `set_camera_preview`, `join_dm_call`, `join_group_call`, `set_muted` |
| Call body | header, route banner, participant grid (fitTiles) with speaking rings, video tiles (JPEG or WebCodecs); mute, deafen, camera, Share screen (disabled under Tor), Stream settings, Stop streaming, Leave; "Paused to save bandwidth" | `call/call-body.tsx` (534) | store.ts, webcodecs.ts, video-decoders.ts | `set_muted`, `set_deafened`, `set_camera`, `set_screen_share`, `leave_call`, `set_video_tile`, `subscribe_encoded_video`, `unsubscribe_encoded_video`, `set_encoded_cameras`, `set_jpeg_tiles`, `request_video_keyframes` |
| Call details (right) | Route, Backup, Forwarded by, Quality, Encryption, What the forwarder sees | `call/call-body.tsx` (`CallDetails`) | - | - |
| DM/group call split | stage over chat; drag divider (Up/Down/Home/End, double-click reset); collapse; persisted | `call/dm-call-split.tsx` | - | - |
| Screen stage | main sharer + strip; pick sharer; fullscreen (button/double-click, Esc); always-on-top; per-sharer volume 0-200%; "Open in its own window" / "Bring it back" | `call/screen-stage.tsx` (320) | webcodecs.ts | `open_stream_window`, `close_stream_window`, `set_screen_volume`, window plugin; stream-window-closed |
| Share dialog | source tabs (displays/windows) with thumbnails; computer sound; quality preset, resolution, fps, bitrate (custom); Go Live; Change / Done while live | `call/share-dialog.tsx` (295) | share-settings.ts | `list_share_sources`, `share_thumbnail`, `screen_audio_available`, `set_screen_audio`, `set_screen_quality`, `set_screen_bitrate`, `set_screen_share` |
| Stream window | separate window (`?stream=`), own decoder, fullscreen, pin on top, Esc | `call/stream-window.tsx` | video-decoders.ts | `subscribe_stream_window`, `set_video_tile`, `request_video_keyframes` |
| Starting calls | DM header, conversation menu, full profile | - | calls.ts | `start_call`, `join_group_call`, `set_camera`, `send_call_message` |

### 4.10 Files / tracker (per server)

| Part | Features | Files | Commands |
|---|---|---|---|
| Tabs | Browse, My seeding, Uploads (counts) | `files/files-page.tsx` (656) | `files_view` |
| Browse | filters category/type/tag/health; search; sortable table (Name, Category, Size, Seeders, Leechers, Completed, Added, Uploader); pager (15/25/50/75); Your standing; Add files, Add folder, Scan folder, New category; "Create the first category" | `files/files-page.tsx` | `files_view`, `scan_category_folder` |
| File page | breadcrumb, details, integrity, tags, Edit tags/description, Remove listing, download, folder contents, swarm | `files/files-page.tsx` (`FilePage`), `files/swarm-panel.tsx`, `files/folder-contents.tsx` | `download_listing`, `download_folder`, `remove_listing`, `update_listing`, `listing_swarm`, `listing_live`, `folder_contents`, `folder_download_files` |
| Swarm | piece grid; holders (Has, Level, Speed); adaptive polling | `files/swarm-panel.tsx` | `listing_swarm`, `listing_live` |
| Folder contents | tree + search; "Can run code"; per-file progress (1 s poll) | `files/folder-contents.tsx` | `folder_contents`, `folder_download_files`, `listing_live` |
| Add files | rows with background fingerprint check (`file_check` events); tags, category, description; keep seeding after one copy | `files/add-files-dialog.tsx` | `pick_listing_files`, `scan_category_folder`, `start_file_check`, `cancel_file_check`, `list_files` |
| Add folder | scan result, exclusions with reasons, category, tag, per-file tick, one folder or separate files | `files/add-folder-dialog.tsx` | `pick_listing_folder`, `scan_listing_folder`, `list_folder` |
| Drop adds | overlay "Drop to add to this server"; background listing by type; tray above toasts; summary toast with Undo; edit-listing dialog | `files/file-adds.tsx` (379) | `plan_file_drop`, `list_files`, `files_view`, `remove_listing`, `update_listing`, `seeding_view`, `stop_seed`; paths-dropped |
| My seeding | status, uploaded, ratio, per-file limit, pause, stop, relist; pause all; speed limits, uploads at once, alternative schedule (days/hours), unmetered only, pause on battery | `files/seeding-panel.tsx` | `seeding_view`, `pause_seed`, `stop_seed`, `pause_all_seeds`, `set_seed_limit`, `set_seeding_settings`, `set_utc_offset`, `relist_folder`, `files_view` |

### 4.11 Transfers page
- Tabs Active / Completed / Failed; rows File, Direction, Route, Shared in, Progress, Actions (Pause, Resume, Cancel, Retry, Show in folder, Remove). `transfers/transfers-page.tsx`, `transfers/progress.tsx`, `transfers/format.ts`; transfers.ts, store.ts (1 s polling while active); `list_transfers`, `pause_transfer`, `resume_transfer`, `cancel_transfer`, `retry_transfer`, `remove_transfer`, `reveal_attachment`.
- Storage aside: store meter (shared, downloaded, partial); auto-accept up to 25/50/100 MB / Always ask; download folder Change / Reset. `transfers/store-meter.tsx`, `transfers/download-folder.tsx`; `store_stats`, `transfer_settings`, `set_transfer_settings`, `pick_download_dir`, `reset_download_dir`.
- File-detail panel: progress, sources, verified pieces, fingerprint, encryption, path, speed, ETA, Pause/Cancel; direct-device variant. `right/file-detail-panel.tsx`, `transfers/file-detail.tsx`.

### 4.12 Right column (`right/right-column.tsx useRightColumn`)
Priority: call details -> lobby roster -> file detail -> Friends Active Now -> server members -> group members -> DM profile -> none.
- Server members grouped by role (Owner, Admins, Moderators, custom), role colours, Relay host badge, profile card; menu Profile, Message, Verify safety number, Ban/Unban, Grant/Revoke Moderator/Admin (`profile/member-actions.ts` mirrors `dissent-events` rank rules). `user_profile`, `moderate`, `reopen_conversation`.

### 4.13 Profile surfaces
- Profile card: banner (profile theme gradient), avatar + decoration, name, tag, website handle, status, mutuals, actions; Esc/outside closes. `profile/profile-card.tsx`, `profile/use-user-profile.ts`, `profile/banner.ts`, `website-handle.tsx`, `user-avatar.tsx`, `decoration-overlay.tsx`; profiles.ts, profile-theme.ts.
- Full profile dialog: badges, Member Since, mutual servers/friends, handles, address + QR, safety number; Message, Call, Copy contact link, Verify. `profile/full-profile.tsx`, `address-card.tsx`, `dialogs/qr-code.tsx`; qr.ts; `user_profile`, `contact_link`, `start_call`, `join_group_call`.

### 4.14 Server settings (full-page overlay, Esc closes, unsaved bar shakes)

| Section | Features | Commands |
|---|---|---|
| Server Profile | name; icon (Change/Remove, applies at once); banner (10 presets, 16:9 crop upload, animated GIF); description; traits; live ServerCard preview; history visibility (All / After join, gated on old clients); Save / Reset | `rename_community`, `set_community_banner`, `set_community_banner_preset`, `set_community_banner_animated`, `clear_community_banner`, `set_community_profile`, `set_community_icon`, `set_community_icon_animated`, `clear_community_icon`, `prepare_animated_icon`, `prepare_animated_banner`, `set_history_visibility` |
| Privacy | hide server details from non-members (old-app gate: Check again, Turn on anyway); seeder may forward calls | `member_only_status`, `set_member_only`, `get_seeder_forwards_calls`, `set_seeder_forwards_calls` |
| Boosts | level; relay hosts; Publish / Withdraw my relay; members can host relays | `set_hosted_relays`, `set_members_host_relays` |
| Files | categories (name, linked folder + auto-import, who can add, visible to, allowed types, default tags, ratio / seed hours); reputation rules; server file size limit | `create_category`, `update_category`, `delete_category`, `pick_category_folder`, `unlink_category_folder`, `set_category_auto_import`, `set_reputation_rules`, `reset_reputation`, `set_server_file_size_limit` |
| Members | members; seeders (Grant / Withdraw storage, "asks" badge) | `grant_storage`, `storage_grant_asks` |
| Roles | custom roles (name, colour, position, 11 perms), assign, delete; bots (Add, token copied once, unregister); "Roles grant permissions" gate | `roles_view`, `create_role`, `update_role`, `delete_role`, `assign_role`, `create_bot`, `unregister_bot`, `set_custom_role_perms`, `custom_role_perms_status` |
| Invites | list + Revoke | `list_invites`, `revoke_invite` |
| Bans | list + Unban | `moderate` |

Files `server-settings/server-settings.tsx` (743), `files-section.tsx` (435), `roles-section.tsx` (426), `banner-picker.tsx`, `settings/avatar-editor.tsx`; lib actions.ts, gate.ts, storage-asks.ts, roles.ts, files.ts, limits.ts, banners.ts, boosts.ts.

### 4.15 Channel settings (overlay)
Overview (name, slowmode, age-restricted / spoiler visibility; voice: bitrate, user limit, relay automatic or server relay; Delete Channel); Permissions (Private switch, role/member picker; owner+admins always); Invites (Revoke, Create); Save/Reset; Esc. `channel-settings/channel-settings.tsx` (440), `access-picker.tsx`. `update_channel`, `delete_channel`, `channel_access`, `set_channel_access`, `list_invites`, `revoke_invite`, `create_invite`.

### 4.16 User settings (full page, searchable nav, Esc, Ctrl/Cmd+,)

| Page | Features | Commands |
|---|---|---|
| My identity (`account`) | avatar crop editor (pan, zoom, rotate, keys; animated GIF); decoration (None, built-ins, recents, upload); banner; profile theme; display name; user + device addresses (copy, QR); website handle (set up, check, remove, use as handle in servers); recovery phrase show/copy; import phrase | `set_avatar`, `clear_avatar`, `set_display_name`, `set_profile_banner*`, `clear_profile_banner`, `set_profile_theme`, `clear_profile_theme`, `avatar_decoration_recents`, `set_avatar_decoration*`, `clear_avatar_decoration`, `website_handle_*`, `claim_handle`, `identity_export_phrase`, `identity_import_phrase`, `prepare_animated_banner` |
| Recovery (`guardians`) | guardians (add), threshold, Sign and save; Recover with guardians; Help a friend recover | `list_guardians`, `sign_guardians`, `list_contacts` |
| Devices | list + Remove; approve a new device (paste code, copy grant); link this device | `list_devices`, `revoke_device`, `link_device_code`, `approve_device`, `finish_device_link` |
| Contacts & privacy (`profile`) | add by address; who can call (Everyone / Friends / No one); share friends list; link previews; strip photo metadata default; public DNS fallback; profile card preview | `address_discovery`, `set_address_discovery`, `call_policy`, `set_call_policy`, `friends_shared`, `set_friends_shared`, `link_previews`, `set_link_previews`, `link_previews_blocked`, `shell_settings`, `set_shell_settings` |
| Offline delivery | inboxes + live status; candidates (Use as inbox); add by id; hold own mail; hold for friends; notices | `inbox_settings`, `inbox_status`, `inbox_candidates`, `set_inboxes`, `set_serve_inbox`, `host_inbox_for`, `list_contacts` |
| Appearance | density, font scale (90/100/110), convert emoticons; Window: keep running when closed, open at sign-in | `shell_settings`, `set_shell_settings`, `set_ui_zoom` |
| Notifications & sounds | sounds on; message / call / ringtone; desktop notifications (mute); content (Sender and message / Sender only / Nothing); volume | `set_shell_settings`; rest localStorage |
| Voice | devices + volumes; mic test meter; profile; sensitivity auto/threshold; push to talk key binder; custom: noise suppression, echo cancellation (+ engine Standard / WebRTC AEC3), AGC; hardware video decoding toggle | `audio_devices`, `set_audio_devices`, `voice_settings`, `set_voice_settings`, `mic_test_start`, `mic_test_stop`, `set_encoded_cameras`; mic-level |
| Downloads | folder; size limits 1 MB-1 TB | `transfer_settings`, `pick_download_dir`, `reset_download_dir`, `size_limits`, `set_size_limits` |
| Network | status grid (15 s); relays (source, latency, home, pin, disable); community relays; public n0 relays; custom relays; LAN; Hide my IP (Off / relays / Tor; built-in or own SOCKS); host a relay (Check, Publish); Save restarts engine | `get_network_settings`, `set_network_settings`, `net_status`, `relay_status`, `check_relay`, `set_hosted_relays` |
| Updates | version, check, view update, licences | `app_version`, `check_update`, `install_update`, `open_release_page` |
| About | version, Legal (disclaimer read-only), update reminder | - |

### 4.17 Recovery dialogs
Recover (lost device): begin, recovery link + code per guardian (QR), paste guardian links, Finish / Cancel. Approve (guardian): inspect request, type code read aloud, Approve / Decline; opened from `dissent://recover|approve|guardians/`. `recovery/recovery-dialogs.tsx` (401); recovery.ts; `begin_recovery`, `recovery_status`, `add_recovery_link`, `finish_recovery`, `cancel_recovery`, `inspect_recovery_request`, `answer_recovery_request`.

### 4.18 Dialogs (`dialogs/dialog-host.tsx` + `lib/dialog.ts openDialog/confirm`)

| Dialog | Features | File | Commands |
|---|---|---|---|
| Server | Create (then name + icon) / Join by invite | `dialogs/server-dialog.tsx` | `create_community`, `set_community_icon`, `join_community` |
| Create Channel | Text / Voice; name cleaning; Private + picker | `dialogs/create-channel-dialog.tsx` | `create_channel`, `create_voice_channel`, `create_private_channel` |
| Category create/rename/delete | 64 chars | `dialogs/category-dialogs.tsx` | `set_channel_layout` |
| Invite / contact link | link on open, Copy, QR, "Copy full link (older versions)", address | `dialogs/invite-dialogs.tsx`, `link-dialog.tsx`, `qr-code.tsx` | `create_invite`, `create_full_invite`, `contact_link`, `group_invite_link` |
| Deep-link confirm | invite preview -> Join / Open; contact -> safety number, Send request / Message | `dialogs/deep-link-dialog.tsx` | `invite_preview`, `join_community`, `user_profile`, `safety_number`, `send_contact_request` |
| External link | Open / Copy / Cancel; warning when label names another host; hidden-IP note | `dialogs/external-link.tsx` | `open_external`, `get_network_settings` |
| File send (Share) | channel (seeder copy option) or DM; message; per-file Remove details; 10 GB cap | `dialogs/file-send-dialog.tsx` | `send_files`, `send_dm_files`, `inspect_files`, `me` |
| Quick switcher (Ctrl/Cmd+K) | servers, channels, groups, DMs; prefix > word start > substring; unread marks | `dialogs/quick-switcher.tsx` | `community_view`, `reopen_conversation` |
| Safety number | 12 groups of 5 digits; key-changed banner; They match / Not now | `dialogs/safety-dialog.tsx` | `safety_number`, `mark_safety_verified` |
| Server icon | change (crop) / remove | `dialogs/server-icon-dialog.tsx` | `set_community_icon`, `set_community_icon_animated`, `clear_community_icon` |
| Small | claim handle; note / nickname; add contact | `dialogs/small-dialogs.tsx` | `claim_handle`, `set_note`, `add_contact` |
| Update | notes; Update and restart / Later; portable -> download page | `settings/update-dialog.tsx` | `install_update`, `open_release_page` |
| Image editor | pan, zoom, rotate, reset | `settings/avatar-editor.tsx` | `prepare_animated_icon`, `prepare_animated_banner` |
| Also | forward (4.5), share screen (4.9), files dialogs (4.10), recovery (4.17), disclaimer (4.1), new group (4.6) | | |

### 4.19 Toasts, notifications, badge, sounds
- Toaster bottom right; kinds error/info; actions (Undo, Jump); 4.5 s default; FileAddsTray above. `toaster.tsx`, toasts.ts.
- OS notifications in background only (alerts.ts, osnotify.ts; `plugin:notification|notify`, `server_alerts`); click -> conversation.
- Badge (badge.ts -> `set_unread_badge`, `clear_message_notifications`).
- Sounds (sounds.ts, sound-settings.ts); no alert while viewing (viewing.ts).
- Native context-menu guard: Copy for selected text only (native-menu.ts).

### 4.20 Menus (`lib/menu.ts` model; `menus/context-menu-host.tsx`, `menus/menu-items.tsx`: item, submenu, radio, checkbox, slider, header, quick-emoji row, separator)

| Menu | Items | File | Commands |
|---|---|---|---|
| Server | Mark As Read; Invite; Mute (15 min, 1 h, 3 h, 8 h, 24 h, until turned back on) / Unmute; Notification Settings (All, @mentions, Nothing; Suppress @everyone); Hide Muted Channels; Server Settings submenu (Server Profile, Privacy, Boosts, Members + asks badge, Invites, Bans); Create Channel; Create Category; Server Icon; Claim Handle; Copy Server Address; Leave Server (not owner) | `menus/server-rail-menu.tsx`, `menus/server-menu.tsx` | `mark_read`, `mark_mentions_read`, `community_view`, `get_server_prefs`, `set_server_prefs`, `leave_community`, `storage_grant_asks` |
| Channel row | Move Up/Down; Move to Category; Create invite; Edit Channel; mute | `shell/channel-tree.tsx` | `set_channel_layout` |
| Category header | Create Channel; Create Category; Rename; Move Up/Down; Delete | `shell/channel-tree.tsx` | `set_channel_layout` |
| Channel list background | Create Channel; Create Category; Invite; Hide Muted Channels | `menus/server-rail-menu.tsx` | - |
| Conversation | Mark as read; favourite; Profile; Start a call; Compare safety number; Add note; Set nickname; Copy contact link; Copy user address; Close DM; Invite to server; Mute (15 min, 1 h, 8 h, until) / Unmute; Remove contact; Ignore / Unignore; Block; group: Copy invite link, Leave | `menus/conversation-menu.tsx` | `mark_read`, `pin_conversation`, `start_call`, `join_group_call`, `set_note`, `peer_contact_link`, `close_conversation`, `create_invite`, `send_dm`, `remove_contact`, `ignore_user`, `unignore_user`, `block_user`, `group_invite_link`, `leave_group` |
| Message | quick reactions + More; Add Reaction; Edit; Reply; Forward; Copy Text; Pin/Unpin; Bookmark; Create Reminder; Mark Unread; Copy Message Link; Speak Message (speechSynthesis); Delete (Shift skips confirm); Copy invite link; Copy message ID | `chat/message-menu.ts` | `pin_message`, `add_bookmark`, `remove_bookmark`, `add_reminder`, `mark_unread`, delete/react |
| Member | Profile, Message, Verify, Ban/Unban, Moderator, Admin | `right/right-column.tsx` | `moderate` |
| User bar, Mic/Output, Composer +, header pinned / group More | see 4.4, 4.5 | | |

### 4.21 Keyboard shortcuts

| Keys | Action | Where |
|---|---|---|
| Ctrl/Cmd+K | quick switcher | `keyboard-shortcuts.tsx` |
| Ctrl/Cmd+, | Settings | `keyboard-shortcuts.tsx` |
| Alt+Up / Alt+Down | previous / next channel or conversation | `keyboard-shortcuts.tsx` |
| Alt+Shift+Up / Down | previous / next unread; on focused server/channel row: move it | `keyboard-shortcuts.tsx`, `shell/server-rail.tsx`, `shell/channel-tree.tsx` |
| Up / Down on rail | move focus | `keyboard-shortcuts.tsx` (`onRailKey`) |
| Esc in DM/group | Friends | `keyboard-shortcuts.tsx` |
| Alt+Left / Alt+Right | Back / Forward | `shell/titlebar.tsx` |
| Enter / Shift+Enter | send / newline | `chat/composer.tsx` |
| Ctrl/Cmd+B, I, U, Ctrl/Cmd+Shift+X | `**`, `*`, `__`, `~~` wrap | `chat/composer.tsx` |
| Up/Down, Enter/Tab, Esc | mention list | `chat/composer.tsx` |
| Esc | cancel reply | `chat/composer.tsx` |
| Up/Down, R, Menu / Shift+F10 | message nav, reply, menu | `chat/message-list.tsx` |
| Enter / Esc | inline edit save / cancel | `chat/message-row.tsx` |
| Enter / Space | activate row, spoiler | `chat/message-row.tsx`, `chat/parts.tsx`, `chat/markdown.tsx` |
| Esc | clear header search | `chat/chat-header.tsx` |
| Arrows, Enter, Esc | emoji picker | `chat/emoji-picker.tsx` |
| Enter, Space, Down | open server menu button | `menus/server-menu.tsx` |
| Left / Right | menu slider | `menus/menu-items.tsx` |
| Esc | close Settings / Server / Channel settings (capture), profile card, fullscreen | respective files |
| Enter / Esc | answer / decline call | `call/incoming.tsx` |
| Up/Down/Home/End | resize call split | `call/dm-call-split.tsx` |
| Arrows (Shift x4), + =, - _, R, Enter | image editor | `settings/avatar-editor.tsx` |
| any combo / Esc | bind PTT key / cancel | `settings/voice-page.tsx`, `voice/accelerator.ts` |
| Enter | submit single-field dialogs | dialogs, `friends/add-friend.tsx`, `settings/account-page.tsx` |
| Enter | open file page | `files/files-page.tsx` |
| Double-click titlebar | maximise / restore | `shell/titlebar.tsx` |
| PTT accelerator (global, OS-wide) | push to talk while held | Rust `voice::on_shortcut` |

### 4.22 Deep links (`lib/deep-link.ts`)
`dissent://invite/` -> invite dialog; `contact/` -> contact dialog; `message/` -> jump; `recover/`, `approve/`, `guardians/` -> recovery dialogs; `link/` -> Settings > Devices with code; else toast "refused". Nothing acts without confirmation.

### 4.23 driver.mjs sections (run order; static `check(` call sites; `SECTIONS=a,b` env runs a subset)

| Section | Checks | Section | Checks | Section | Checks |
|---|---|---|---|---|---|
| core | 245 | shell | 13 | filepages | 17 |
| friends | 88 | emoticons | 12 | downloadfolder | 12 |
| calls | 152 | websitehandles | 31 | folderlisting | 19 |
| startup | 62 | volunteers | 17 | filecategories | 10 |
| rail | 7 | voicestate | 18 | externallinks | 23 |
| previews | 9 | hideip | 16 | shortsidebar | 5 |
| markdown | 27 | activebadge | 14 | videothumbs | 8 |
| messages | 41 | channelorder | 37 | safefiles | 9 |
| nomentions | 3 | memberonly | 27 | paste | 16 |
| serverprefs | 15 | callclicks | 13 | dmmentions | 16 |
| unreaddms | 9 | filedrop | 41 | invitecards | 10 |
| dmclose | 18 | oldpin | 4 | attachments | 18 |
| deeplink | 21 | toasts | 6 | recovery | 18 |
| netlatency | 11 | scrollback | 6 | tooltips | 21 |
| animatedicon | 6 | disclaimer | 13 | privacy | 17 |
| membermenu | 14 | nativemenu | 6 | inbox | 19 |
| consistency | 15 | scrub | 12 | watching | 7 |
| decorations | 15 | | | | |

Total 1289 in sections (1292 file-wide; loops make ~1345 at run time). The driver runs the Vite dev server with `mock/mock.js` in headless Edge over CDP (`tests/cdp.mjs`, DevTools Input domain: real key/mouse events); it never touches the Rust backend, and none of it carries over to Iced. The mock is the executable spec of every command's shape. Re-express the behaviours as Iced `Simulator`/model tests plus `dissent-core` tests.


## 5. Logic in TypeScript that must be ported to Rust

`lib/` = 8507 lines. `mock/mock.js` (2772) is not ported but is the reference for every response shape. Drop: `utils.ts` (Tailwind `cn`), `tauri.ts`, `mock.ts`, `virtual-decorations.d.ts`. `types.ts` (898) becomes serde types, mostly already in `dissent_core` views.

### 5.1 `lib/*.ts`

| File | Lines | What it does / port note |
|---|---|---|
| `store.ts` | 852 | Main shell store (zustand `useShell`): route (`home`/`server`), community, channelId, voiceChannelId, peer, group, page, `unread: Set`, back/forward stacks, call, voiceConnection, transfers + rates, `videoFrames` (JPEG by `root` / `root:screen`), typing, status, update/updateDismissed, netLatency, pendingDeviceLink, onboarding, titleOverride. Optimistic rail order + channel layout with rollback; call toggles via `pendingCall`/`overPending`; `leaveCall` ignores late updates 2 s; pinned conversations first; `refreshUnread` walks every text channel (`channel_messages(...,1)`) and conversation `last_ms` vs `seenMs`; transfers polled 1 s while active; `handleEngineEvent`, `handleCallEvent`, `applyStatus`, `applyTyping`, `avatarChanged`; keys `channelKey`, `convKey`, `typingKey`. -> Iced app state + `update`. |
| `api.ts` | 467 | `invoke` wrappers, `pictureUrls`, `noteImages`, `listenTo`/`onEngineEvent`. -> direct `Engine` calls via `Task::perform`. |
| `chat.ts` | 462 | Open-conversation store: paging `MSG_LIMIT=200`, `loadOlder`, `reloadOpen` (merge newest page under loaded scroll-back), `widenHistoryTo` <= `HISTORY_CAP=3200`; DM with pending messages re-read every 5 s; `markOpenRead`, `readIfViewing`, `catchUpOpen`; `reloadForEvent`; `attachmentProgress` in place; drag/drop staging; age gate (`ageKey`, `rememberAge`); `clearMentions`. |
| `markdown.ts` | 365 | Discord markdown -> data (never HTML): em, strong, underline, strike, spoiler, inline code, masked link, bare URL, escapes; blocks para, h1-3, `-#` subtext, quotes (`>`, `>>>`), nested lists, fenced code + lang; LRU 500; `markdownPlain`, `wrapSelection`, `safeHref` (http/https), `mismatchedHost`. Port 1:1 (pure); 27 driver checks in `markdown` section are the spec. |
| `actions.ts` | 371 | Engine call + store refresh + toast on failure for servers, channels, icons, banners, profiles, handles, contacts. |
| `files.ts` | 453 | Tracker types, `filesApi`/`seedingApi`, `checkFiles` (subscribes `file_check`/`file_check_done`, buffers events before job id, cancel), `useFiles`, `tileStyle` (oklch hue by kind), `formatLevel`, `limitLabel`. |
| `chat-actions.ts` | 228 | send/reply/edit/delete, `toggleReaction`, `sendFiles` (scrub flags), `pickFiles`, `pastedName` (`pasted-image-YYYYMMDD-HHMMSS.png`), `stagePasted` (<= 256 MiB, base64), `downloadAttachment`, `downloadAll` (one over-limit question per batch), `retryMessage`, open/reveal. |
| `qr.ts` | 278 | Own QR encoder (byte mode, ECC M, versions 1-5, mask scoring); `qrMatrix`, `qrSvg`. -> `qrcode` crate. |
| `video-decoders.ts` | 205 | `EncodedTiles`, `parsePacket` (5.2). |
| `address.ts` | 192 | bech32m addresses (HRP `dsu`/`dss`/`dsd`), base32, `shortAddress` (8+6), search/match, `parseAddressInput`. Mirrors `dissent-identity/src/address.rs`: reuse Rust. |
| `calls.ts` | 183 | `openVoiceChannel` (optimistic joining, one join at a time), `joinLiveCall`, `startConversationCall` (outgoing ring when nobody joined), video variant, `acceptIncoming` (muted option), `declineIncoming`, `replyAndDecline`, `sendCallMessage`; stores `useCallRoom`, `useIncoming` (one ringing call), `useLobby`; `watchCallSounds`, `watchLobbyDismissal`. |
| `webcodecs.ts` | 146 | WebCodecs pipeline (5.2). |
| `channel-layout.ts` | 138 | Pure layout editing: `VIRTUAL_TEXT`/`VIRTUAL_VOICE`, `layoutOf`, `toPayload`, `flatten`, `placeOf`, `withoutChannel`, `moveChannel`, `moveCategory`, `stepChannel` (crosses category bounds), `stepCategory`, add/rename/delete category. |
| `sounds.ts` | 129 | 4 clips (section 7.4); 2 s gap; ringtone loop capped 46 s; DND silences all but ring; `callChanged` join/leave by participant set diff. |
| `mentions.ts` | 127 | `activeMention(text, caret)`, `candidatesFor` (match > online > name; excludes banned + self; `@everyone` by permission; 8 rows), `splitMentions` (word boundaries), `mentionText`, `mentionArg`, `picksInText`. |
| `alerts.ts` | 123 | `shouldAlert` (muted unless mention, own, ignored, DND, closed never alert), `firstAlert` (500-entry dedupe), `alertForChannelMessage` (newest message + `server_alerts`, skip voice), `alertForDm`, `alertForGroup` (skip system lines), `openNotifiedConversation` (`ch:`/`dm:`/`group:` keys). |
| `limits.ts` | 116 | Size limits MB/GB/TB, 1 MB..1 TB, default 10 GB; `parseLimit`, `useUploadLimit` (min of own + server), `downloadWithin` (catches `over_download_limit`, asks, retries with force). |
| `code-highlight.ts` | 109 | highlight.js lazy; 19 grammars (js, ts, rust, python, go, java, c, cpp, csharp, json, yaml, ini, bash, shell, sql, xml, css, diff, markdown) + aliases (toml->ini, sh/zsh/console->bash, html/svg->xml); `parseHighlighted` -> `CodeNode` tree of `hljs-*` spans. -> `syntect` (or iced's `highlighter`); class -> colour map must be rebuilt. |
| `emoticons.ts` | 103 | 24 emoticons longest-first; `protectedRanges` (code, links); `isListNumber` (`8) `); `convertWhileTyping` (on whitespace insertion only); `convertEmoticons(keepEscapes)`. |
| `website-handles.ts` | 101 | Batch 50 ms; re-ask after 30 s; re-verify every 5 min; read/verify queues; `dissent://website-handle`. |
| `saved.ts` | 95 | `refOf`, `sameMessage`, save/unsave, `setReminder`, `markUnreadFrom` (optimistic dot); `reminderChoices` (+20 min, +1 h, +3 h, tomorrow 09:00 local). |
| `profile-theme.ts` | 93 | Two RGB triples; WCAG luminance/contrast; `readableStop` binary search (12 steps) until contrast >= 4.6 vs `#e4e6ea`; gradient, ring, edge colours. |
| `server-prefs.ts` | 93 | Per-server mute/notify cache; `MUTED_FOREVER = 2^63`; timer re-reads at expiry (cap 2^31-1 ms); `muteSubtitle`, `notifyLabel`; optimistic update. |
| `attachments.ts` | 85 | `formatSize`, `formatRate`, `extOf`, `isImage` (no SVG), `isVideo`, `iconFor`, `transferText`, `guessMime`, `DANGER_TEXT`, `MAX_FILE_BYTES` = 1 TiB. |
| `transfers.ts` | 82 | Transfer actions, download folder pick/reset, `setAutoAccept`. |
| `menu.ts` | 81 | Context-menu model (item, submenu, radio, checkbox, slider, header, quick-emoji row, sep); `openContextMenu(x, y, items, {placeAbove})`. Iced has no context menu: build an overlay widget. |
| `banners.ts` | 79 | 10 preset gradients; poster frame while unfocused / reduced motion; `draftUrlOf` (magic sniff PNG/GIF/JPEG/WebP). |
| `dialog.ts` | 79 | Dialog stack, single `confirm()` promise, focus return. |
| `osnotify.ts` | 76 | Truncate 140; one per conversation per 5 s; content `both`/`sender`/`none`; `windowInBackground`. |
| `badge.ts` | 75 | `badgeSources` (conversations + server mentions), `syncBadge` (dedupe by JSON), focus/blur/visibility -> `catchUpOpen` + `clear_message_notifications`. Count in Rust `badge.rs`. |
| `voice.ts` | 75 | Voice settings store, 150 ms debounced serialized save, revert on error; `PROFILES`; `systemLabel` ("Windows Default" by UA). |
| `shell-prefs.ts` | 70 | Mirror of `shell.json`. |
| `decorations.ts` | 69 | Built-ins from `decorations.json` (`virtual:decorations`), uploaded via `dimg`; `stillOf` first frame via canvas; 2 MiB cap. |
| `clipboard.ts` | 66 | `copyText`; `copySecret` + clear after 60 s. |
| `deep-link.ts` | 66 | Route `invite/`, `contact/`, `message/`, `recover/`, `approve/`, `guardians/`, `link/`. |
| `disclaimer.ts` | 66 | Parse bundled `DISCLAIMER.md` into blocks, `Last updated:` date. |
| `roles.ts` | 66 | `PERM_LABELS` (11), `rolesApi`. |
| `images.ts` | 57 | `noteImages` (root_id/peer -> avatar+decoration; id -> icon/poster), preloads; `imageOf`, `iconSrc`. -> picture cache. |
| `scrub.ts` | 55 | `inspectFiles`, `choiceOf`, `resolveScrub` (asks per unscrubbable file). |
| `share-settings.ts` | 54 | Height 0/720/1080/1440, fps 15/30/60, kbps 1500-6000 step 250; presets. |
| `time.ts` | 52 | en-US: `dayLabel` (Today / Yesterday / weekday date / with year), `clockLabel` (12 h, strips U+202F), `stampLabel` (MM/DD/YYYY h:mm AM). -> `chrono` / `time` + local tz. |
| `mutes.ts` | 52 | Local conversation mutes with lazy expiry. |
| `sound-settings.ts` | 45 | Sound settings + migration (`both` without `contentChosen` -> `sender`). |
| `recovery.ts` | 44 | `useRecovery`, `codeDigits`, `progressText`. |
| `gate.ts` | 44 | Old-client gate text ("A, B and 3 others"), `confirmGate`. |
| `unread.ts` | 42 | Seen markers, monotonic. |
| `appearance.ts` | 41 | Density cozy/compact, scale 90/100/110 -> `set_ui_zoom`. |
| `right.ts` | 40 | membersOpen, profileOpen (persisted), fileDetail. |
| `quick-reactions.ts` | 40 | Top-4 used reactions, defaults 😆👍💡✅. |
| `native-menu.ts` | 39 | Webview context-menu suppression; drop. |
| `typing.ts` | 36 | `typing` at most every 3 s per target; `stop_typing` when empty/sent. |
| `pictures.ts` | 36 | `pictureSrc` (`convertFileSrc(path,'dimg')`), `pictureUrls`. Drop. |
| `storage-asks.ts` | 35 | Storage grant asks per server. |
| `toasts.ts` | 35 | Queue, 4.5 s, actions. |
| `identity.ts` | 30 | `hueOf` (FNV-1a + murmur finaliser mod 360), `hueBackground` (`oklch(48% 0.14 h)`), `initials`, `plural`. Iced has no oklch: convert to sRGB. |
| `emoji.ts` | 28 | 32 emoji + search words, shortcodes. |
| `features.ts` | 25 | 27 capability names. |
| `viewing.ts` | 22 | `viewing(key)` = open + at bottom + page focused. |
| `text.ts` | 18 | `linkParts` (http(s) URLs). |
| `typing-words.ts` | 17 | `typingParts`. |
| `target.ts` | 16 | `openedTarget` keys. |
| `dials.ts` | 14 | `formatDials`. |
| `inbox-notices.ts` | 14 | `inboxNoticeText`. |
| `passphrase.ts` | 13 | `MIN_PASSPHRASE=8`, `strengthHint`. |
| `boosts.ts` | 10 | `boostLabel`, `videoLabel` ("1080p30"). |
| `profiles.ts` | 9 | Profile reload counter. |

### 5.2 Video: `lib/webcodecs.ts` (146) + `lib/video-decoders.ts` (205)

- Transport: `new __TAURI__.core.Channel<ArrayBuffer>()` -> `subscribe_encoded_video {channel}` (main) or `subscribe_stream_window {rootId, channel}` (pop-out); `unsubscribe_encoded_video`.
- Packet (`part6::video_header` / `parsePacket`, LE): `[0]` version 1, `[1]` flags (1 keyframe, 2 screen, 4 AV1), `[2..6]` u32 frame id, `[6..8]` u16 root len, root UTF-8, bitstream.
- Codecs: H.264 `avc1.42E033` (probe `VideoDecoder.isConfigSupported`), AV1 `av01.0.13M.08`. One decoder per tile key (`root` / `root:screen`). Keyframe (re)configures with `optimizeForLatency`; delta without decoder -> keyframe request. Timestamp = frameId x 1000.
- `request_video_keyframes` throttled 1 s; sent at start, on fallback, when pop-out opens.
- JPEG fallback per root: > 3 decoder errors in 10 s, or nothing drawn 3 s after a keyframe -> `set_jpeg_tiles(roots)` + keyframe request; `resetForCall` -> `set_jpeg_tiles([])`.
- Render: `VideoFrame` -> `drawImage` on tile canvas sized to display size; frame always closed.
- Screens always use this path when supported; cameras only with `dissent.hardwareVideo='1'` (`set_encoded_cameras`). Otherwise `video_frame` events carry base64 JPEG previews, drawn via `createImageBitmap`.
- `useTileWidth` -> `set_video_tile(rootId, screen, cssWidth x dpr)` (0 on unmount) for forwarder layer choice; pop-out reports `innerWidth x dpr`.
- Iced port: decode in Rust (`dissent-video`: rav1d AV1, OpenH264 H.264) to RGBA/YUV, render via `iced::widget::image::Handle::from_rgba` (per-frame texture upload; 1080p60 screen share = ~500 MB/s of RGBA uploads) or a custom `shader` widget with YUV planes. The Tauri Channel, the JPEG preview path (`VideoFrame` events + `set_jpeg_tiles`) and the encoded-sink routing statics become unnecessary; keep keyframe-request and tile-width policies.
- Finding to verify: `part6.rs` `video_header()` already appends `frame.payload`, and `install_encoded_sink`'s `framed()` appends `frame.payload` again, so every packet carries the bitstream twice; `parsePacket` hands both copies to the decoder as one chunk.

### 5.3 Browser media APIs

| Use | Where | Rust equivalent today |
|---|---|---|
| `getUserMedia({audio:true})` + `AudioContext` + `AnalyserNode` (fftSize 256) | `call/lobby.tsx:238-280` `useMicMeter` (only getUserMedia in the app) | Yes: `mic_test_start` + `dissent://mic-level` (`voice/mic-monitor.ts`, dBFS -80..-10, silent after 400 ms). Port lobby meter to that. |
| `getDisplayMedia`, `enumerateDevices` | none | `list_share_sources`, `share_thumbnail`, `audio_devices` (cpal). |
| Camera | none in JS | `set_camera_preview`; self frames as `video_frame` JPEG. |
| `new Audio()` | `lib/sounds.ts` | none: needs `rodio` or a cpal output path. |
| `speechSynthesis` | `chat/message-menu.ts` (Speak Message) | none: `tts` crate or drop. |
| `requestFullscreen` | `call/screen-stage.tsx` | window mode change. |
| Canvas / `createImageBitmap` / `toBlob` / `FileReader` | `call-body.tsx` (JPEG tiles), `settings/avatar-editor.tsx` (crop to 256 px square or 960x540 banner, WebP 0.85 with PNG fallback, GIF frame count, animated GIF kept as bytes), `settings/decoration-picker.tsx`, `lib/decorations.ts` (still frame) | port to `image` crate (WebP encode needs `image` webp feature or `webp` crate); `prepare_animated_icon` / `prepare_animated_banner` already in Rust. |

### 5.4 Logic inside components

| File | Lines | What |
|---|---|---|
| `chat/use-chat-view.ts` | 206 | Row view model for channel/DM/group. |
| `chat/message-list.tsx` | 247 | Day dividers, new-messages line, 7 min grouping, client search filter, scroll anchoring, keyboard nav. |
| `chat/message-menu.ts` | 141 | `canDelete` (own, or owner/admin/mod in channel), `linkOf`, emoji submenu, Speak. |
| `chat/jump.ts` | 69 | Open place, poll <= 4 s, scroll; `reminderFired`. |
| `chat/composer.tsx` | 357 | Paste handling, emoticons, mention picker, typing. |
| `call/call-mode.ts` | 46 | `liveCallOf`, board. |
| `network/format.ts` | 143 | `latencyTone` (lookup <= 3 s / 3-5 s / > 5 s; ping < 150 / 150-400 / > 400 ms), relay names, `FIT_STEPS`, `formatNet`. |
| `transfers/format.ts` | 18 | bytes, sizes, rates. |
| `voice/accelerator.ts` | 21 | PTT accelerator from key events (`Control+KeyV` format must match `tauri_plugin_global_shortcut` / `global-hotkey`). |
| `voice/mic-monitor.ts` | 72 | dBFS meter scale. |
| `friends/friends-state.ts` | 61 | Friends tabs, search, presence. |
| `profile/member-actions.ts` | 69 | Moderation rules mirroring `dissent-events`. Better: ask the engine. |
| `dialogs/quick-switcher.tsx` | 234 | Ranking prefix > word start > substring; loads channels per server on open. |
| `keyboard-shortcuts.tsx` | 117 | Global shortcuts (4.21). |
| `shell/titlebar.tsx` | 207 | Back/Forward keys, double-click maximise. |
| `shell/channel-tree.tsx` | 587 | Pointer + keyboard reorder via channel-layout; collapsed state. |
| `call/dm-call-split.tsx` | 147 | Split default 0.55, stage >= 180 px, chat >= 220 px, key step 0.05. |
| `call/screen-stage.tsx` | 320 | Main sharer pick, pop-out, fullscreen, per-sharer volume 0-200%. |
| `dialogs/external-link.tsx` | 139 | `routeLink`, `shortRest` (60+24 chars), schemes http/https/mailto. |
| `files/file-adds.tsx` | 379 | `dropOnFiles` / `planDrop`. |
| `files/files-page.tsx` | 656 | Filters, sort, paging. |
| `settings/avatar-editor.tsx` | 406 | Crop math (fit, rotation, scale) and export. |

Polling to re-create: `net_status` 15 s (`network/net-status.tsx`), Settings > Network 5 s + `REFRESH_MS`, `privacy_status` (`shell/privacy-indicator.tsx` `EVERY_MS`), swarm adaptive (`SWARM_ACTIVE_MS` + holders x `SWARM_PER_HOLDER_MS`, idle `SWARM_IDLE_MS`, live `LIVE_EVERY_MS`), folder contents 1 s, transfers 1 s while active, pending DM 5 s, lobby clock 60 s, stage size 1 s, server-mute expiry timer.

## 6. State the UI persists itself

### 6.1 `localStorage` (WebView2 profile under the app data folder; no sessionStorage, IndexedDB or cookies)

| Key | File | Holds / default |
|---|---|---|
| `dissent.seen.v1` | `lib/unread.ts` | `{ [key]: {id, ms} }`, keys `ch:<community>:<channel>`, `dm:<peer>`, `group:<id>`; `{}`. Engine also has `read_markers` (unused by UI). |
| `dissent.muted.v1` | `lib/mutes.ts` | `{ [convKey]: untilMs \| null }`; `{}`. Conversation mutes are UI-only (server mutes are engine `server_prefs`). Badge `muted` flag comes from here. |
| `dissent.reactions.v1` | `lib/quick-reactions.ts` | `{ [emoji]: count }`; `{}` |
| `dissent.appearance.v1` | `lib/appearance.ts` | `{density: cozy\|compact, scale: 90\|100\|110}`; `{cozy,100}` |
| `dissent.sounds.v1` | `lib/sound-settings.ts` | `{enabled, messages, calls, ringtone, volume 0..100, content both\|sender\|none, contentChosen}`; `{true,true,true,true,80,'sender',false}` |
| `dissent.profilePanel.v1` | `lib/right.ts` | `open`/`closed`; open |
| `dissent.shareSettings` | `lib/share-settings.ts` | `{height, fps, kbps}`; `{0,30,3000}` |
| `dissent.hardwareVideo` | `lib/webcodecs.ts` | `'1'`/`'0'`; off |
| `age-ok:<community>:<channel>` | `lib/chat.ts` | `'yes'` once confirmed |
| `dissent.dmCallSplit` | `call/dm-call-split.tsx` | number (0,1); 0.55 |
| `dissent.dmCallCollapsed` | `call/dm-call-split.tsx` | `'true'`/`'false'` |
| `dissent.screenVolumes` | `call/screen-stage.tsx` | `{ [rootId]: 0..200 }`; 100 |
| `dissent.files.pageSize` | `files/files-page.tsx` | 15/25/50/75; 25 |
| `dissent-category-collapsed:<community>` | `shell/channel-tree.tsx` | `{ [categoryKey]: bool }` |

Migration: these live in the webview's own storage (on Windows WebView2's LevelDB under the `EBWebView` user-data folder Tauri creates in the app's local data dir; WebKit storage on macOS/Linux), unsealed. Iced cannot read them without a LevelDB reader. Options: (a) one-time export from the last Tauri release into a sealed `ui-prefs` store (vault subkey, like other stores; CLAUDE.md rule: no new plaintext stores); (b) accept a reset of these preferences. Seen markers and conversation mutes affect unread/badge correctness and are the ones worth keeping; consider moving both into the engine (`mark_read` / `read_markers` already exist).

Memory only (reset each launch): `updateDismissed`, lobby dismissed/mic/camera, `membersOpen`, toasts, `alerts.notified`, `osnotify.lastShown`, age-gate session set.

### 6.2 Files the Tauri app (not the engine) writes in the data folder

| File | Module | Holds |
|---|---|---|
| `identity.bin` | `keystore` | sealed identity (top of data dir) |
| `profiles/<root_id>/` | `storage.rs` | engine data per identity |
| `network.json` | `network.rs` | relay / LAN / hide-IP / Tor settings (plain JSON) |
| `shell.json` | `shell_settings.rs` | keep_running, start_at_login, notifications_muted, tray_notice_shown, emoticons_as_text, keep_photo_metadata, dns_public_fallback |
| `audio.json` | `voice.rs` | input/output device names, `VoiceSettings`, cascade_at |
| `disclaimer.json` | `disclaimer.rs` | accepted "Last updated" date |
| `update-check.json` | `updates.rs` | last check ms |
| `website-handle.json` | `website_handles.rs` | own domain being set up |
| `pasted/<nanos>/<name>` | `attachments.rs` | pasted files (kept, sender's message shows them) |
| `.lock` | `profile.rs` | per-profile process lock |
| `vault.salt` | `profile.rs` | portable passphrase Argon2 salt |
| `portable-choice` (beside exe) | `profile.rs` | portable first-run choice |
| `<profile>/tor/` | `tor.rs` | arti state |
| keychain entries `dissent` / per-dir names, `identity` | `profile.rs` | vault keys |

The Iced app must read the same paths (same identifier `chat.dissent.desktop` -> same `app_data_dir`) so an upgrade keeps the profile; `tests/it/upgrade_compat.rs` covers only engine stores.

## 7. Multi-window and OS integration

### 7.1 Windows
- `main`: created by `links::build_main_window` from config (`create: false`), hidden until profile open (or gate), undecorated, 1100x720, navigation guard.
- `stream` (screen pop-out): `open_stream_window(root_id, name)` builds `index.html?stream=<root>&name=<name>`, title "<name>'s screen", 1280x720, min 320x180; one at a time (second call replaces). `main.tsx` sees `?stream=` and renders only `StreamWindow` (no gate, no store). It subscribes with its own Channel; `install_encoded_sink` routes screen frames of that root to it first. Fullscreen + always-on-top via window plugin (capability `stream`). On destroy: `STREAM_WINDOW = None`, `emit_to(main, stream-window-closed)`. Main closes it when the share/call ends or the stage unmounts. Offered only if WebCodecs is supported.
- No other pop-outs. Mock-only `?view=onboarding|settings&section=`.
- Iced: `iced::daemon` with `window::open` for the pop-out; per-window `view(window::Id)`; video frames shared through app state (no IPC).

### 7.2 Notifications
- Shown by the UI (`plugin:notification|notify`, `extra.conv`) only when the window is in the background (minimised, hidden, or unfocused), not muted (`shell.json notifications_muted`, tray "Mute notifications"), 5 s per conversation, content per sound settings; reminders always.
- Click: plugin `on_action` -> unminimize/show/focus `main` -> `dissent://notification-click {conv}` -> open conversation or reminder. Windows only reports clicks while the toast is on screen (not from Action Center).
- On focus: `clear_message_notifications` (attention flash off; Windows toast history `ClearWithId(identifier)` except from cargo `target/` dirs; Linux `remove_all_active`; macOS none).
- Tray: one-time "Dissent is still running in the tray" on first close-to-tray.

### 7.3 Taskbar / dock badge
- UI sends `set_unread_badge(sources[{key,unread,mentions,muted}], viewing)` on every store change, focus, blur, visibility change. Rust: `badge_count` -> Windows overlay red dot (no number), macOS/Linux `set_badge_count`.

### 7.4 Sounds (`public/sounds/`)
`notification.mp3` (0.8; messages, 2 s gap, not while viewing, not DND), `voice-join.mp3` / `voice-leave.mp3` (0.6; participant set changes), `ringtone.mp3` (0.7, loop, 46 s cap, plays under DND). Volume x settings volume / 100.

### 7.5 Autostart, tray, single instance, protocol
- Autostart: `tauri-plugin-autostart` (Windows Run key / macOS LaunchAgent / Linux XDG autostart) with `--background`; only Default profile (portable/dev get a note); `launched_in_background` + keep_running -> start hidden in tray.
- Tray: section 3. Status menu drives `engine.set_status`; `StatusChanged` moves check marks; Mute syncs with Settings.
- Single instance (default profile): second launch focuses main and forwards `dissent://` args. Other profiles: `.lock` + native "already open with this profile" box.
- Protocol `dissent://`: registered by plugin in release builds (default profile only); links accepted if <= 4096 bytes and no control chars; queued until `take_deep_links`; window brought forward; UI confirms before acting (invite, contact, message, recover, approve, guardians, link).
- External links: only http/https/mailto after a confirm dialog; webview navigations/popups re-routed to that dialog.

### 7.6 Other OS hooks
- Drag and drop: window `DragDrop` -> files (chat staging) and paths incl. folders (Files page, `engine.allow_paths`). Iced: `window::Event::FileHovered/FileDropped/FilesHoveredLeft` (one event per file; no folder distinction issue, but batch them).
- Clipboard: secrets via arboard with privacy marks, cleared after 60 s if unchanged; ordinary copy; paste of images/files from the clipboard (`clipboardData.files`) -> Iced clipboard is text-only: needs `arboard::get_image` (RGBA) or a platform file-list read.
- Device conditions (metered, battery) every 60 s.
- Auto-idle: UI reports pointer/key/wheel activity (<= every 30 s); 10 min quiet -> idle. Iced can watch its own input events.
- Global PTT key: section 3.
- Native message boxes for fatal startup errors and refused launch.
- Custom title bar (undecorated window), double-click maximise, drag region.

## 8. Risks and hard parts for an Iced port

1. Video rendering: WebCodecs (hardware decode in the webview) is replaced by CPU decode in Rust (OpenH264, rav1d) plus per-frame texture upload via `image::Handle::from_rgba`; screen share at 1080p/1440p60 needs a YUV `shader` widget and a frame-drop policy, and the duplicated-payload packet framing (5.2) should be fixed or removed with the Channel path.
2. Rich text: markdown (spoilers, masked links with host-mismatch warning, mention pills, quotes, nested lists, code blocks with 19-language highlighting, emoji) rendered with selectable, clickable spans; Iced's `rich_text`/`markdown` widgets do not cover spoilers, pills or text selection across a message list.
3. The message list: virtualised scroll with older-page prepend and anchoring, stick-to-bottom, day dividers, grouping, "New messages" line, hover toolbars, inline editor, keyboard nav; Iced `scrollable` has no anchoring or virtualisation built in.
4. Context menus, popovers, tooltips, nested submenus with sliders/radios, quick-emoji row, profile card, mention autocomplete: all overlays to hand-build (no Iced built-ins for menus).
5. Composer: a multi-line `text_editor` with caret-aware mention picker, emoticon conversion on typing, Ctrl+B/I/U wrapping, paste of files/images, typing signals; check how much caret/selection access Iced 0.14's `text_editor` gives before committing to it.
6. OS integration that Tauri plugins gave for free: tray (`tray-icon` + `muda` on the winit thread), close-to-tray, autostart, single-instance IPC, `dissent://` registration (macOS Apple Event needs objc glue), WinRT toast click activation (needs an AUMID / shortcut), taskbar overlay icon via `ITaskbarList3`, toast history clearing.
7. Updater and packaging: `tauri-plugin-updater` + `tauri-action` produce signed installers and `latest.json`; the replacement must verify the same minisign key, go through the Tor bridge in Tor mode, run installers passively, keep portable builds, and still ship `arti` beside the exe on all four targets. An Iced build must also be able to update existing Tauri installs (last Tauri release must install the Iced one). **Status 2026-12-29:** done on `iced`: native NSIS/MSI/.app/AppImage/deb/rpm with the Tauri app's paths, names, registry keys and MSI codes, the same `latest.json` (11 keys) and minisign key, a native updater (`areas/updates`) and `scripts/update-signer`; see `20-native-ui-iced.md`, "Packaging and updates". Not yet tested end to end on a real Tauri install.
8. Data continuity: same app identifier/data dir, keychain entry names, `profiles/<root>`, app JSON files (6.2); UI prefs in WebView2 `localStorage` (seen markers, conversation mutes) are unreadable without LevelDB and are plaintext; decide migrate vs reset; any new store must be vault-sealed. **Status 2026-12-29:** the installers keep the identifier `chat.dissent.desktop`, the install folders and the exe name `dissent-desktop`, so the data dir, sign-in entry and shortcuts carry over.
9. Image pipeline: avatar/banner crop editor (pan/zoom/rotate), WebP/PNG export, animated GIF avatars/icons/banners/decorations with poster frames and "still when unfocused" (Iced has no animated GIF widget), sealed pictures via `open_picture` with a memory-only cache.
10. Multi-window: Iced 0.14 `daemon` + per-window views for the stream pop-out, fullscreen and always-on-top per window, plus a hidden main window while in tray; window close semantics differ per OS.
11. Behaviour encoded only in TS (~8.5k lines lib + component logic): unread/badge computation, alert rules and dedupe, optimistic updates with rollback (rail order, channel layout, call toggles), paging/merge rules (`MSG_LIMIT` 200, `HISTORY_CAP` 3200), polling cadences, deep-link routing; much belongs in `dissent-core` or a UI-agnostic view-model crate so it is testable without a GUI.
12. Test parity: ~1345 driver checks run against the React DOM + mock; none transfer. Without an equivalent (Iced `Simulator` / headless model tests), regressions in the 52 behaviour areas go unseen. The mock is the best spec for shapes and edge cases.
13. Audio outside calls: UI sounds (`Audio()`), ringtone looping, and the lobby mic meter (today `getUserMedia`, conflicts with cpal device ownership) need a Rust audio path that coexists with the call voice thread and mic test.
14. Async/engine plumbing: commands today clone `Engine` per call and hide restarts behind "engine is restarting"; Iced needs `Task`s that survive `restart_engine` (identity import, network change, device link), handle broadcast lag, and keep the voice `sync` on `CallUpdated`, the asset/picture side effects and the 10 s/6 h, 15 s, 60 s background loops.
15. Unwired / dead surface to resolve before porting: 13 registered commands with no UI (group join requests, DM policy, cascade threshold, closed conversations, `identity_status`), 5 unused wrappers (reminder list/remove, `add_group_members`, `read_markers`, `reorder_channels`), dead `dissent://transfers` listener, `group_join_request` / `identity_changed` events unhandled; plus accessibility (keyboard-only nav and screen readers are weaker in Iced than in the DOM) and i18n (time formats hard-coded en-US).
