# Wiring the alerts area into `app.rs`

The area is `crate::areas::alerts::State` (owns `Msg`, `Out`, `Decision`). It reads the engine off the UI thread and
hands everything that touches the window or the OS back as an `Out`: the app owns the notifier (`desktop.notifier`)
and the main window id. It does not touch `app.rs`, `store/`, `ui/` or `os/`.

## 1. State and message

```rust
pub struct App { /* ... */ alerts: crate::areas::alerts::State }   // State::default() in App::new
pub enum Message { /* ... */ Alerts(crate::areas::alerts::Msg) }
```

`Cx` is the chat one: `Cx { engine, services, route: &self.store.route }`.

## 2. Update and boot

```rust
Message::Alerts(crate::areas::alerts::Msg::Out(out)) => self.alerts_out(out),   // see 5
Message::Alerts(msg) => self.alerts.update(msg, &cx).map(Message::Alerts),
```

When `Booted` lands with services, send `alerts::Msg::Start` once: it loads the sealed `view-prefs.bin` (mutes,
collapsed categories) from the profile folder and turns sounds on. Without services (tests) nothing is saved and no
sound plays. Settings' sounds come in with `alerts::Msg::SetSounds(ui_prefs.sounds)` at boot and whenever the
settings area saves its `UiPrefs`.

## 3. Engine events

In the `Bridge::Event` arm:

```rust
if let Some(line) = crate::areas::alerts::State::toast_for(&event) { /* push an info toast: inbox host on/off */ }
let alerts = if self.alerts.on_event(&event) { self.alerts.flush(&cx).map(Message::Alerts) } else { Task::none() };
```

`on_event` queues a check for `Message`, `Dm`, `Group` and `ReminderDue` (bounded at 64), and re-reads the ignored
list on `ContactsChanged`.

## 4. The badge

After the store lands `communities` or `conversations`, after every navigation and on focus changes:

```rust
let badge = self.alerts.badge(convs, communities, &self.store.route).map(Message::Alerts);
```

It emits `Out::Badge` only when the number changes.

## 5. `Out`

| `Out` | App action |
|---|---|
| `Notify(toast)` | `self.desktop.notifier.show(toast)` (`toast.conv` is the conversation key the click opens, via `Route::of_conv_key`) |
| `Badge(count)` | `crate::os::badge::set(self.main_window, count)` |
| `ClearNotifications` | `self.desktop.notifier.clear_delivered()` (sent when the window comes back to the front) |
| `Toast(text)` | push an info toast |
| `PrefsChanged` | nothing needed: the shell reads mutes and collapsed categories from `self.alerts` when it draws |

## 6. Subscription

```rust
self.alerts.subscription().map(Message::Alerts)   // window focus and blur
```

## 7. Who else sends to it

The shell sends `Mute { key, until_ms }`, `Unmute(key)`, `SetCollapsed { .. }` and `ForgetCommunity(id)` (after
leaving a server) as `shell::Out::Alerts(msg)`; forward them to `Message::Alerts`. The calls area may send
`Play(Sound::VoiceJoin)` / `Play(Sound::VoiceLeave)`.

Ringtone: after every message the app calls `alerts.set_ringing(calls.ringing().is_some())`. The alerts area starts
`sound::ring` when a call starts ringing this device (sounds and the Ringtone setting on) and drops its `Ring` when the
ringing dialog closes (answered, declined, cancelled or rang out), which stops the loop.

## Gaps

- **Outgoing ring**: the web UI also played the ringtone while a direct call we placed was unanswered; not ported.
- **Sounds**: `sounds/*.pcm` are the web UI's mp3s as 48 kHz mono s16le
  (`ffmpeg -i in.mp3 -ac 1 -ar 48000 -f s16le out.pcm`), played through `dissent-audio`'s `PlayoutStream` on the
  default output device.
- **Web UI localStorage import**: not done. WebView2 keeps it in
  `%LOCALAPPDATA%/chat.dissent.desktop/EBWebView/Default/Local Storage/leveldb` as LevelDB tables with snappy blocks;
  reading them needs a LevelDB and snappy reader the workspace does not have. What it held: mutes and collapsed
  categories (this area's sealed file starts empty), `dissent.seen.v1` (the engine's read markers replace it), and
  sound settings (the settings area's `UiPrefs`). Users re-mute after switching.
