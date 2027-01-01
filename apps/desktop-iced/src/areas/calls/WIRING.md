# Wiring the calls area

The area lives in `areas/calls/` and follows the contract in `areas/mod.rs`. It needs `pub mod calls;` in
`areas/mod.rs` (added in the working tree for the build, not committed: that file belongs to the app owner).
These are the app-side changes it needs; none of them are made here.

## State and messages

- `App` holds `calls: areas::calls::State` (`State::default()`), and `Message::Calls(calls::Msg)`.
- Every update goes through `app.calls.update(msg, &cx, app.video.as_mut())`. The area recomputes the visible tiles
  after **every** message and hands them to `VideoHub::set_shown`, so the hub must be passed whenever it exists.
  With no call on screen the set is empty and no decoder runs.
- `calls::Msg::Out(o)` is the app's: handle it instead of passing it back.
  - `Out::Toast(text)`: show a toast.
  - `Out::Navigate(route)`: navigate, then send `Msg::Navigated`.
  - `Out::OpenStreamWindow { title }`: `let (id, open) = window::open(calls::stream_window_settings())`, set its
    title, and send `Msg::StreamWindowOpened(id)` (map `open` to it).

## Engine events

For every engine event, in this order:

```rust
let task = app.calls.on_event_task(&event, &cx);          // incoming calls: reads the ringing dialog off-thread
let dirty = app.calls.on_event(&event);                   // marks what is stale
// coalesced flush: app.calls.flush(&cx) when dirty
```

After a lagged event stream or an engine restart call `app.calls.resync(&cx)`. When the engine restarts with a new
generation, a new `VideoHub` replaces the old one; the next message re-sends the shown set.

## Messages the app sends the area

| When | Send |
| --- | --- |
| After the main window is known (boot) | `Msg::MainWindow(main_window_id)` |
| After every navigation (route change, voice channel list change) | `Msg::Navigated` |
| Main window hidden to the tray / shown again | `Msg::MainVisible(false/true)` |
| Push-to-talk key down / up (`desktop.rs`, next to `voice().on_push_to_talk(held)`) | `Msg::PushToTalk(held)` (needs an `Ask` from `Desktop` or a forward from `OsMsg::Key`) |
| Any window closed (`Message::WindowClosed(id)`) | `Msg::WindowClosed(id)` |
| `Message::VideoFrame(_)` | nothing: the redraw is enough |

## Views

- **Main column** (`views/shell.rs`, where the chat pane goes):
  `app.calls.pane(&cx, &kit, app.video.as_ref(), voice_channel_name, chat_element, Message::Calls)`.
  `voice_channel_name` is `Some(name)` when the route's channel is a voice channel. It returns `chat_element`
  untouched when there is no call business here; the call screen for a channel call; the stage over the chat with a
  draggable divider for a DM or group call; the lobby when the open DM or group has a live call this device is not
  in; "Join Voice" for an empty voice channel; "Joining" while a join is on its way.
- **Full screen**: when `app.calls.covers_window()` is true, show `pane(...)` as the whole main window (no sidebar).
- **Sidebar voice channels**: the shell filters `!c.voice` channels today. Below the text channels, embed
  `app.calls.voice_channels(community_id, &community_view.voice_channels, &kit).map(Message::Calls)`.
  Pressing a channel joins it and navigates there (`Out::Navigate`).
- **Call bar**: `app.calls.mini_bar(&kit)` returns `Some` while this device is in a call or joining one: place, time,
  push-to-talk key, mute, deafen, disconnect. Put it at the bottom of the sidebar, above the user bar.
- **Dialogs**: `app.calls.layers(&kit)` returns the share dialog and the ringing dialog (on top) as
  `ui::organisms::Layer`s; map them to `Message::Calls` and pass them to `ui::templates::host` with the app's other layers.
  Esc (the layer's close) declines a ringing call; Enter answers it (the area's own keyboard subscription).
- **Pop-out window**: for a window id where `app.calls.owns_window(id)`, the view is
  `app.calls.stream_window(&kit, app.video.as_ref()).map(Message::Calls)` and the title
  `app.calls.stream_window_title()`. Its close request goes through the app's `CloseRequested` → `window::close(id)`
  as today; the resulting `WindowClosed(id)` must reach the area.
- **Call from a DM or group header**: send `Msg::StartCall(Place::Dm { peer })` / `Msg::StartCall(Place::Group { id })`,
  or `Msg::StartVideoCall(peer)` for a video call.

## Subscription

`app.calls.subscription(services.as_ref()).map(Message::Calls)`: a 1 s tick while in a call or ringing (call clocks,
stale-tile detection), window rescale events while in a call (physical tile widths), Enter/Esc while ringing or full
screen, and the lobby's mic meter. The hub's own `app.video.subscription()` stays as it is.

## What the area does not have yet

- Per-person voice volume and local mute: the engine has only `set_screen_volume` (stream sound, wired here).
- Camera device choice: the engine always opens camera 0. Microphone and speaker choice are in the lobby.
- Sounds belong to the alerts area. Join and leave: the area sends `Out::Sound` when someone arrives or goes (and when
  this device joins or the call ends), and the app plays it through `alerts::Msg::Play`. The ringtone follows
  `ringing()`: the app passes it to `alerts.set_ringing` after every message.
- Share settings, stream volumes and the split position last for the session only: there is no sealed UI-prefs store
  for them yet.
