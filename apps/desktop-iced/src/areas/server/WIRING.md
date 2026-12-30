# Wiring the server area into `app.rs`

The area is `crate::areas::server::State` (owns `Msg`, `Out`, `Section`, `LayoutOp`). It does not touch `app.rs`,
`store/`, `views/` or `ui/`; the app does the following. All ids are the engine's strings (community, channel,
category, root ids).

## 1. State and message

```rust
// app.rs
pub struct App { /* ... */ server: crate::areas::server::State }     // State::default() in App::new
pub enum Message { /* ... */ Server(crate::areas::server::Msg) }
```

Build the same `Cx` as for chat: `Cx { engine, services, route: &self.store.route }`.

## 2. Update

```rust
Message::Server(crate::areas::server::Msg::Out(out)) => self.server_out(out),   // see 6; the area never handles Out
Message::Server(msg) => self.server.update(msg, &cx).map(Message::Server),
```

## 3. Engine events

In the `Bridge::Event` arm, next to chat:

```rust
let server = if self.server.on_event(&event) { self.server.flush(&cx).map(Message::Server) } else { Task::none() };
```

`on_event` returns false (and reads nothing) while no surface of the area is open. On `Bridge::Lagged` call
`self.server.resync(&cx).map(Message::Server)`.

## 4. What the shell sends (entry points)

| Where in the shell | Message |
|---|---|
| server header menu "Server Settings", the rail's server context menu "Server Settings" | `Msg::OpenSettings(community)` |
| the same, landing on a section (e.g. "Invite People" → Invites, a member's "Roles") | `Msg::OpenSettingsAt(community, Section::Invites)` |
| rail "+" (Add a Server) | `Msg::CreateServer` |
| rail "Join a Server", the welcome screen's Join | `Msg::JoinServer(None)` |
| a `dissent://join/...` deep link, an invite card's Join (chat's `Out::JoinInvite`) | `Msg::JoinServer(Some(link))` |
| channel sidebar: category "+" / "Create Channel" in the server menu | `Msg::CreateChannel { community, voice, category: Some(category_id) or None }` (`voice` = the group it was pressed in) |
| channel row gear / context menu "Edit Channel" | `Msg::EditChannel { community, channel }` |
| server menu "Invite People", channel row "Invite" | `Msg::Invite(community)` |
| server menu "Create Category" | `Msg::CreateCategory(community)` |
| category context menu "Rename" / "Delete" | `Msg::RenameCategory { community, category, name }` / `Msg::DeleteCategory { .. }` |
| channel sidebar drag or menu moves | `Msg::Layout(community, LayoutOp::{StepChannel, StepCategory, MoveTo, ...})` (applied at once, rolled back on failure) |
| server menu "Leave Server" | `Msg::LeaveServer { community, name }` |
| member list context menu Ban / Unban / Make Moderator / Make Admin ... | `Msg::Moderate { community, user, action }` (asks first where the web UI asks) |

The area reads the server itself; it needs nothing from the store.

## 5. View, dialogs and subscription

Pass the kit to both calls:

```rust
// The full-window settings page replaces the shell while open (Escape closes; unsaved changes block that).
let base = if self.server.page_open() { self.server.view(&cx, &self.kit).map(Message::Server) } else { shell };
// Its dialogs (Servers, Join, Create Channel, Category, Invite, Bot Token, confirms), bottom first.
let layers = self.server.layers(&cx, &self.kit).into_iter().map(|l| Layer {
    content: l.content.map(Message::Server),
    on_close: l.on_close.map(Message::Server),
});
templates::host(base, other_layers.chain(layers).collect())
```

`subscription()` is `Subscription::none()` today; add it anyway (`self.server.subscription().map(Message::Server)`).

## 6. `Out` (what the app does for the area)

| `Out` | App action |
|---|---|
| `Toast(kind, text)` | `ui::organisms::toast` push with that kind (write failures carry the engine's reason) |
| `OpenServer(community)` | invalidate the communities query, navigate to `Route::Server { community, channel: None }` (after create, join, and "Open server" for an already-joined invite) |
| `OpenChannel { community, channel }` | navigate to that channel (after Create Channel for a text channel) |
| `Left(community)` | invalidate the communities query; if that server is open, navigate `Route::Home` |

## Not built, because core has no API for them

Kick, timeouts, invite max-uses, a server audit/mod log, deleting a server (owners leave), a channel topic
(`ChannelPatch` has no topic), server discovery listing (doc 16 is a proposal). Boosts and the Files settings
section are not part of this area. The banner/icon crop editor (pan, zoom, rotate) is a centre crop here.

## Tests

`cargo test -p dissent-desktop-iced server::` runs the unit tests (forms, pictures, optimistic changes; the
rules live in `dissent-ui-model`: `server`, `roles`, `moderation`, `channel_layout`). The engine-backed ones run
only through `scripts/fwtest.sh dissent-desktop-iced lib --ignored server::`.
