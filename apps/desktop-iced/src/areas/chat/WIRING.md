# Wiring the messaging area into `app.rs`

The area is `crate::areas::chat::State` (owns `Msg`, `Out`, `Target`). It does not touch `app.rs`, `store/`
or `views/`; the app does the following.

## 1. State and message

```rust
// app.rs
pub struct App { /* ... */ chat: crate::areas::chat::State }      // State::default() in App::new
pub enum Message { /* ... */ Chat(crate::areas::chat::Msg) }
```

Build a `Cx` where the engine is running:

```rust
let cx = crate::areas::Cx { engine: &b.engine, services: b.services.as_ref(), route: &self.store.route };
```

## 2. Update

```rust
Message::Chat(crate::areas::chat::Msg::Out(out)) => self.chat_out(out),     // see 5; the area never handles Out
Message::Chat(msg) => self.chat.update(msg, &cx).map(Message::Chat),
```

## 3. Engine events

In the `Bridge::Event` arm, next to `self.store.on_event`:

```rust
let chat = if self.chat.on_event(&event) { self.chat.flush(&cx).map(Message::Chat) } else { Task::none() };
Task::batch([store_task, chat])
```

Coalescing is optional: `flush` only reads queries that are stale and not already in flight, so calling it per
event is cheap; if the app coalesces (FLUSH_MS), call `flush` once per tick when any `on_event` returned true.
On `Bridge::Lagged` call `self.chat.resync(&cx).map(Message::Chat)`.

## 4. Navigation

The area shows whatever `Msg::Open(Option<Target>)` last opened. On every navigation send it:

```rust
Route::Server { community, channel: Some(channel) } =>
    Msg::Open(Some(Target::Channel { community, channel }))
Route::Server { channel: None, .. } | Route::Home => Msg::Open(None)
```

`Route` has no DM or group yet. When it gains them, map `Route::Dm { peer }` to `Target::Dm { peer }` and
`Route::Group { id }` to `Target::Group { id }`. The area keeps the closed conversation's draft (bounded at 200)
and its timeline (bounded at `limits::TIMELINES`).

Pass the user's "Convert emoticons to emoji" setting with `Msg::SetConvertEmoticons(bool)` at boot and on change
(default on).

## 5. `Out` (what the app does for the area)

| `Out` | App action |
|---|---|
| `OpenLink(href)` | the external-link confirm (dialogs/external-link.tsx), then the system browser; already `safe_href`-checked and, for masked links, wrong-site-confirmed |
| `OpenFile(path)` | open with the system default app (path already validated by `dissent_app::attachments::openable`) |
| `RevealFile(path)` | show in folder (validated by `revealable`) |
| `OpenServer(community)` | refresh the communities list, navigate to `Route::Server { community, channel: None }` (the invite card's Joined, and after its Join) |
| `Jump { target, message }` | navigate to `target`, then send `Msg::JumpTo(MessageLink { place: target.place(), message_id: message })` |
| `Profile(root_id)` | the profile card |
| `CountsChanged` | invalidate the store's communities and conversations queries (unread and mention badges) |
| `Toast(text)` | `ui::organisms::toast` |

## 6. View and subscription

Replace the placeholder message pane in `views::shell` with `self.chat.view(&cx, &self.kit).map(Message::Chat)` (the
pane fills its parent and draws its own header, timeline, typing line and composer in the kit's palette for the current
look). Host its questions over the window with the other areas' layers:
`self.chat.layers()` mapped with `Message::Chat` (a kit `Confirm`; Cancel, Escape and a press outside send `Dismiss`).
Add `self.chat.subscription().map(Message::Chat)` to `App::subscription`; it is empty when no conversation is open, and
otherwise listens for file drops and, only during slowmode, ticks once a second.

Send `Msg::SetDensity(prefs.density)` when the UI preferences load or change (`settings::Out::PrefsChanged`): Compact
tightens the rows (`view::row_padding`).

## 7. UI kit

The area uses the kit throughout: colours from `Palette` (message bodies are cached per look), `ui::organisms::menu` for the
message menu (at the pointer on a right-click, under the toolbar's More otherwise), `ui::Confirm` for its questions,
`ui::Icon` for file kinds and buttons, and `ui::ImageCache` for message pictures. `pictures.rs` stays as the adapter that
reads a saved attachment only after the engine confirms it saved that file.

## Tests

`cargo test -p dissent-desktop-iced chat::` runs the unit tests; the engine-backed ones run only through
`scripts/fwtest.sh dissent-desktop-iced lib --ignored chat::`.
