# Wiring the dialogs area into `app.rs`

`crate::areas::dialogs::State` holds a stack of dialogs: the external-link confirm, Join server and Add contact for
`dissent://` links, the disclaimer (gate or read only), the picture lightbox, and plain Error and About dialogs. A
dialog acts only on its button; opening one never joins, adds or opens anything.

## 1. State and message

```rust
pub struct App { /* ... */ dialogs: crate::areas::dialogs::State }   // State::default()
pub enum Message { /* ... */ Dialogs(crate::areas::dialogs::Msg) }
```

`State::default()` uses the real browser opener and save dialog from `areas/files/os.rs`. Tests use
`State::with_os(os::fake::opener(), os::fake::cancel)`.

## 2. Update, with or without an engine

```rust
Message::Dialogs(dialogs::Msg::Out(out)) => self.dialogs_out(out),   // see 5
Message::Dialogs(msg) => match self.cx() {
    Some(cx) => self.dialogs.update(msg, &cx).map(Message::Dialogs),
    // Before the engine (onboarding gate screens, a NotStarted screen): the engine-free ones still work.
    None => self.dialogs.update_free(msg, false).unwrap_or_else(Task::none).map(Message::Dialogs),
},
```

Engine-free: `OpenLink` for http/https/mailto, `RequireDisclaimer`, `ShowDisclaimer`, the disclaimer's own messages,
`ShowError`, `ShowAbout`, `CopyLink`, `OpenExternal`, `Close`. `update_free` returns `None` for the others
(`DeepLink`, `Lightbox`, Join, Send contact request), which need the engine. `update` reads `hide_ip` from
`cx.services` for the external link's IP note.

The area has no engine events and no `flush`.

## 3. View and subscription

Draw it over everything, toasts excepted, as the last layer of the window:

```rust
let page = /* the whole window content */;
self.dialogs.over(page, Message::Dialogs)
```

`over` stacks every open dialog with `ui::templates::host`; the disclaimer gate has no outside-click close. While
`self.dialogs.gating()` the app should not start anything the person has not agreed to yet (see 4).

Add `self.dialogs.subscription().map(Message::Dialogs)` to `App::subscription`: the keyboard (Esc closes the top
dialog, the lightbox takes Left/Right, `+`/`-`/`0`), only while a dialog is open.

## 4. Requests to the area

| Event | Send |
|---|---|
| First frame, on every start (before or right after `boot`), with the data dir | `Msg::RequireDisclaimer { data_dir }` (`profile::data_dir(profile::mode())`, or `services.data_dir()`). It answers `Out::DisclaimerAccepted` at once when this notice was accepted before, else shows the gate. |
| `chat::Out::OpenLink(href)`, `settings::Out::OpenLink(href)` and any link clicked in another area | `Msg::OpenLink { href, label }` (dissent:// links route in the app) |
| `os::instance` hands a `dissent://` link (`OsMsg::Activation`; this launch's own argv links come the same way) | `Msg::DeepLink(link)` once the engine runs; `App::queue_link` holds them until then |
| `chat::Out::OpenPicture` / a picture clicked in chat, a profile banner, a server icon | `Msg::Lightbox { pictures, index }` with the sealed paths and names (all pictures of the message) |
| Settings › About | `Msg::ShowAbout` (its Disclaimer button opens `ShowDisclaimer`) |
| A fatal error the app shows as a dialog | `Msg::ShowError { title, text }` |

## 5. `Out`

| `Out` | App action |
|---|---|
| `Toast(text)` | toast (`Info` for "Link copied", "Contact request sent", "Saved to …"; the rest are errors) |
| `OpenServer(community)` | navigate to `Route::Server` for it |
| `OpenDm { peer, name }` | open or start the DM (`engine.open_dm`), then `Route::Dm` |
| `OpenMessage(link)` | navigate to `link.place`, then `chat::Msg::JumpTo(link)`; if the place is unknown on this device toast `dialogs::route::MESSAGE_MISSING` |
| `Recovery(link)` | `recovery::Msg::OpenLink(link)` (the recovery area) |
| `OpenDevices(link)` | open Settings › Devices with the code filled in |
| `DisclaimerAccepted` | carry on: show the app / first run |
| `Quit` | `iced::exit()` (after `services.shutdown()`) |

## Not ported

- The deep-link dialog's server card (`ui::organisms::server_card`, shared with the chat's invite card) draws the preset
  banner, the traits and the initials, but not an uploaded banner or icon picture: the area has no image cache yet
  (pass the shell's `ImageCache` to `server_card` to show them).
- The React app has no "always trust this site" and no lightbox; neither is invented beyond a plain lightbox.
