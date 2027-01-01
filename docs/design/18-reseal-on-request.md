# Reseal on request

A member can hold a channel message it cannot open even though it was in the group when the message was sent. This
note covers how such messages open later: from the author, or, for a message whose author committed to its text, from
any member that read it. Both are built.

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

## Answers from any member

Before this, only the author's device could resend a text, so a message stayed locked while its author was offline
even when members who had read it were online. A member can resend a text only if the reader can check it is the
author's, and the signed event then bound only the ciphertext, which the reader cannot open. So the author now commits
to the text when it seals it, and any member that read the message can resend it. See
`crates/dissent-core/src/text_commit.rs` and `crates/dissent-core/src/late_text/vouched.rs`.

- **The commitment.** Every text sealed in the MLS form (`Engine::seal_text`: messages, replies, edits, reactions and
  votes) draws a random 32-byte salt. The salt goes inside the MLS plaintext, after the postcard text. The commitment
  `blake3(b"dissent/reseal-commit/v1" || salt || text)` goes in the cleartext header in front of the ciphertext
  (`attachments::SealedHeader`), which the event signature covers. The commitment is keyed by the salt, never a bare
  hash of the text: anyone holding the event could otherwise try every short message ("yes", "ok") against it. Only
  those who open the message learn the salt.
- **Older clients.** Nothing new is visible to them. The header is the file manifest's block (`DFM1`, a length, the
  postcard manifest): the commitment follows the manifest inside that block, and an older client decodes the manifest
  and skips the rest of the block, so it finds the ciphertext where it did. A message without files now carries the
  block with an empty manifest, which older clients read as no files. The plaintext still starts with the postcard
  text, and postcard ignores the salt after it. No RPC, event kind or carrier changes for them. The history form and
  private channels are unchanged: they have their own way back (history keys, key generations).
- **Keeping the salt.** A member that opens a message keeps the salt only if it opens the commitment in the signed
  header, so it never resends a text under a commitment it does not match. The sender keeps the salt of its own
  messages, replies and edits. The salt is stored after the text in the same `content.sealed` record (`ContentTail`),
  so it is sealed under the vault like the text; an older release reads the record and ignores it. In memory it is
  kept by commitment (`Community::salts`).
- **The request.** `Request::VouchedText { community, events }`, answered with `Response::VouchedText` (event, text
  and salt), both appended to the RPC enums. Any member answers under the author's rule (`ServeRule`, above) with
  itself in the author's place: the asker must be an active person whose current membership began before the
  message, whose device's entry epoch, when this member saw it, is not after the message's epoch, and who may read
  the channel. A member gives only a text it holds at the event's own HLC with a salt that opens the commitment. An
  older device answers with an error.
- **The check.** The reader keeps a text only for an event it asked for, holds, and whose signed commitment the given
  text and salt open. A member can withhold a text but cannot change it. A reader that was given a text keeps the
  salt too, so it can give the text on under the same rule.
- **When it asks.** The unseal pass finds the message locked as for the author's path (MLS form, not ahead, sent after
  this device's join) and the header has a commitment. It then asks the author as before and, in parallel, starts a
  loop for the community. Each round asks the members that are online (gossip neighbours first, then members whose
  beacon is fresh), one after another, at most 256 events a request, until every event is given or open.
- **Backoff.** A member that answered without text waits `Timings::late_text_retry` (30 s) before it is asked again,
  twice as long after each fruitless ask, up to `late_text_retry_cap` (15 min); its beacons do not cut that short.
  A member that did not answer at all is asked again as soon as its beacon arrives or it becomes a gossip neighbour.
  The loop sleeps until the next wait ends, wakes early when a member comes online, and ends when nothing is wanted.
  A member that gives text is asked again whenever needed. All of this is in memory: a restart asks again.

### Trade-offs and limits

- **Messages from before the commitment stay author-only.** A message sealed by a release without it carries no
  commitment, and nothing else binds its plaintext to the signed event: the MLS ciphertext authenticates the sender
  only to those who can open it. It still opens only from its author's device. A reader could take such a text from
  a third member unchecked, but then any member could put words in another's mouth, so that is not done.
- **An author can equivocate, as before.** An author could commit to one text and seal another. Members that open it
  then keep no salt and give nothing; only the author's own resend could reach the locked reader. That is no more
  than the author could always do by resending a different text.
- **The commitment reveals nothing new.** It is a keyed hash under a 256-bit salt; the text's length was already
  visible from the ciphertext. Each sealed text grows by 73 bytes (64 with files): the salt, the commitment and, without files, the header around it.
- **The rule is the author's.** A member that did not see the asker's device enter the group answers only if the
  asker's current membership began before its own, as the author does. A joiner whose add commit reached the sender
  only after it sent (the message is sealed at an epoch before the joiner's device entered) is still refused by every
  member; `membership::join::wait_for_pending_adds` keeps that window short.

## What still stays locked

A message shows "This message is waiting for a key" whenever it is sealed, not deleted and has no text here
(`World::message_items`, `locked`), and "Sent before you joined" when it is also older than the member's first join.
With this change, these are the ways a member still sees one while a member who reads it is online:

- The message predates the commitment and its author's device is offline, or refused it (an event the author answered
  without is not asked of it again in this run).
- The message was sent while the member was out of the community, after leaving or a ban: every member refuses it, by
  design. It shows as waiting for a key rather than sent before you joined, since the label uses the first join.
- The message was sent before the member's device entered the group (above), or the member's device has no group at
  all, as when its welcome never arrived: then no request is made, since the member cannot tell what it missed.
- Commits are missing (the message is ahead of the group): the member catches up from the author or any neighbour,
  again on each unseal pass, and then opens or asks as above.
- A history-form message whose epoch key is missing: the member asks members for the history keys, at most every 30 s.
- A private-channel message: it opens from the channel's key generations, served under the channel's history rule.

## Tests

`crates/dissent-core/tests/it/offline_unlock.rs`, run with `scripts/fwtest.sh dissent-core it --ignored offline_unlock::`:
a long MLS backlog with live messages arriving, 12 epoch changes while away (both forms), a backlog synced from a third
member while the author is gone (both forms), and a message whose epoch left the window before it was opened
(`test_support::hold_unseal`), which only the author's resend opens, while a later joiner asking for it is refused, and a member who left and joined again is refused a message sent while it was out, by the author and by a member who read it.
`a_member_resends_a_message_past_the_window_while_its_author_is_offline`: the same locked message, with the author
offline, opens from a third member who read it; a forged text and the real text under a wrong salt are refused; and a
later joiner gets nothing from that member or from the reader it served. Unit tests cover the commitment
(`text_commit`), the header and plaintext formats as older clients read them (`attachments`, `text_commit`), the
content record with its salt (`world`), and the backoff and loop (`late_text::vouched`).
`crates/dissent-mls/tests/group.rs` pins the window: a message from 8 epochs back opens after a restart, one from 9 does
not.
