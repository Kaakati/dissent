# `os/`: OS integration for the Iced app

Native replacements for the Tauri plugins the webview app used (tray, single instance, deep links, notifications,
autostart, global shortcut, badge). Each piece matches what `apps/desktop/src-tauri` did, down to the names the OS
stores, so settings made in the Tauri app keep working. Everything is a value `App` owns, a `Task`, or a
`Subscription`; none of it is global (apart from the event channels the OS crates keep themselves).

## What `app.rs` / `lib.rs` must call, and when

### 1. Before Iced starts (`lib.rs::run`)

```rust
use dissent_app::profile::{self, Mode};
use crate::os::instance::{self, Claim};

let primary = if profile::mode() == Mode::Default {
    match instance::claim(&std::env::args().collect::<Vec<_>>()) {
        Claim::Forwarded => return Ok(()),        // the running copy took the links and came forward
        Claim::Primary(primary) => Some(primary), // keep it for the life of the app
        Claim::Alone => None,                     // logged; the profile .lock still refuses a second copy
    }
} else {
    None // dev, custom and portable profiles run beside the default one and take no links
};
iced::daemon(move || App::boot(primary.clone()), App::update, App::view) // ...
```

`claim` queues this launch's own `dissent://` links, so they arrive through the same subscription as a second
launch's.

### 2. `App::boot`

- Open the main window with `exit_on_close_request: false` (closing goes through `window::close_requests()`).
- Open it with `visible: false` when `dissent_app::shell_settings::launched_in_background()`; once booted, show it
  (`os::show_window`) unless that launch is from the sign-in entry and `shell().get().keep_running` is on.
- Keep an `os::notify::Notifier::new()` in `App` (one per app).

### 3. On `Message::Booted(Ok(..))` (main thread, event loop running)

| Call | Notes |
|---|---|
| `os::tray::Tray::install(TrayState { status, muted, theme })` | `status` = `engine.status().0`, `muted` = `shell().get().notifications_muted`, `theme` from `iced::system::theme()`. Keep the `Tray` in `App`; dropping it removes the icon. An error means no tray: log it, and treat close requests as `Quit`. |
| `os::hotkey::PushToTalk::new(voice_settings::saved_ptt_binding(services.voice()).as_deref())` | Keep it in `App`. Main thread. |
| `os::scheme::register()` | Default profile only. Off the UI thread (`Task::perform` over `spawn_blocking`). A no-op in dev builds and from `target/`. |
| `os::autostart::repoint(shell().get().start_at_login)` | Default profile only, off the UI thread. Re-points an existing sign-in entry at this exe; a no-op in dev builds. |

### 4. `App::subscription`

Batch these (each stays subscribed for the life of what it belongs to):

- `primary.activations()` -> `os::instance::Activation { links }`
- `os::tray::events()` while the `Tray` exists -> `os::tray::TrayAction`
- `os::hotkey::events()` while `PushToTalk` exists -> `os::hotkey::KeyEvent`
- `notifier.clicks()` -> `os::notify::Click { conv }`
- `window::close_requests()` -> the main window's `window::Id`
- `iced::system::theme_changes()` -> `iced::theme::Mode`
- window focus (`window::events()`, `Event::Focused`) for the clearing below

### 5. `App::update`

