# Wiring the files area into `app.rs`

The area is `crate::areas::files::State` (owns `Msg`, `Out`, `Page`). It shows the server's file tracker, the
Transfers page and Saved messages, picks files with the native dialog, and opens or reveals files. It never touches
`app.rs`, `store/` or `views/`; the app does the following.

## 1. State and message

```rust
pub struct App { /* ... */ files: crate::areas::files::State }   // State::default() in App::new
pub enum Message { /* ... */ Files(crate::areas::files::Msg) }
```

`State::default()` uses the real OS hooks (`os::Opener::system()`, `os::system_pick`). Tests build it with
`State::with_os(os::fake::opener(), os::fake::cancel)`, so nothing real opens.

## 2. Update, events, resync

Exactly as the chat area (`areas/chat/WIRING.md` 2 and 3), with a `Cx` while the engine runs:

```rust
Message::Files(files::Msg::Out(out)) => self.files_out(out),            // see 5
Message::Files(msg) => self.with_cx(|_, cx| self.files.update(msg, cx)),  // map to Message::Files
// Bridge::Event:   if self.files.on_event(&event) { self.files.flush(&cx) }
// Bridge::Lagged:  self.files.resync(&cx)
```

`on_event` reads `TransfersChanged`, `AttachmentChanged`, `AttachmentProgress` (moves the bar, no read),
`ReminderDue`, `CommunitiesChanged`, `ConversationChanged` and `CommunityUpdated`. Data for a page that is not shown
stays stale until it is shown.

## 3. Pages (navigation)

`Route` has no pages yet. Tell the area what the main pane shows with `Msg::Show(Option<Page>)`:

| Shown | Send |
|---|---|
| Home sidebar "Transfers", or the server sidebar's "Transfers" | `Show(Some(Page::Transfers))` |
| Home sidebar "Saved Messages" | `Show(Some(Page::Saved))` |
| Server sidebar "Files" | `Show(Some(Page::Tracker { community }))` |
| anything else (a conversation, Friends, settings) | `Show(None)` |

When it is shown, put `self.files.view(&cx).map(Message::Files)` in the main pane in place of the chat pane. It fills
its parent and draws its own tabs (the web UI put them in the page header), its confirm dialogs as a layer over
itself, and the Transfers page's Storage panel as its right column. The sidebar's Transfers badge is
`self.files.active_count()` (read only while the Transfers page was shown; call `Show` once at boot if the badge
must be live before that).

Add `self.files.subscription().map(Message::Files)` to `App::subscription`: a one-second tick, only while a page with
a running transfer shows (for its rate; nothing else polls).

## 4. Requests from other areas

| From | Send to files |
|---|---|
| `chat::Out::OpenFile(path)` (already `openable`-checked) | `Msg::OpenChecked(os::Open::Path(path))` |
| `chat::Out::RevealFile(path)` (already `revealable`-checked) | `Msg::OpenChecked(os::Open::Reveal(path))` |
| any unchecked saved path (a notification, a file-detail panel) | `Msg::OpenFile(path)` / `Msg::RevealFile(path)`: checked with `dissent_app::attachments::openable` / `revealable` off the UI thread first |
| the composer's "Upload a file" (if the chat area stops using its own `rfd` call) | `Msg::PickAttachments`, which answers with `Out::Picked` |

The dialogs area opens external URLs itself (after its confirm), with the same `os::Opener`.

## 5. `Out`

| `Out` | App action |
|---|---|
| `JumpTo(MessageLink)` | navigate to `link.place` (`Route::Server`/`Dm`/`Group`), then `chat::Msg::JumpTo(link)` (as `chat_out` does for `Out::Jump`) |
| `Picked(paths)` | `chat::Msg::Picked(paths)` |
| `Toast(text)` | `ui::organisms::toast`, kind `Error` (it is an open/reveal failure) |

## Linux file dialogs

The workspace pins `rfd` to its gtk3 backend for `tauri-plugin-dialog` (rfd refuses gtk3 and xdg-portal together),
and `apps/desktop/src-tauri` is still a workspace member, so the portal backend cannot be chosen until Tauri is
removed. Until then a dialog on Linux starts GTK on rfd's own thread, which the tray's `tray-gtk` thread (os/README.md)
can refuse. At cutover: set `rfd = { version = "0.16", default-features = false, features = ["xdg-portal", "tokio"] }`
in the root `Cargo.toml`; `os::system_pick` needs no change.

## Not ported (yet)

- Tracker: Add files / Add folder / Scan folder dialogs, the drop overlay and its Undo tray, Edit tags and
  description, folder contents, the swarm panel, the My seeding settings panel (`seeding-panel.tsx`: speed limits,
  schedule, pause all). The My seeding tab lists what this device seeds; New category / Edit category belong to
  server settings.
- Transfers: the "Shared in" and "Route" columns (`TransferView` carries neither), the file-detail right panel.
- The page size is remembered for the session only (the web UI kept it in `localStorage`; no UI prefs store yet).

## Tests

`cargo test -p dissent-desktop-iced files::` runs the unit and simulator tests; the engine-backed ones run only through
`scripts/fwtest.sh dissent-desktop-iced lib --ignored files::`.
