# Wiring onboarding into `app.rs`

Two parts with different lifetimes:

- `onboarding::gate::Gate`: the window content while `boot::start` returned `Err(NotStarted)`. No engine, no `Cx`.
- `onboarding::first_run::State`: the first-run screen over the app while `me.first_run`. On the area contract.

## 1. The gate (before an engine exists)

```rust
pub enum Phase { /* ... */ Gate(onboarding::gate::Gate) }        // instead of showing NotStarted::message()
pub enum Message { /* ... */ Gate(onboarding::gate::Msg) }

// Message::Booted(Err(why)):
self.phase = Phase::Gate(Gate::from_not_started(&why));

Message::Gate(gate::Msg::Out(out)) => match out {
    gate::Out::Booted(booted) => self.update(Message::Booted(Ok(booted))),   // exactly as a normal start
    gate::Out::Restart => { /* spawn std::env::current_exe() with the same args, then iced::exit() */ }
    gate::Out::Quit => iced::exit(),
    gate::Out::Toast(text) => /* toast Info */,
},
Message::Gate(msg) => if let Phase::Gate(g) = &mut self.phase { g.update(msg).map(Message::Gate) } else { Task::none() },

// view: Phase::Gate(g) => g.view().map(Message::Gate)
```

`Gate::from_not_started` resolves the data folder with `profile::data_dir(profile::mode())` (what
`Services::startup` used; `NotStarted` drops it) and the chooser facts with `profile::chooser_info()`. Callers that
know the folder use `Gate::unlock(data_dir)`, `Gate::chooser(info)`, `Gate::failed(text)` directly (tests do).
`Startup::CopyPending` maps to the unlock screen with `copying` set.

`SecondInstance`: hand the argv `dissent://` links to the running copy (os/single_instance) before showing it; the
screen only says so and offers Quit.

Give the passphrase field focus on show: `iced::widget::operation::focus("gate-passphrase")`.

The disclaimer gate (dialogs area) goes over the gate too: send `dialogs::Msg::RequireDisclaimer { data_dir }`
through `dialogs.update_free` on the first frame and draw `dialogs.over(gate_view, Message::Dialogs)`.

## 2. First run (with an engine)

```rust
pub struct App { /* ... */ first_run: onboarding::first_run::State }   // State::default()
pub enum Message { /* ... */ FirstRun(onboarding::first_run::Msg) }
```

- After every `Message::Booted(Ok(_))` (and after `Out::EngineRestarted`): `first_run.update(Msg::Check, &cx)`. It
  reads `me` off the UI thread and opens only when `me.first_run`.
- Events: `if self.first_run.on_event(&event) { self.first_run.flush(&cx) }` (only while open: own avatar changes).
- View: while `self.first_run.is_open()`, draw `self.first_run.view(&cx).map(Message::FirstRun)` in place of the
  main window content below the title bar (it covers the app, like the web overlay); it hosts its own Restore and
  Link dialogs.
- `first_run.guardians = true` when the guardians feature is on, for "Continue and recover with guardians".

| `first_run::Out` | App action |
|---|---|
| `EngineRestarted(booted)` | replace the engine exactly as `Message::Booted(Ok(booted))` (new generation, bridges, stores reset), then `Msg::Check` again |
| `RecoverWithGuardians` | `recovery::Msg::OpenRecover { start: String::new() }` (after the screen closed) |
| `Toast(text)` | toast Info ("Identity restored", "Recovery phrase copied…") or Error |

The phrase is read with `identity::export_phrase` only while the screen shows and dropped when it closes. Copy goes
through `services.clipboard().copy_secret_for(phrase, 60 s)`, which clears the clipboard if it still holds it.

## Beyond the web UI

- The display name is editable here and a picture can be chosen (centre-cropped to 256 px PNG under 256 KB,
  `first_run::avatar_bytes`); the web screen only showed them. Continue saves a changed name.
- "link this computer to it": `identity::link_device_code` / `finish_device_link` for an installed (not portable)
  first run, which the web UI only offered from Settings › Devices on the old device.
- The web gate's note about the WebView's own storage is left out: the Iced app has no WebView storage.

## Tests

`cargo test -p dissent-desktop-iced onboarding::`; the engine-backed ones (portable unlock and phrase restore, first
run) only through `scripts/fwtest.sh dissent-desktop-iced lib --ignored onboarding::`.
