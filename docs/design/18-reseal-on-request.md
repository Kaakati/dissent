# Reseal on request

A member can hold a channel message it cannot open even though it was in the group when the message was sent. This
note covers how such messages open later. The first part is built; the commitment for answers from a third member is
still a proposal.

## Why a member's message stays locked

A message in the MLS form opens only while the reader's group still holds the keys of its epoch and of its sender
generation. The group keeps 8 past epochs (`dissent_mls::PAST_EPOCHS`), and a sender's messages may arrive up to 64
generations out of order (`RATCHET_TOLERANCE`). A member that was offline comes back with a backlog of events and a run
of missed commits, and before this fix it lost messages in three ways (the reproductions are in
`crates/dissent-core/tests/it/offline_unlock.rs`):

- **Commits applied all at once.** `mls_catch_up_commits` applied every missed commit and only then ran the unseal
  pass. A member away for more than 8 epoch changes found the earliest of them past the window, locked for good
  (`mls_messages_across_many_epochs_open_after_coming_back` failed with the messages of epochs 3 and 4 locked at epoch
  13).
- **Events after commits.** The commit check runs on a timer with a gossip neighbour, so the commits can apply before
  the events sync. The same window then closes before the messages arrive.
- **Not the history form.** Plain messages use the history form only while every member device says it supports it,
  and the readiness answer goes stale every five minutes. Replies, edits and reactions always use the MLS form.

A message in the history form has no such window: every member keeps each epoch's history key. It stays locked only
when the member missed an epoch's key altogether, as after rejoining the group from a welcome.

## What is built

- **One epoch at a time.** `mls_catch_up_commits` and `retry_deferred_commits` run an unseal pass after each commit they
  apply, so the messages already held open at their epoch before the next commit moves the group on.
- **No useless tries.** The unseal pass classifies a message's epoch against the group's (`sealed::Window`): ahead (catch
  up on commits, from the author and then from any gossip neighbour, for both forms), held (try to open), or gone (no
  try can open it).
- **Ask the author.** A message in the MLS form that this device holds, cannot open, is not ahead of its epoch and was
  sent after its own join, is asked of the device that signed it: `Request::ResealText { community, events }`, answered
  with `Response::ResealText(Vec<(EventId, String)>)`. Both variants are appended to the RPC enums; an older device
  answers with an error and the message stays locked, as before. See `crates/dissent-core/src/late_text.rs`.
- **Why no commitment is needed.** The request goes point to point to the author's device over the authenticated
  connection, and the text is accepted only for events that device signed, so the answer is the author's own word. The
  manifest check of a message with files applies as when it is opened.
- **The author's rule.** It answers an active person only, for events it signed in the MLS form and still holds the
  text of at the event's own HLC (an edited message is answered through its edit), in a channel the asker may read.
  The asker must have been in the community for the whole stretch from the start of its current membership to the
  message (`late_text::ServeRule`). Replay keeps that start (`CommunityState::present_since`): the first Join, or the
  Join after the last Leave or Ban; an unban alone does not restore it. So a message from before the asker joined, or
  from while it was out after leaving or being banned, stays locked: the removal rotation keeps those from it, and a
  rejoin does not undo that. The event's epoch must also not be before the epoch the asker's device entered the
  group at, when the author saw that commit. When the author did not see it, it answers only if the asker's current
  membership began before its own, so every message it sent is after the asker's entry. Otherwise, and whenever the
  asker is not present now, it refuses. The asker does not ask for messages from before its own current membership.
- **Limits.** At most 256 events per request and per answer. An author answers one asking device at most every 500 ms
  and refuses sooner requests. The asker keeps one request in flight per author device; an author that does not answer
  is asked again after 30 s, or at once when its presence beacon arrives. An event the author answered without is not
  asked again in this run. All of this is in memory: a restart asks again.
- **History keys.** A message in the history form that is locked, not ahead and sent after this device's join asks
  members for the history keys (`fetch_history_keys`), at most every 30 s per community.

## Not built: answers from a third member

When the author never comes back, a member that opened the message could resend it, but then the receiver needs proof
that the text is the author's. Today a sealed message carries no plaintext commitment. The proposal: the author adds a
salted commitment when it seals, carried through `SealedControl` (generation `CARRIER_GENERATION`), so older clients
show it as locked and do not fail the batch (see `05-encrypted-servers.md`, "Compatibility rule").

The commitment must be keyed, never a bare hash of the text: anyone holding the event could otherwise try every short
message ("yes", "ok") against it. The author draws a random 32-byte salt, puts it inside the sealed payload next to the
text, and publishes `blake3(b"dissent/reseal-commit/v1" || salt || text)` in the carrier. The salt reaches only those
who can open the message. The answer carries the salt with the text, and the receiver recomputes the commitment. The
same path would serve a joiner whose add commit reached the sender only after it sent: today the sender holds such a
send for a while (`membership::join::wait_for_pending_adds`), and the message stays locked when that is not enough.

## Tests

`crates/dissent-core/tests/it/offline_unlock.rs`, run with `scripts/fwtest.sh dissent-core it --ignored offline_unlock::`:
a long MLS backlog with live messages arriving, 12 epoch changes while away (both forms), a backlog synced from a third
member while the author is gone (both forms), and a message whose epoch left the window before it was opened
(`test_support::hold_unseal`), which only the author's resend opens, while a later joiner asking for it is refused, and a member who left and joined again is refused a message sent while it was out.
`crates/dissent-mls/tests/group.rs` pins the window: a message from 8 epochs back opens after a restart, one from 9 does
not.