| Message | Do |
|---|---|
| `Activation { links }` | `os::show_window(main)`, then queue `links` for the deep-link dialog. Links are already checked by `dissent_app::deep_link::accept`; the UI still asks before acting, as before. Empty `links` = a second launch: just come forward. |
| `TrayAction::Open` | `os::show_window(main)` |
| `TrayAction::Quit` | shut the engine down (`Services::shutdown`, off the UI thread), then `iced::exit()` |
| `TrayAction::ToggleMute` | off the UI thread: `services.apply_shell(shell.muted_input(!shell.get().notifications_muted), os::autostart::set_start_at_login)`; then `tray.sync_mute(view.notifications_muted)` |
| `TrayAction::SetStatus(s)` | `services.set_status(s, None)` off the UI thread |
| engine `StatusChanged { status, .. }` | `tray.sync_status(status)` |
| close request for `main` | `match os::tray::close_action(&shell.get())`: `Hide { notice }` -> `os::hide_window(main)`, and when `notice`: `shell.mark_tray_notice_shown()` + `notifier.tray_notice()`; `Quit` -> shut down, `iced::exit()`. Before boot, or with no tray: quit. |
| `KeyEvent` | `if let Some(held) = ptt.pressed(ev) { services.voice().on_push_to_talk(held) }` |
| voice settings save | `ptt.bind(new_settings.ptt_binding())?` **before** `voice_settings::set_voice_settings` (a key another app holds then fails and the old binding stays), or `ptt.apply(&change)` after it |
| settings page "start at login" / any shell change | off the UI thread: `services.apply_shell(input, os::autostart::set_start_at_login)`; then `tray.sync_mute(view.notifications_muted)` |
| `Click { conv }` | `os::show_window(main)`, then open `conv` |
| a message or reminder to notify about | `notifier.show(Toast { title, body, conv: Some(key) })`. The rules (window in the background, not muted, not DND, 5 s per conversation, reminders always) stay in the app / `dissent-ui-model`. |
| unread counts change, focus, open conversation changes | `os::badge::set(main, dissent_app::badge::badge_count(&sources, viewing))` |
| main window gains focus | `notifier.clear_delivered()` and `os::stop_attention(main)` |
| `theme_changes()` | `tray.set_theme(mode)` |

## Platform notes and gaps

- **macOS `dissent://` links while running.** The bundle declares `CFBundleURLTypes` (scheme `dissent`) in its
  `Info.plist`. A link opened while the app runs (or that launches it) arrives as an Apple Event
  (`kInternetEventClass`/`kAEGetURL`), not as an argument, and winit 0.30 (Iced 0.14) does not expose it.
  `os::apple_links::AppleLinks` registers an `objc2::define_class!` handler with `NSAppleEventManager` for that event;
  `App::boot` installs it through `Desktop::listen_for_links` (after winit made the event loop, before it runs, so a
  link that launched the app is not missed). Each accepted link goes into the default profile's single-instance
  `Inbox<Activation>`, so it arrives as `primary.activations()` does; dev, custom and portable profiles take none.
  Compile-checked for `aarch64-apple-darwin` on its own (the app's C dependencies do not cross-compile here); not
  yet run on a Mac.
- **macOS** code (dock badge, tray template glyph, notification app id, Apple Event links) is cfg-gated and not compiled on this machine
  or in CI; check it on a Mac before shipping.
- **Windows toasts** need a Start menu shortcut whose `System.AppUserModel.ID` is `chat.dissent.desktop` (Tauri's
  NSIS installer made one). Without it toasts from the installed exe are not shown and cannot be cleared; the Iced
  installer must create it. Clicks are reported only while the toast is on screen, not from the Action Center (as
  before).
- **Windows named pipes have no read timeout**: the single-instance exchange is time-limited by threads instead (a
  second launch gives up after 3 s and starts on its own; the running copy reads at most 4 launches at once).
- **Linux tray** runs GTK on a thread of its own (`tray-gtk`). Anything else that starts GTK (rfd's gtk3 file
  dialogs) must use that same thread, or GTK will refuse a second one; route file dialogs through the xdg portal or
  through this thread when they are ported. Linux trays (libappindicator) send no click events: the menu opens on any
  click, so Open Dissent is the way back, as in the Tauri app.
- **Linux badge**: none. The Unity `com.canonical.Unity.LauncherEntry` D-Bus signal reaches only some docks; skipped.
- **Linux push-to-talk** works on X11 (and XWayland apps' focus) only; Wayland has no global shortcut API that
  `global-hotkey` supports.
- **Dev builds** never register the `dissent://` handler or re-point the sign-in entry (`os::installed_exe`), so a
  `cargo run` never takes the installed app's links. The settings page toggle still writes the real `Dissent`
  sign-in entry when the user turns it on, as the Tauri app did.

## Tests

Unit tests cover the pure parts: link framing (`instance::encode`/`decode`, caps, malformed input), the per-user
socket name, a real primary/second-launch exchange under a test socket name, the `.desktop` handler entry, the Windows
handler command and a registry round trip under a test scheme (`dissent-os-test-<pid>`, removed after), the
autostart names and arguments, tray menu ids, close-to-tray decisions and glyphs, notification clicks, and the inbox
bounds. Nothing touches the real `dissent` scheme or the real `Dissent` sign-in entry; the one test that writes a
sign-in entry uses a test name and is `#[ignore]`.
