# AR-forge: akoe-forge maps ephor's forge protocol onto Akoe's sockets and adds nothing of its own

How `akoe-forge` meets ephor's out-of-process forge contract, as ephor's
FS-001-forge-interface states it at the ephor commit Akoe pins
([§AR-testing.6](AR-testing.md#6-the-ephor-contract)). The behavior it must show is [§FS-interfaces.1](../functional-spec/FS-interfaces.md#1-one-executable-for-ephor) to
[§FS-interfaces.3](../functional-spec/FS-interfaces.md#3-the-forge-answers); this is how. The crate is `akoe-forge`; it depends on
`akoe-rpc` and `akoe-model` and on nothing that touches a store or a network.
The one other way ephor reads Akoe, the custom-status answer `akoe attention`
writes for Akoe's own status row ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)), is mapped here too
([§AR-forge.7](AR-forge.md#7-the-akoeattention-answer)); it belongs to `akoe-cli` and adds nothing of its own either.

## 1. Invocation

ephor runs `akoe-forge <subcommand>` with one JSON request on stdin and reads
one JSON value from stdout. The request's `config` is the source's whole
status.json block, verbatim; `akoe-forge` reads its `account` and `scope` keys
([§FS-interfaces.1.2](../functional-spec/FS-interfaces.md#12-each-source-has-its-own-block)) and never parses `provider`, which is ephor's name for
the rows. It sends the request to `akoed` and prints the answer.

| Subcommand | Socket | Answer |
|---|---|---|
| `capabilities` | none | `{"messages": true, "replies": true, "reply_reconciliation": true, "settle": true}`, printed without contacting `akoed` |
| `messages` | `read.sock` | the units in the source's scope ([§AR-forge.2](AR-forge.md#2-messages)) |
| `reply` | `send.sock` | the typed outcome ([§AR-forge.3](AR-forge.md#3-reply)) |
| `settle` | `send.sock` | `{}` when the network accepted, or a refusal ([§AR-forge.6](AR-forge.md#6-settle)) |
| any other | none | exit 64, `akoe-forge: unsupported subcommand <name>` |

`capabilities` stays offline because ephor probes it, with an empty
configuration and a fixed 15-second budget, before every fetch, every reply and
every dry run ([§FS-interfaces.1.3](../functional-spec/FS-interfaces.md#13-capabilities-do-not-depend-on-configuration)). It names no account, so whether an account
can send or settle is decided by `akoed` when the request arrives, never in
`capabilities`.

A failure is a non-zero exit and one line on stderr that starts with the
account's name, the block's `account`, and a word ephor's line picker looks for:
`failed`, `refused`, `cannot`, `unable to`. It names the account, never the
source, since `akoe-forge` does not parse `provider`, so the sources of a split
account share it. `messages` and `settle` say no this way. `reply` fails only
when Akoe could not answer at all: `akoed` unreachable, a malformed request, an
account Akoe does not know, a request on the wrong socket, or a defect in
`akoed` ([§AR-forge.3](AR-forge.md#3-reply)). A reply Akoe refused is an answer, `refused`, printed on
stdout with exit 0, never a failure ([§AR-forge.3](AR-forge.md#3-reply)). When `akoed` itself cannot be
reached, the line says `connection refused`, so ephor marks the source
unreachable rather than broken.

**Example.** `akoed` is stopped for an upgrade. A refresh's `akoe-forge messages`
for `mail-me` exits 69 with `mail-me: akoed connection refused at
/run/akoe/read.sock`; ephor shows `mail-me` unreachable and its last rows stale.

## 2. `messages`

`akoe-forge` prints `akoed`'s units as ephor's conversations. A unit is a
native thread, a mail thread included, or one episode or exchange of a stream
([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)); each unit is one conversation:

| ephor field | Akoe's value |
|---|---|
| `id` | the unit's reported id ([§FS-names.1](../functional-spec/FS-names.md#1-conversation-ids)): a native thread's id, or `<stream>~<n>` for an episode or an exchange |
| `title` | mail: the subject of the thread's current first message, read at each refresh ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)); a native chat thread: the network's name for it, or else the first line of its first message, or `[<attachment name>]` when that message has no text; an episode or an exchange: `<counterpart or room name>: <first line of its first message>`, or `<counterpart or room name>: [<attachment name>]` when that message has no text; a chat unit's title is fixed when the unit opens, except that its words follow an edit of the message they came from and give way to the deletion text once it is deleted ([§FS-interfaces.3.4](../functional-spec/FS-interfaces.md#34-titles-links-reactions-and-attachments)) |
| `url` | the link the network issues, where it issues one: a Slack permalink, a Discord message link, a matrix.to link; for mail only where the account opts in; absent otherwise |
| `updated_at` | the time of the unit's newest member, or of the latest revision or tombstone of one of its members, whichever is later; for mail, the latest `INTERNALDATE` among the members, or for Akoe's own message, shown or not, the `Date` it was rendered with ([§AR-forge.2.1](AR-forge.md#21-order-and-when-where-the-table-is-silent)), so a mail that arrives late moves it whatever its `Date` |
| `room` | the room ([§FS-names.3](../functional-spec/FS-names.md#3-rooms)); absent for a direct conversation |
| `reasons` | [§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)'s words |
| `threads` | exactly one thread: every member of the unit in order, and no message of an earlier unit before them; the reply descriptor only where the account can send, its `replies` setting is on, and the unit is a native thread or its stream's newest unit ([§AR-forge.4](AR-forge.md#4-the-reply-descriptor), [§FS-sending.8](../functional-spec/FS-sending.md#8-the-sender-allowlist-guards-against-mistakes)) |
| `terminal` | never sent ([§FS-interfaces.3.1](../functional-spec/FS-interfaces.md#31-messages)): ephor defines no finality for a conversation, and E2, the change that would, is proposed only after E1 ([§FS-loop.7.2](../functional-spec/FS-loop.md#72-e2-finality-on-a-conversation-proposed-only-after-e1)) |
| message `author` | the author's address in [§FS-names.4.4](../functional-spec/FS-names.md#44-an-author-is-reported-by-address)'s form |
| message `mine` | [§FS-names.4.2](../functional-spec/FS-names.md#42-the-owners-identities-and-mine) |
| message `when` | the time the message was first sent, at the network's full precision (Slack's microsecond `ts`, Matrix's milliseconds), never rounded and never an edit's time |
| message `text` | the newest revision's words, unmarked; for a tombstone, the network's own deletion text where it gives one, else `(message deleted)`; never the deleted words |
| message `attachments` | each file's name, or where the network gives it none a fixed name for its kind (`photo`, `video`, `voice message`, `sticker`, `file`), with its media type and size only where known, never its contents; the key absent where files are not observed, and `[]` only where none is known; for a tombstone `[]` where files are observed, never the deleted files' names ([§FS-record.6.2](../functional-spec/FS-record.md#62-edits-are-revisions-deletions-are-tombstones)) |
| message `reactions` | each reaction's emoji, its users, and `mine` across all the owner's identities ([§FS-names.4.2](../functional-spec/FS-names.md#42-the-owners-identities-and-mine)); absent where the network does not report reactions |
| message `revision`, `edited`, `deleted`, `author_name` | Akoe's own keys, which ephor ignores and `akoe thread` shows; `edited` is true from revision 2, and `edited` and `deleted` are the fields the optional ephor change E3 proposes ([§FS-loop.7.3](../functional-spec/FS-loop.md#73-e3-edits-and-deletions-as-fields)) |

`akoe-forge` never sets `terminal` on a conversation. An episode that closes is
still reported, and nothing in the answer marks it finished: the reader's `m`
hides it only from the overview's unread view, and it stays in the all-items
view and in `ephor feed` until the person retires it ([§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act),
[§FS-loop.3.4](../functional-spec/FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)). No message
carries `react`, because Akoe offers no way to post a reaction, so ephor shows
reactions for reading only.

ephor recognises a message by its author, `when` and text, and a thread by its
first message ([§FS-record.6.2](../functional-spec/FS-record.md#62-edits-are-revisions-deletions-are-tombstones)). A chat unit's order is the network's; a mail
thread's is by `INTERNALDATE`, ties by native id, and Akoe's own message,
shown or not, by the `Date` it was rendered with ([§FS-interfaces.3.4](../functional-spec/FS-interfaces.md#34-titles-links-reactions-and-attachments)).
So `akoe-forge` keeps the order of a unit's messages, never drops its first message, and keeps `when` unique for each
author within it: two messages from one author at the same instant, at the
network's precision, are told apart by adding the smallest step that precision
allows to the later one in native order, the same on every refresh.

**Example.** A Signal contact edits "€100" to "€1,000". The next answer reports
the message with the same author and `when` and the words "€1,000", with no
marker in them and `"revision": 2, "edited": true`. ephor sees an edit of a
message its draft saw and refuses the draft as stale before calling Akoe.

**Example.** In Ana's WhatsApp chat the owner's "See you Friday" at 21:00 is the
last word of `~3`, and Ana's uncaptioned photo at 09:30 the next day opens
`~4`. The next answer reports `15550142@s.whatsapp.net~3` as before, with no
`terminal` and no reply descriptor, and `15550142@s.whatsapp.net~4` titled
`Ana: [photo]`, since WhatsApp gives a photo no file name, holding only its own
messages and the descriptor.

### 2.1 Order and `when` where the table is silent

- A chat unit's network order is taken as the sent time at the network's full
  precision, ties in the order Akoe recorded the messages. A mail thread is
  ordered by the time its server received each message, its `INTERNALDATE`,
  ties by native id.
- When moving a message's `when` by the precision's step collides with a later
  message of the same author, `akoe-forge` moves that one too, by the step,
  until every `when` of that author is unique; the same members in the same
  order are always moved the same way.
- Akoe's own mail reads the same before its Sent copy is read and after
  (reading 2026-12-06), and whichever copy a read finds meanwhile, such as a
  list's that rewrote its `From` (reading 2026-12-07). It is reported from
  its frozen bytes, which its Sent copy holds, as a read of that copy reports
  it, by the account's address, `mine`: `when` the `Date` it was rendered with, and
  `text` its words decoded as every read decodes them, line endings as sent,
  not the request's text. Shown or not, it is placed, and counts toward
  `updated_at`, by that `Date` rather than by an `INTERNALDATE`, which the
  server stamps whenever the copy is filed, a minute or more later where the
  first filing failed; a tie with another message at that second goes by the
  `Message-ID` it was rendered with, the native id its copy is read under
  (reading 2026-12-07). So filing the copy moves neither the row nor a message,
  and ephor neither marks a draft stale nor shows the row unread for it. Where
  the frozen bytes carry no readable `Date`, its acceptance time stands in.
- A mail thread's title is taken by the actor, from the first member by that
  place: the subject the mail index holds for a message the read found, from
  the copy the read reports it from ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent)), the one whose author,
  `Date` and `INTERNALDATE` the read reported, never another folder's copy
  of it; and for Akoe's own mail, the `Subject` of its frozen bytes, or
  where no read has shown it and they cannot be read the request's (reading
  2026-12-07). The reader's
  venue name, the subject of its first message by `INTERNALDATE`, stands in
  only where the index holds no row of that member.

Source: reading 2026-12-05, 2026-12-06 and 2026-12-07; [§AR-forge.2](AR-forge.md#2-messages), [§FS-interfaces.3.1](../functional-spec/FS-interfaces.md#31-messages), [§FS-interfaces.3.4](../functional-spec/FS-interfaces.md#34-titles-links-reactions-and-attachments), [§FS-interfaces.3.4.1](../functional-spec/FS-interfaces.md#341-titles-links-and-words-where-the-list-is-silent).

## 3. `reply`

`akoe-forge` sends the block's account and the request's `target` and `text` to
`akoed`, which admits the request as [§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor) says, its lookup before any
refusal. Every result Akoe can give is an answer on stdout with exit 0:

| Akoe's result | `akoe-forge` prints | ephor then |
|---|---|---|
| accepted now, or found accepted, or found sent by a person | `{"status": "accepted"}` | confirms the saved send and retires the draft |
| `unknown` now, or found `unknown`; or a new request on an account restored and not yet released ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act)) | `{"status": "unknown", "note": "<account>: operation <n> may have reached the network; resolve it with akoe resolve"}`, or for a restored account a note naming the copy | holds the saved send for the person |
| `rejected` by the network; refused as blocked, stale or a used generation; replies off, or an account that cannot send; a full record quota; a keeper that cannot vouch, or a mail reply whose newest message's headers could not be read, with no admitted operation found and no identical request waiting to read them; a descriptor of another account, or of an `akoe` version `akoed` does not know ([§AR-forge.4](AR-forge.md#4-the-reply-descriptor)); a descriptor naming no conversation of a known account that no restore holds ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)) | `{"status": "refused", "note": "<account>: <diagnosis>; nothing sent"}` ([§FS-interfaces.3.2](../functional-spec/FS-interfaces.md#32-reply)) | ends the saved send as not sent, and the draft stays ([§FS-privacy.5.5](../functional-spec/FS-privacy.md#55-a-definite-refusal-releases-the-saved-send)) |

`akoe-forge` turns `akoed`'s errors `refused`, `rejected`, `cannot-vouch` and a
`not-found` whose `of` is `conversation` ([§AR-rpc.1](AR-rpc.md#1-framing), [§AR-rpc.3](AR-rpc.md#3-error-codes)) on a reply into
that `refused`: each
means nothing was sent, which is all ephor's `refused` may mean (its
FS-005-dispatch.13.3). Only an unreachable `akoed` (exit 69), a malformed
request, a `not-found` whose `of` is `account` or `source`, or an account
`unavailable`, out for a restart or with no open store (reading 2026-12-07),
each of which leaves no ledger to look in, or a reply `unavailable` because
an identical one still fetches the newest message's headers, which may yet be
sent ([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), [§AR-networks.4](AR-networks.md#4-mail), reading 2026-12-07), `wrong-socket` and `internal` (exit
70) stay non-zero, the others exiting 1 (reading 2026-12-07); ephor
reads such an exit as uncertainty and keeps the send pending. Every note names
the operation, what moved, or the account's reason, so the person knows where
to look.

**Example.** `p` on a draft: the SMTP session times out after the final `.`.
`akoed` records operation 10 `unknown`; `akoe-forge` prints `{"status":
"unknown", "note": "mail-me: operation 10 may have reached the network; resolve
it with akoe resolve"}`; ephor holds the send and shows the note.

**Example.** On `wa-me`, operation 7 was accepted, operation 10 is `unknown`,
and the keeper has lost its lease. ephor's replay of 7 prints `{"status":
"accepted"}`, and its replay of 10 the `unknown` note naming operation 10. A new
reply that matches neither prints `{"status": "refused", "note": "wa-me: cannot
vouch it has seen the newest messages; nothing sent"}` with exit 0; ephor ends
that send as not sent, and its draft stays.

### 3.1 Notes where the table is silent

- A `refused` note is `akoed`'s error message as it stands, so `akoed`'s
  message is the one that names the operation or what moved
  ([§FS-interfaces.3.2](../functional-spec/FS-interfaces.md#32-reply)).
- A reply answered `rejected` as an answer rather than an error is printed
  `refused`, with its note, or `rejected by the network` when it has none.
- An `unknown` with no note is given the operation's note, or
  `this reply may have reached the network` when no operation is named either.
- `akoed`'s message for a reply the network rejected is
  `operation <n> was rejected by the network: <why>`, or `no reason given` in
  place of `<why>` where the network gave none, so the note names the
  operation.

Source: reading 2026-12-05 and 2026-12-06; [§AR-forge.3](AR-forge.md#3-reply), [§AR-rpc.3](AR-rpc.md#3-error-codes), [§FS-interfaces.3.2](../functional-spec/FS-interfaces.md#32-reply).

## 4. The reply descriptor

The descriptor Akoe puts on a thread is the JSON object
`{"akoe": 1, "account": "<account UUID>", "conversation": <internal key>,
"generation": <n>}`. It names no network id and has no key `provider`, which
ephor reserves. `conversation` is the internal key of the conversation the
store keeps; for a stream that is the whole stream, never one of its units, and
for a thread a merge joined to another, the canonical conversation of the two
([§AR-store.2](AR-store.md#2-the-record-tables)), so both rows carry one descriptor. So
an operation, its lookup and what blocks it belong to the stream
([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)), and a descriptor an older unit carried while it was the newest still
finds its operation ([§FS-sending.5.1](../functional-spec/FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)).

Only a native thread or a stream's newest unit carries the descriptor. It moves
to a new unit when that unit opens, and leaves the older one copy-only. It
changes exactly when the conversation's generation does ([§AR-ledger.5](AR-ledger.md#5-the-generation)),
because ephor treats a changed descriptor as a moved thread and refuses drafts
made before it. On a stream the generation also moves for messages no reported
unit holds, such as room traffic an exchange leaves out, so a draft made before
that traffic is refused: that is the room moving [§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange) intends.

`akoed` refuses a descriptor whose account UUID is not the account's current
one, which is what a pairing to a different identity leaves behind
([§FS-names.4.1](../functional-spec/FS-names.md#41-the-account-namespace)), and one whose `akoe` version it does not know.

**Example.** Conversation 17 at generation 3 carries `{"akoe": 1, "account":
"0b6e…", "conversation": 17, "generation": 3}` on every refresh until a message
arrives; then it carries generation 4, and ephor stales the drafts made at 3.

**Example.** Ana's WhatsApp chat is conversation 22. While `~3` is its newest
unit, `~3`'s thread carries generation 9. Ana's next message opens `~4` and
moves the stream to generation 10; `~4` carries the descriptor and `~3` none. A
send ephor saved from `~3`'s descriptor, and Akoe admitted, is found by the
lookup when replayed; one Akoe never admitted is refused as stale, naming Ana's
message.

## 5. Source blocks

`akoe config sources` prints what Akoe proposes for ephor's configuration, as
one JSON object the person pastes from ([§FS-interfaces.2.3](../functional-spec/FS-interfaces.md#23-a-budget-of-about-ten-sources)):

- `sources`: the status.json block for every source in Akoe's configuration, in
  the order the configuration lists them: `{"provider": "<name>", "command":
  "<path of akoe-forge>", "account": "<account>", "scope": "<scope>",
  "timeout_seconds": <n>}`, with `scope` in every block, `all` for an account
  that is not split unless its configuration names its one scope otherwise, so
  splitting the account later leaves that block byte-identical
  ([§FS-interfaces.1.2](../functional-spec/FS-interfaces.md#12-each-source-has-its-own-block)).
- `private_sources`: the sources proposed for ephor's `work.private.sources`,
  from the ownership each account declares in Akoe's configuration: every
  source of an account that is the owner's own, and every source of an
  organization's account whose scope holds direct conversations, its direct
  scope and any project-owned scope that names a direct chat
  ([§FS-privacy.5.1](../functional-spec/FS-privacy.md#51-ownership-follows-the-source), [§FS-interfaces.2.2](../functional-spec/FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation)).
- `fallback_sources`: `{"me": [...]}`, the sources of the accounts that are the
  owner's own, proposed for the `me` row's `fallback_sources`, so a direct
  conversation that names no project lands under `me` ([§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)). An
  organization account's direct scope is private, and is proposed as a
  fallback of `me` too ([§FS-interfaces.2.3](../functional-spec/FS-interfaces.md#23-a-budget-of-about-ten-sources)).
- `providers`: `{"me": [{"provider": "custom-status", "command": "akoe
  attention", "format": "answer"}]}`, the binding of Akoe's own status row
  ([§AR-forge.7](AR-forge.md#7-the-akoeattention-answer)), which belongs under `me` and never in the site `sources`.
- `rooms_seen`: every distinct room the accounts' conversations carry, spelled
  as `messages` reports it and sorted, each with the accounts that saw it, for
  the person to write into a project row's `rooms`. `akoed` reads it from the
  account stores ([§AR-crates.1](AR-crates.md#1-the-crates)).

The blocks depend on the configuration alone, so printing again after an
unrelated change gives the same bytes for every block: ephor refuses to recover
a saved send when its source's block has changed. The rooms list grows as rooms
are seen. The output goes to the caller only and is never logged
([§FS-privacy.2.3](../functional-spec/FS-privacy.md#23-logs-carry-no-content)), and Akoe never writes ephor's files. A `provider` name is
permanent: a source renamed in Akoe's configuration prints a block ephor takes
for a new source, and the old name's rows, drafts and saved sends stay stranded
under it.

**Example.** `akoe config sources` prints seven blocks, from `mail-me` to
`discord-ag-rooms`. It proposes `mail-me`, `wa-me-direct`, `wa-me-rooms`,
`signal-me` and `slack-ag-direct` as private, and not `slack-ag-rooms` or
`discord-ag-rooms`; the same sources as `me`'s fallback;
and lists `slack:T024BE7LD/C0123ABCD` as seen by `slack-ag`. The owner adds an
eighth account and prints again; the first seven blocks are byte-identical, and
saved sends on them stay recoverable.

### 5.1 Claims beside `me`'s

`fallback_sources` always carries `me`'s key, and also one key for each project
that owns a scope, such as `{"crop-warden": ["wa-org-crop"]}`, since that
project's registry row claims its scope's source ([§FS-interfaces.2.3.1](../functional-spec/FS-interfaces.md#231-claims-timeouts-and-rooms-where-the-printer-is-silent)).

Source: reading 2026-12-05; [§AR-forge.5](AR-forge.md#5-source-blocks), [§FS-interfaces.2.2](../functional-spec/FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation), [§FS-interfaces.2.3](../functional-spec/FS-interfaces.md#23-a-budget-of-about-ten-sources).

## 6. `settle`

`akoe-forge settle` reads `target` as a string, the id it reported for the unit
([§FS-names.1](../functional-spec/FS-names.md#1-conversation-ids)), and sends it with the block's account and scope to `akoed`'s
`settle` method on `send.sock` ([§AR-rpc.2.3](AR-rpc.md#23-settle-acts-at-the-network-and-is-not-an-operation)). `akoed` routes it to the account's
actor, and the adapter's settle act runs ([§AR-overview.4.3](AR-overview.md#43-settle)): on an ordinary
IMAP account, a move of the thread to an archive folder the account's scope
reads ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)).

- When the server took the move, or the thread is already in the archive
  folder, `akoe-forge` prints `{}` and exits 0. It never prints a `status`
  envelope, because ephor's settle answer is an empty object.
- When `akoed` answers `refused`, it exits 1 with one line, `<account>: refused:
  settle: <why>`, which carries the word ephor's line picker looks for
  ([§AR-forge.1](AR-forge.md#1-invocation)). That covers every account with no act to run (a stream, a
  thread on a network with no archive of the owner's own, a mail account whose scope reads no
  archive folder, an IMAP server that does not offer `MOVE`, a Gmail account
  until a Gmail test account has proven the move) and a move the server
  refused.
- When `akoed` answers `failed`, because the move did not finish or its answer
  was lost, it exits 1 with `<account>: settle failed: <why>`. Asking again
  finishes the move, or finds the thread archived, and prints `{}`.
- Settling changes nothing Akoe reports. The actor never edits the unit, its
  episode or its membership, and the done mark ephor writes is what clears the
  row. A later message in an archived thread still reaches `messages`, which is
  what lets `capabilities` declare `settle`.

**Example.** `s` on the row `mail-me:k1` sends `"target": "k1"`; the thread
moves to `Archive` and `akoe-forge` prints `{}`. Bo's reply a week later reaches
the next refresh in `k1`, and the row comes back. `s` on
`wa-me-direct:15550142@s.whatsapp.net~4` exits 1 with `wa-me: refused:
settle: a chat is never archived`, and the reader presses `m` instead.

## 7. The `akoe:attention` answer

Akoe's own troubles reach ephor as one status row ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)), through
ephor's custom-status contract (its FS-006-project-interface.4) rather than the
forge protocol. `akoe-forge` declares no `notices` and answers none, so this
row is the only way Akoe's own troubles reach the feed: ephor reads a notice as
needing the owner only for one of five reasons it knows, and the `me` row's
fallback places conversations only. The site binds a `custom-status` source under `me` with
`"command": "akoe attention"` and `"format": "answer"`. `akoe attention` asks
`akoed` for `attention` on `read.sock` ([§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows)), writes `{"v": 1,
"needs_response": <bool>, "matters": [{"key": "akoe:attention", "kind":
"status", "title": "…", "state": "attention", "time": "…", "data": {"items":
[…]}}]}` to the file `$EPHOR_ANSWER` names, and exits 0.

- The items are `akoed`'s. The unresolved operations come from the `operation`
  table ([§AR-store.3](AR-store.md#3-the-ledger-tables)): every reply or send whose outcome is `unknown` and that
  has no finding, whoever started it. Each is listed with its account, its
  number, its kind, for a `reply` the ephor row whose saved send it is when
  Akoe knows it, and
  `sudo -u akoe akoe resolve <account> <n> sent|not-sent`. It leaves the list
  only when `akoe resolve` records a finding, never because ephor resolved the
  send it saved, which Akoe cannot see ([§FS-loop.4](../functional-spec/FS-loop.md#4-when-a-send-is-unknown)).
- The other items are a gap no person has acknowledged, pairing or quota
  trouble on an account, a restored account no person has released, with `sudo
  -u akoe akoe release-restore <account>`, and an acknowledged gap's receipt for
  the period the person chose.
- `needs_response` is true while any item but a receipt is listed, so always
  while an operation is; a receipt alone never sets it. ephor puts the flag on
  the answer's first matter only, so `akoe:attention` is `matters[0]` and the
  only matter.
- `time` is when an item last joined or left the list, which `akoed` answers
  beside the items. ephor takes a stated `time` as the row's activity on every
  refresh, so a refresh that lists nothing new does not read as movement, and a
  change to the list does.
- When nothing is listed, it writes `{"v": 1, "matters": []}` and exits 0: a
  successful answer that leaves out the key ends the row. It never exits 75,
  which ephor reads as parked, not as an answer.
- It never sets `terminal`, and never lists a merge: merges stay in
  `akoe thread` and the diagnostics. The title gives the count of items that ask
  for the person and the first one's diagnosis. The title and the items name
  only accounts, operation numbers, intervals, commands and the ephor row ephor
  already holds, never a message's words or subject, because the row runs on
  ephor's shared `custom-status` provider, which no site lists as private
  ([§FS-privacy.5.1](../functional-spec/FS-privacy.md#51-ownership-follows-the-source)).
- When `akoed` cannot be reached, `akoe attention` exits 69, and ephor keeps the
  last answer, marked stale.

**Example.** Operation 10 on `mail-me` came through `akoe-forge reply` at 09:12
and is `unknown`, and Akoe has just found that `k4` names the same thread as
`k3`. `akoe attention` writes `{"v": 1, "needs_response": true, "matters":
[{"key": "akoe:attention", "kind": "status", "title": "Akoe: 1 needs you:
mail-me operation 10 may have reached the network", "state": "attention",
"time": "2026-12-05T09:12:00Z", "data": {"items": [{"account": "mail-me",
"item": "operation", "operation": 10, "kind": "reply", "row": "mail-me:k1", "since":
"2026-12-05T09:12:00Z", "resolve": "sudo -u akoe akoe resolve mail-me 10
sent|not-sent", "asks": true}]}}]}`, and says nothing of the merge. The owner
resolves the send in ephor alone, and the row stays, flagged. Once `sudo -u
akoe akoe resolve mail-me 10 sent` records the finding, the next refresh writes
`{"v": 1, "matters": []}`, and the row ends.

### 7.1 The answer where this is silent

`akoe attention` passes the items as `akoed` serializes them, `item` included
([§AR-rpc.2.5](AR-rpc.md#25-what-the-wire-carries-where-the-table-is-silent)). When `akoed` answers no time of change, `time` is the newest
item's `since`. The title's words, and what it does with no `$EPHOR_ANSWER`,
are [§FS-interfaces.8.1](../functional-spec/FS-interfaces.md#81-the-titles-words-and-a-run-at-a-terminal).

Source: reading 2026-12-05; [§AR-forge.7](AR-forge.md#7-the-akoeattention-answer), [§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows).
