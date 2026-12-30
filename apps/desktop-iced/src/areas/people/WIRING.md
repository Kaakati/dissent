# Wiring the people area and the shell into `app.rs`

## People area

`crate::areas::people::State` (owns `Msg`, `Act`, `Out`, `Dialog`, `Look`). Views take a `Look`, built per frame:

```rust
let look = people::Look {
    kit: &self.kit,
    images: &self.shell.images,             // the shell's cache: people's avatars load through it (see below)
    conversations: convs, communities,      // the store's lists (empty slices before they land)
    community: self.store.community(),      // the open server, for the member list and profile roles
    me: self.store.me.value().map(|m| m.root_id.as_str()),
};
```

1. `App { people: people::State }`, `Message::People(people::Msg)`.
2. Update: `Message::People(people::Msg::Out(o)) => self.people_out(o)`, otherwise
   `self.people.update(msg, &cx).map(Message::People)`.
3. Events: `if self.people.on_event(&event) { self.people.flush(&cx).map(Message::People) }`.
4. Views:
   - Home pane (`Route::Home`): `people::view(&self.people, look).map(Message::People)` (the Friends page).
   - Server right panel: `people::members::members_view(&self.people, look, view)` (grouped by role, presence,
     right-click menu, click opens the profile). Group right panel:
     `people::group::group_members_view(&self.people, look, conv)`.
   - Dialogs: `self.people.layers(look)` (profile, safety number, new group, add contact, quick switcher, confirms),
     mapped into the app's `templates::host` stack (`shell::map_layer(l, Message::People)`).
5. Subscription: `self.people.subscription().map(Message::People)` (Ctrl/Cmd+K opens the switcher; arrows and
   Escape while open).
6. Avatars: pass `self.people.wanted_avatars()` as `extra` to `shell.flush(&cx, &self.store, &extra)`.
7. Who sends to it: chat's `Out::Profile(user)` → `people::Msg::ShowProfile { user, community: open server }`;
   the shell's `Out::People(msg)` → `Message::People(msg)`.

| `people::Out` | App action |
|---|---|
| `Open(route)` | `Message::Navigate(route)` (Message from a card, a mutual server, a switcher pick, a new group) |
| `Toast(text)` | push an info toast |
| `ConversationsChanged` | `self.store.conversations.invalidate()` and flush |
| `CommunityChanged(id)` | invalidate that server's view (after a moderation action) |

`Verify` uses `dissent_app::identity::safety_number(services, peer)`; without services it shows "Safety numbers need a
profile."

## Shell (`views::shell`)

`views::shell::State` (owns `Msg`, `Out`, `Ask`, `Act`, `MenuFor`). Its `view` replaces `views::shell::view(store, pane)`
(kept as the old placeholder until this lands):

```rust
let around = shell::Around { store: &self.store, alerts: &self.alerts, people: &self.people, transfers: self.files.active_count() };
let frame = self.shell.view(around, &self.kit, pane, right_panel, Message::Shell);
```

1. `App { shell: shell::State }`, `Message::Shell(shell::Msg)`.
2. Update: `Message::Shell(shell::Msg::Out(o)) => self.shell_out(o)`, else
   `self.shell.update(msg, &cx, around).map(Message::Shell)`.
3. Events: `if self.shell.on_event(&event, &self.store) { self.shell.flush(&cx, &self.store, &extra) }`; flush also
   after the store lands a list (it loads server icons and avatars on screen). On `Bridge::Lagged`, flush after
   `store.invalidate_all()`.
4. Subscription: `self.shell.subscription().map(Message::Shell)` (Alt+Shift+Up/Down moves the open server).

| `shell::Out` | App action |
|---|---|
| `Navigate(route)` | `Message::Navigate(route)` |
| `Toast(text)` | push a toast |
| `CountsChanged` | `self.store.counts_changed()` |
| `CommunitiesChanged` | `self.store.communities.invalidate()` and flush |
| `ConversationsChanged` | `self.store.conversations.invalidate()` and flush |
| `People(msg)` | `Message::People(msg)` |
| `Alerts(msg)` | `Message::Alerts(msg)` |
| `Ask(ask)` | the owning area, below |

| `shell::Ask` | Area message |
|---|---|
| `AddServer` / `JoinServer` | `server::Msg::CreateServer` / `server::Msg::JoinServer(None)` |
| `ServerSettings { community, page: None }` | `server::Msg::OpenSettings(community)` |
| `ServerSettings { page: Some("Server Profile" / "Privacy" / "Members" / "Invites" / "Bans") }` | `server::Msg::OpenSettingsAt(community, Section::..)` ("Boosts" has no section yet: open the settings) |
| `CreateChannel { .. }`, `CreateCategory`, `RenameCategory`, `DeleteCategory`, `EditChannel`, `Invite`, `LeaveServer` (already confirmed) | the server message of the same name (`LeaveServer` → `server::Msg::LeaveServer`, then `alerts::Msg::ForgetCommunity`) |
| `StepChannel` / `StepCategory` / `MoveToCategory` | `server::Msg::Layout(community, LayoutOp::StepChannel / StepCategory / MoveTo)` |
| `ServerIcon`, `ClaimHandle` | server settings at Server Profile |
| `JoinVoice { community, channel }`, `StartCall(peer)` | the calls area |
| `Nickname(peer)` | `people::Msg::OpenNickname { user, name }` (the "Nickname for {name}" dialog, saved with `NoteKind::Nickname`) |
| `UserSettings`, `EditProfile` | the settings area (Edit Profile opens it at My Account) |
| `InviteLinks` | `people::Msg::OpenContactLink` ("My contact link") |
| `Transfers`, `SavedMessages`, `Files(community)` | the areas that own those pages (files, chat's saved messages) |

Engine writes the shell does itself: mark read (server, channel, conversation, with `mark_mentions_read`), server
mute / notification level / suppress @everyone / hide muted channels (`set_server_prefs`), copy server address, pin
and close a conversation, status with durations (through `Services::set_status` when there are services), microphone
and deafen (`set_mute`, `set_deafened`), leave call, rail order (`set_server_order`, drag or Alt+Shift+arrows).

`testing.rs` UI tests click the rail's initials ("BC") and `# lounge` rows of the placeholder. With the new shell
the server tile shows initials too (so "BC" still clicks), but channel rows show the name and a `#` icon:
switch those clicks to `"lounge"`.
