# Design 22: polls

Polls work as on Discord, in server channels (public and private), 1:1 DMs and groups. The composer's **+** opens a
menu with Upload a File and Create Poll. A poll asks a question (at most 300 characters) with 2 to 10 answers (at
most 55 characters each), for 1 hour, 4 hours, 8 hours, 24 hours (the default), 3 days, 1 week or 2 weeks, and may
allow several answers. The card shows the answers to pick, then Vote; after voting, once closed, or with Show
results it shows each answer's share of the voters, its votes, and the user's own choice. While it is open a voter
can Remove vote and the author can End Poll.

Code: `crates/dissent-core/src/polls.rs` (wire, rules, tally, engine calls), `crates/dissent-ui-model/src/polls.rs`
(dialog rules, wording), `apps/desktop-iced/src/areas/chat/poll.rs` and `ui/organisms/poll_card.rs` (UI).

## Wire format

- **The poll is a message.** Its sealed payload is the packed form (`attachments::pack_poll`): `Packed { text:
  question, files: [], embeds: [] }` followed by a trailer extension `EXT_POLL = 4` whose body is a postcard
  `PollSpec { question, answers, multi, ends_ms, ended_ms: Option<u64> }`. It is sent like any message
  (`send_channel_plain`, `send_conversation_plain`), so it sorts, replies, reacts and deletes like one, and it is
  sealed under MLS, the history key or a private channel's key as the channel requires. `ends_ms` is the author's
  clock plus the chosen duration.
- **A vote in a channel** is `SealedKind::Vote { target }`, appended to `SealedKind`. Its sealed text is the chosen
  answers' positions, comma separated (`"0,2"`); empty withdraws the vote. In a public channel it is sealed under the
  MLS epoch and wrapped in the carrier: `SealedControl { generation: CARRIER_GENERATION, Carried { kind:
  CARRIED_MLS = 5, body: postcard MlsBody { kind, epoch, ciphertext } } }` (`control::carry_mls`). Opening it
  gives the ordinary `Payload::Sealed`, so replay, the unseal pass and the content log treat it as any sealed
  message. In a private channel it goes through `carry_private` with the same kind.
- **A vote in a conversation** is `groups::Action::Vote { target, choices: Vec<u8> }`, appended, signed and sealed in
  MLS like every action, and stored in the conversation's `.acts` log.
- **Ending early** is the author's edit of the poll message (`SealedKind::Edit` / `Action::Edit`) with the same
  `PollSpec` and `ended_ms` set to the time they ended it. A second end keeps the first time. The app offers no
  other edit of a poll.

No new hash or signature is introduced: votes are covered by the event (or action) signature, which is already
domain separated.

## Rules

- Replay accepts a vote only for a live message in that channel, under the same checks as a reaction (in a private
  channel, only from a reader).
- Each reader tallies for itself (`polls::tally`). Per person (root) the latest vote by HLC wins. A vote whose
  HLC wall time is after the poll closes (`ends_ms`, or `ended_ms` when earlier) is ignored, and the vote before it
  stands. A vote that names an answer the poll lacks, or more than one on a single-answer poll, is ignored. An empty
  vote removes the person.
- The engine refuses to send a vote once the poll has closed on this device's clock, and refuses End Poll from
  anyone but the author. The UI shows the poll closed once `now >= closes_ms`.
- A poll whose `PollSpec` breaks the limits is shown as a plain message.
- Storage members and seeders without the MLS group see that votes exist, never what they chose.

## Compatibility

- A client that predates polls opens the poll message, reads `Packed`, ignores the unknown extension, and shows the
  question as plain text.
- It decodes a carried public-channel vote as a `SealedControl` under a generation it holds no key for, and shows it
  as locked, as the compatibility rule in `05-encrypted-servers.md` requires. It refuses a private-channel vote as
  forged, as it does any carried kind it does not know. Neither stalls a batch or the events log.
- In a conversation, an older client cannot decode `Action::Vote` and drops that one action. Nothing else in the
  conversation changes.
- The poll's end is an ordinary edit, so an older client shows the question as edited.
- Stored files keep loading: `SealedKind`, `Action` and the carrier kinds are only appended to.

## Known limits

- The close is judged by the voter's HLC, which follows the voter's clock. A voter whose clock runs behind can
  still vote for as long as their clock says the poll is open, up to the HLC drift other peers allow.
- The author can, in principle, edit a poll's answers with a hand-made edit. The app never does, and the votes
  already cast keep their positions.
