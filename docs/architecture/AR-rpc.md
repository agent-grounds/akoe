# AR-rpc: clients speak one JSON request per connection over three sockets whose paths are the permissions

The local protocol between the thin clients and `akoed`
([§AR-overview.2](AR-overview.md#2-users-groups-and-sockets)). The crate `akoe-rpc` defines every request and answer as
Rust types with serde, the framing, and a blocking client; `akoed`, `akoe` and
`akoe-forge` all depend on it, and nothing else defines a message.

## 1. Framing

A client connects, writes one JSON object and a newline, and reads one JSON
object and a newline; then both sides close. A request carries `"v": 1` and a
`method`. An answer is `{"ok": …}` or `{"error": {"code": …, "message": …,
"operation": …}}`; a `not-found` error also carries `of`, which names what was
not found: `source`, `account`, `conversation` or `operation`. A method sent on the wrong socket is answered with the error
`wrong-socket`, so the socket, not the method name, is what grants.

One method streams: `pair` writes progress objects (a QR payload, a pairing
code, a prompt for a password, the activation's scope choices) before its final
answer, each on its own line
with `"progress": …`.

**Example.** `akoe operation --account mail-me 41` writes
`{"v":1,"method":"operation","account":"mail-me","number":41}` to `read.sock`
and reads `{"ok":{"number":41,"state":"accepted",…}}`.

### 1.1 `pair` reads the person's answers on its own connection

`pair` is the one method whose client writes more than its request. Each
progress object is `{"progress": {"kind": …}}`, of kind `qr`, `code`, `prompt`,
which carries `secret` for a password the client does not echo, `choice` or
`confirm`. Each of the last three waits for one line from the client on the
same connection, `{"answer": …}`, before `akoed` writes its next: the text
typed at a prompt, the ids of the options chosen, or yes or no to the
confirmation. A no ends the pairing and writes nothing ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope)).

**Example.** Pairing `mail-small`, `akoed` writes a `prompt` with
`"secret": true`. The client reads the app password with echo off and writes
`{"answer": {"kind": "text", "text": "…"}}`, and only then does `akoed` connect
to the server ([§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act)).

Source: reading 2026-12-05; [§AR-rpc.2](AR-rpc.md#2-methods)'s `pair` row, which needs the person's choices and confirmation while [§AR-rpc.1](AR-rpc.md#1-framing) frames one request per connection; [§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act).

## 2. Methods

Each method is answered on one socket only, and what it answers is decided in
`akoed`: a client renders the answer and holds no rule of its own.

| Method | Socket | Request | Answer |
|---|---|---|---|
| `messages` | read | account, scope | the units in scope ([§AR-rpc.2.1](AR-rpc.md#21-a-unit-is-what-the-read-methods-answer)), or an error naming why the source cannot vouch |
| `thread` | read | account, a thread's, unit's or stream's id | the thread, or for a unit's or stream's id the whole stream, with each message's unit, each unit's seal, the operations behind Akoe's own messages and the ids merged with it ([§AR-rpc.2.1](AR-rpc.md#21-a-unit-is-what-the-read-methods-answer), [§FS-interfaces.4.2](../functional-spec/FS-interfaces.md#42-akoe-thread)) |
| `operation` | read | account, number or caller key | the operation and its evidence ([§FS-interfaces.4.3](../functional-spec/FS-interfaces.md#43-akoe-operation)); on an account restored and not yet released, a number or key the ledger lacks is answered with the restore hold's `unknown`, naming the copy's date, with `"operation": null`, never `not-found`, so `akoe` exits 6 and not 5 ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act), [§AR-store.5](AR-store.md#5-quota-backup-and-purge)) |
| `wait` | read | account, cursor | the new cursor and the units that moved ([§FS-interfaces.4.4](../functional-spec/FS-interfaces.md#44-akoe-wait)); the cursor is opaque to the caller and is the account's observation sequence ([§AR-store.2](AR-store.md#2-the-record-tables)) with the time the account was last restored, if ever: a cursor from before a restore names sequence numbers the copy may issue again, so it is one Akoe can no longer compare |
| `status` | read | none | per account: whether it vouches and why not, gaps, quota, `unknown` operations |
| `attention` | read | none | the items of Akoe's own status row, never a merge ([§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows)) |
| `config-show` | read | none | per account: its declared scope and confirmed start date, the rooms seen with each one's attention mode, every exclusion (direct conversations, and mail senders by address), the native threads whose parent room could not be established, its allowed senders, what its network cannot report, and every acknowledged gap's interval ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope), [§FS-record.7.1](../functional-spec/FS-record.md#71-attention-per-room-and-exclusion-by-name), [§FS-names.3.1](../functional-spec/FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it), [§FS-record.3.4](../functional-spec/FS-record.md#34-gaps)) |
| `config-sources` | read | none | what Akoe proposes for ephor's configuration: the status.json blocks, the sources to list as private, the fallback claims, `me`'s status provider, and the rooms seen ([§AR-forge.5](AR-forge.md#5-source-blocks), [§FS-interfaces.2.3](../functional-spec/FS-interfaces.md#23-a-budget-of-about-ten-sources)) |
| `reply` | send | account, descriptor, text | the outcome ([§AR-forge.3](AR-forge.md#3-reply)) |
| `send` | send | account, as, caller key, recipients and subject or a descriptor, body, label | the outcome and the conversation ([§FS-interfaces.4.1](../functional-spec/FS-interfaces.md#41-akoe-send)) |
| `settle` | send | account, scope, a unit's id | done, `refused` with the account's diagnosis, or `failed` when the move did not finish ([§AR-rpc.2.3](AR-rpc.md#23-settle-acts-at-the-network-and-is-not-an-operation)) |
| `pair` | admin | account | progress (a QR or a code, then the activation's choices, each saying what it leaves out: for mail the folders to read, among them Sent and the archive folder settle needs, then the filtered scope with its start date filled in 30 days back, beside all delivered mail; for a chat account each room seen, `addressed` offered first, and direct chats to exclude), then the verified identity and the scope the person confirmed, which `akoed` writes to the account's configuration; no choice takes effect before that confirmation ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope), [§FS-record.7.1](../functional-spec/FS-record.md#71-attention-per-room-and-exclusion-by-name), [§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)) |
| `retire`, `purge` | admin | account and a unit's id, or a row key | done, naming the unit ([§AR-rpc.2.2](AR-rpc.md#22-a-row-key-is-resolved-in-akoed), [§FS-record.4](../functional-spec/FS-record.md#4-retirement-and-quotas)) |
| `resolve` | admin | account, operation, `sent` or `not-sent` | done ([§AR-ledger.6](AR-ledger.md#6-resolving-an-unknown)) |
| `ack-gap` | admin | account, gap, and optionally how long its receipt is listed | done ([§FS-record.3.4](../functional-spec/FS-record.md#34-gaps), [§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows)) |
| `reset-identity` | admin | account | the new epoch ([§FS-names.4.3](../functional-spec/FS-names.md#43-an-identity-reset)) |
| `backup`, `restore` | admin | directory | the files written or restored ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act)) |
| `release-restore` | admin | account | done |
| `reload` | admin | none | the accounts started, stopped and changed |

**Example.** `akoe config show` prints `config-show`'s answer. For `wa-me` it
reads: direct chats and groups since 2026-11-05; the family group at `all`
and two other groups at `addressed`; the delivery bot's chat excluded; and the
gap from 2026-12-01T08:00Z to 2026-12-01T11:00Z, acknowledged, listed for good.

### 2.1 A unit is what the read methods answer

`messages` and `wait` answer units. A unit is a whole thread, mail or native,
or one episode or exchange of a stream, whose id is `<stream>~<n>`
([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). `thread` takes a thread's id, a unit's id or a
stream's id, and for either of the last two answers the whole stream, closed
and retired units included ([§FS-interfaces.4.2](../functional-spec/FS-interfaces.md#42-akoe-thread)).

- A unit carries a reply descriptor only where it is live: a thread, or the
  newest unit of its stream. An older unit of a stream is copy-only
  ([§FS-sending.4](../functional-spec/FS-sending.md#4-the-thread-generation)). `messages` and `wait` put the descriptor on a live unit only
  where the account can send and its `replies` setting is on, so ephor offers
  an account's drafts as text to copy when replies are off. `thread` puts it on
  a live unit wherever the account can send, because `akoe send --reply-to`,
  which `replies` does not govern, reads it there ([§FS-sending.8](../functional-spec/FS-sending.md#8-the-sender-allowlist-guards-against-mistakes),
  [§FS-interfaces.1.3](../functional-spec/FS-interfaces.md#13-capabilities-do-not-depend-on-configuration)).
- `thread` answers each message with its unit, its revision and whether it was
  deleted, and each unit with when and why it sealed. Each message Akoe sent
  also carries its operation's number and `as` project, joined from the
  operation row by the native id the operation recorded ([§AR-ledger.1](AR-ledger.md#1-an-operations-states)).
- `thread` names every issued id merged with the unit ([§FS-names.1.4](../functional-spec/FS-names.md#14-merged-threads-keep-both-ids)). A merge
  is shown there and in the diagnostics, never in `attention`.
- On a mail account, whose words the store does not keep ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)),
  `thread` reads the thread's messages from the server as an observe does, with
  `EXAMINE` and `BODY.PEEK` on a connection of its own, and answers
  `cannot-vouch` when that read does not finish ([§FS-interfaces.4.2](../functional-spec/FS-interfaces.md#42-akoe-thread)).

**Example.** After Ana's next message opened `~4`, `thread` for `wa-me` and
`15550142@s.whatsapp.net~3` answers the whole stream: `~3`, sealed `closed`,
with no descriptor, and `~4` with the descriptor. The owner's "See you Friday"
in `~3` carries `"operation": 9, "as": "rhei"`, because it went out through
`akoe send --as rhei`.

### 2.2 A row key is resolved in `akoed`

`retire` and `purge` take either the account and a unit's id, or the row key
ephor gives a message row, `<provider>:<id>`, so a site's action on that row
can pass `$EPHOR_ITEM_ID` as it stands ([§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act)).

- `akoed` resolves the provider name through the source names in its own
  configuration, the ones `config-sources` prints. The client holds nothing, so
  it passes the key on unparsed.
- A provider name that no configured source has is `not-found`.
- The answer names the unit retired or purged, so the person sees what the
  action did.

**Example.** The reader picks retire on the row
`wa-me-direct:15550142@s.whatsapp.net~3`. `akoe retire` sends that key;
`akoed` finds `wa-me-direct` in its configuration as account `wa-me`, scope
`direct`, retires the episode, and answers done, naming
`15550142@s.whatsapp.net~3`.

### 2.3 `settle` acts at the network and is not an operation

`settle` puts one unit away at its network, for the reader ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)).
`akoed` answers done once the network accepted; `refused` with the account's
diagnosis when the account cannot settle or the server refused the move, and
nothing moved; or `failed` when the move did not finish, which asking again
finishes ([§AR-networks.2](AR-networks.md#2-the-adapter-traits)).

- It is on `send.sock`, because it changes the network for the person, and a
  deployment that grants reading alone should not settle ([§AR-overview.2](AR-overview.md#2-users-groups-and-sockets)).
- It is not a ledger operation: it takes no caller key, admits nothing, and
  answers no operation number. Settling a unit already settled is done, so a
  settle whose answer was lost is asked again.
- An account that cannot settle refuses at the request, with its diagnosis,
  because what `akoe-forge capabilities` declares cannot differ by account
  ([§FS-interfaces.1.3](../functional-spec/FS-interfaces.md#13-capabilities-do-not-depend-on-configuration)). A stream refuses, and so does a thread whose network has
  no per-thread archive of the owner's own, a Gmail account until a Gmail test
  account has proven the move, an account whose scope reads no archive folder,
  or an IMAP server that does not offer `MOVE`.
- It removes nothing from Akoe's answers and closes no episode; ephor's done
  mark clears the row.

**Example.** On the IMAP account `mail-me`, `settle` for `k1` moves the thread
to Archive and answers done; Akoe reads Archive, so a later reply still
arrives. On `wa-me`, `settle` for `15550142@s.whatsapp.net~4` answers
`refused` with the diagnosis `a chat is never archived`, which `akoe-forge`
prints as `wa-me: refused: settle: a chat is never archived`
([§AR-forge.6](AR-forge.md#6-settle)).

### 2.4 `attention` lists what Akoe's status row shows

`attention` answers the items of Akoe's own status row, `akoe:attention`
([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)). `akoed` decides what is listed, and `akoe attention` only
turns the items into ephor's custom-status answer, so one place decides.

Each item names its account, the time it began, the command that resolves it,
and whether it asks for the person. Beside the items `attention` answers when
an item last joined or left the list, worked out from the times the record
keeps: when each item began, and when a finding, an acknowledgement, the end of
a receipt, a release or the clearing of a pairing or quota trouble took one off
([§AR-store.2](AR-store.md#2-the-record-tables)). Where no record keeps the time, `akoed` does (reading
2026-12-07): an account whose store did not open is listed from when it first
did not, and a `reload` that fails to open it again lists nothing new; the
moment a `reload` or a `restore` opens it, or it leaves the configuration, takes
its item off, and so does the moment a `reload` drops an account whose record
listed anything; the moment a `reload` adds an account whose record lists
anything puts its items on, since the times its record keeps may be older
than the moment they left, which the person may have read (reading
2026-12-07). `akoed` keeps those moments while it runs, so after a restart
the time falls back to the newest the records keep, never later than the one
answered before. The items are:

- every `unknown` operation with no finding, whoever started it: its number,
  whether it is a reply or a send (the operation's kind), and, for an operation
  of kind `reply`, which came through `akoe-forge reply`, the ephor row whose
  saved send it is, when Akoe knows it; a `send` lists no row
  ([§FS-loop.6](../functional-spec/FS-loop.md#6-programs-go-round-without-ephor)). It always asks for the person, and it stays
  listed after a resolution in ephor alone, because ephor tells Akoe nothing
  ([§FS-loop.4](../functional-spec/FS-loop.md#4-when-a-send-is-unknown));
- every gap no person has acknowledged ([§FS-record.3.4](../functional-spec/FS-record.md#34-gaps));
- pairing or quota trouble on an account ([§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act), [§FS-record.4.3](../functional-spec/FS-record.md#43-a-full-quota-fails-the-source));
- a restored account no person has released, from when it was restored until
  `release-restore`, which always asks for the person ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act));
- an account whose store did not open again at a `reload` or a `restore`, from
  the first time it did not until a `reload` opens it, resolved with `sudo -u akoe akoe reload`,
  which always asks for the person ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row), reading 2026-12-06);
- an acknowledged gap's receipt, for the period the person gave `ack-gap`,
  which never asks for the person.

No merge is listed: a merge asks nothing of the person, and `thread` and the
diagnostics hold every one. An empty list means there is no row. No item
carries a message's words. While an account is out for its restart, or for
`akoed`'s stop, its items cannot be read, so `attention` fails `unavailable`,
`<account>: cannot vouch: the account is restarting; ask again`, rather than
answer a list without them, which would end the row; ephor keeps a row whose refresh failed as it last read
it ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row), reading 2026-12-07).

A reply's ephor row is the provider name of the source whose scope holds the
unit the operation answered, the one its row records ([§AR-store.3](AR-store.md#3-the-ledger-tables)), from
Akoe's own configuration, joined to that unit's reported id. An operation
admitted on a conversation of a merge set after the merge came through the
descriptor every row of the set carries ([§AR-forge.4](AR-forge.md#4-the-reply-descriptor)), so Akoe does not know
which row its send was saved on, and the item names no row rather than the
canonical one. It never comes from a request's `provider`,
which `akoe-forge` never parses ([§AR-forge.1](AR-forge.md#1-invocation)).

**Example.** Operation 10 on `mail-me` came through `akoe-forge reply` and is
`unknown`, and Akoe has just found that `k4` names the same thread as `k3`.
`attention` answers one item: `mail-me`, operation 10, a reply, since
2026-12-05T09:12:00Z, row `mail-me:k1`, resolved with `sudo -u akoe akoe
resolve mail-me 10 sent|not-sent`, asking for the person. The merge is not an
item. Once operation 10 has a finding the list is empty, and the row goes.

### 2.5 What the wire carries where the table is silent

- **Names.** A method is named on the wire as the table names it, so
  `akoe config show` sends `config-show` and `akoe config sources` sends
  `config-sources`.
- **`messages`** answers `{"precision": …, "units": […]}`: beside the units,
  the finest step its network's times carry, so `akoe-forge` keeps `when`
  unique per author ([§AR-forge.2](AR-forge.md#2-messages)) without asking again.
- **`operation`** answers the operation's `state`, as [§AR-rpc.1](AR-rpc.md#1-framing)'s example
  shows, and its `outcome`, as [§FS-interfaces.4.3](../functional-spec/FS-interfaces.md#43-akoe-operation) shows; the outcome is null
  while the operation is `admitted` or `attempting`.
- **`wait`** answers the cursor as a string no client reads into: `akoed` alone
  spells and compares it. It is `c:<n>`, the account's observation sequence,
  followed on an account ever restored by `/r<n>`, the time of its latest
  restore in nanoseconds since the Unix epoch. A cursor that is empty, does not read, is
  ahead of the sequence, or names an earlier restore or none on an account
  restored since cannot be compared. Beside `cursor` and `conversations` it answers
  `inbound`, whether a message from someone other than the owner was first
  observed after the cursor, and `incomparable`, whether the cursor was one
  Akoe can no longer compare. `akoe` exits 0 when either holds, and 75
  otherwise ([§FS-interfaces.4.4](../functional-spec/FS-interfaces.md#44-akoe-wait)).
- **`send`** answers `ok` whatever the outcome, `rejected` included, because
  its answer names the conversation whatever the outcome ([§FS-interfaces.4.1](../functional-spec/FS-interfaces.md#41-akoe-send));
  the error `rejected` serves `reply` alone ([§AR-forge.3](AR-forge.md#3-reply)). Under a restore's
  hold a new mail is answered with `"operation": null` and
  `"conversation": null`: nothing was admitted, so no id was issued
  ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act)).
- **`retire` and `purge`** take `{"account": …, "unit": …}` or `{"row": …}`,
  the row key as ephor shows it ([§AR-rpc.2.2](AR-rpc.md#22-a-row-key-is-resolved-in-akoed)).
- **`ack-gap`** takes the receipt's period as a whole number of days, or none.
  A period longer than 3650 days, ten years, is refused before anything is
  recorded, so its end is always a time the record can hold (reading
  2026-12-06).
- **`config-sources`** carries `sources`, `fallback_sources` and `providers` in
  ephor's own shapes, as JSON rather than as Akoe's types, because [§AR-forge.5](AR-forge.md#5-source-blocks)
  gives them by example.
- **`attention`** items also carry `item`, naming what each is: `operation`,
  `gap`, `pairing`, `quota`, `restored` or `receipt`, beside the fields
  [§AR-forge.7](AR-forge.md#7-the-akoeattention-answer) shows, since `kind` already names an operation's kind.
  A reply whose row recorded no unit, as one admitted on a thread may not, is
  given the row of its conversation's newest unit, a thread's only one; a
  reply on a stream with no unit recorded is given no row. Each item's
  command is the one [§FS-interfaces.8.1](../functional-spec/FS-interfaces.md#81-the-titles-words-and-a-run-at-a-terminal) lists.

Source: reading 2026-12-05 and 2026-12-06; [§AR-rpc.2](AR-rpc.md#2-methods)'s table and [§AR-rpc.4](AR-rpc.md#4-versions), under which a field is only ever added; [§FS-interfaces.4](../functional-spec/FS-interfaces.md#4-the-command-line-for-programs), [§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows), [§FS-interfaces.4.4](../functional-spec/FS-interfaces.md#44-akoe-wait).

## 3. Error codes

| Code | Meaning | `akoe` exits |
|---|---|---|
| `refused` | admission refused it, or the account cannot do what was asked, such as `settle` on a stream; nothing was admitted or changed | 2 |
| `failed` | a network act that is not an operation did not finish, such as a `settle` whose move was cut off; asking again finishes it | none: no `akoe` command settles |
| `rejected` | admitted, and the network definitively refused it | 3 |
| `cannot-vouch` | the source cannot vouch now | 4 |
| `unavailable` | the account cannot answer now: it is out for a restart, or its store did not open, or `akoed` is stopping, so nothing was looked up, admitted or changed, save what a `reload`, `restore` or pairing under way when the stop began names as done (reading 2026-12-07, [§AR-overview.5.1](AR-overview.md#51-what-a-start-does-where-this-is-silent)); or a mail reply's header fetch did not finish while an identical request waits to fetch them, so nothing was admitted for it and the other may yet be (reading 2026-12-07, [§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), [§AR-networks.4](AR-networks.md#4-mail)) | 4 |
| `not-found` | no such source, account, conversation or operation, named by the error's `of` | 5 |
| `wrong-socket` | this socket does not grant this method | 77 |
| `internal` | a defect in `akoed` | 70 |

A client that cannot connect exits 69, and one refused the admin socket by its
permissions says to run the command as `sudo -u akoe`. An `unknown` outcome is
an answer, not an error, and `akoe` prints it on stdout and exits 6, so a
program that reads only the exit code never takes it for success
([§FS-interfaces.4](../functional-spec/FS-interfaces.md#4-the-command-line-for-programs)). `wait` with nothing new is an answer too, and exits 75.
These exit codes are `akoe`'s own and stay as they are. `akoe operation` is
answered `ok` with the operation's recorded state, and exits by that state and
its finding ([§FS-interfaces.4.3](../functional-spec/FS-interfaces.md#43-akoe-operation)).

`akoe` escapes the one line it writes to stderr, since a message may quote an
outsider's words, as a stale refusal does: `\r\n` or `\n` is written `\n`,
and any other control character as Rust's `escape_debug` writes it, such as
`\t` or `\u{1b}` ([§FS-interfaces.4.5](../functional-spec/FS-interfaces.md#45-what-akoe-prints-when-it-fails), reading 2026-12-07). The message itself
travels whole, and `akoe-forge`'s note carries it as JSON escapes it.

`akoe-forge reply` answers ephor a typed outcome instead ([§AR-forge.3](AR-forge.md#3-reply)):
`refused`, `rejected`, `cannot-vouch` and a `not-found` whose `of` is
`conversation` become `{"status": "refused", "note": …}` with exit 0, the note
built from the error's message, beside `accepted` and `unknown`. Only a failure
to connect, a request `akoe-forge` cannot parse, a `not-found` whose `of` is
`source` or `account`, `unavailable`, `wrong-socket`
and `internal` stay non-zero, because then Akoe could not answer at all: with no
account, or none whose store is open now, it has no ledger to look in.
`akoe-forge messages` and `settle` keep every error a non-zero exit, as ephor's
contract asks of them ([§AR-forge.1](AR-forge.md#1-invocation)).

**Example.** crop-warden's `akoe send` is refused because its key is already in
the ledger with other words. It exits 2 and prints `mail-sourcing: refused: key
lead-12-outreach-1 is operation 41 with a different body`. A reply through
`akoe-forge` on `slack-ag-rooms`, whose account `slack-ag` cannot send, is
answered `refused` too, and `akoe-forge` prints `{"status": "refused", "note":
"slack-ag: this account cannot send; nothing sent"}` with exit 0.

### 3.1 What answers the cases the table leaves out

- A request `akoed` cannot read, or one of a version it does not speak, is
  answered `internal`: the clients and `akoed` ship from one release
  ([§AR-rpc.4](AR-rpc.md#4-versions)), so it is a defect on one side of the socket. For an unknown
  version the error also carries `versions`, the versions `akoed` speaks.
- `resolve` refuses a finding that differs from the one an operation already
  has, and a finding on an operation that is not `unknown`; both are `refused`.
  A number the ledger lacks is `not-found` of `operation`. The same finding
  again is done ([§AR-ledger.6.1](AR-ledger.md#61-a-finding-asked-for-again)).
- `not-found` names no gap, so `ack-gap` on a gap the account lacks is
  `refused`, `no gap <n> on this account; nothing acknowledged`, and on a gap
  already acknowledged is `refused`, naming when.
- A read on an account with no adapter is `cannot-vouch`, its message
  `cannot vouch: <what is missing>`, since the account cannot vouch now
  ([§FS-record.1.2.1](../functional-spec/FS-record.md#121-what-a-source-that-cannot-vouch-says)). A `settle` there is `internal`, naming what is missing: no
  refusal says why such an account cannot settle, and the answer is about its
  setup, not the server.
- A `reply` or `send` on an account with no adapter runs admission all the
  same, as on an account that cannot send (reading 2026-12-06): the lookup
  reads only the ledger, so what Akoe already admitted is answered as
  recorded, a restored account holds anything new, and anything else new is
  refused at the Allowed step, "this account cannot send" ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)). It is
  never `internal`, because the ledger holds the answer whatever the setup.

Source: reading 2026-12-05 and 2026-12-06; [§AR-rpc.3](AR-rpc.md#3-error-codes), [§AR-rpc.4](AR-rpc.md#4-versions), [§AR-ledger.6](AR-ledger.md#6-resolving-an-unknown), [§FS-record.3.4](../functional-spec/FS-record.md#34-gaps).

### 3.2 How a client reads an answer

A client reads the answer line as bytes, at most 64 MiB of it, the frame's
limit on either side, and only then as UTF-8 and as the JSON its method
answers. What arrived before the connection ended decides the exit:

- Nothing at all is a connection that broke, as when `akoed` dies under the
  request: 69, `the connection to akoed failed: connection closed before akoed
  answered`. So is a read that fails or times out.
- An answer begun and ended without its newline was cut off part way through,
  and cannot be read: 70, `akoed's answer cannot be read: akoed's answer was
  cut off after <n> bytes`.
- A line that reaches 64 MiB unended, or one that is not UTF-8 or not the
  answer's JSON, cannot be read either: 70, its words naming which. The limit
  is checked before the line is decoded, so an answer the limit cuts inside a
  character still says `akoed's answer runs past 67108864 bytes`, never that
  the connection failed.

**Example.** `akoed` killed while it writes a long `messages` answer leaves
`{"ok":[{"id":"k1",…` without its newline. `akoe-forge messages` prints
`mail-me: akoed's answer cannot be read: akoed's answer was cut off after
<n> bytes` and exits 70, and ephor marks the source broken, not Akoe down
([§FS-interfaces.1.1.1](../functional-spec/FS-interfaces.md#111-how-akoe-forge-is-named-and-how-it-fails)).

Source: reading 2026-12-06; [§AR-rpc.1](AR-rpc.md#1-framing), [§AR-rpc.3](AR-rpc.md#3-error-codes), [§FS-interfaces.1.1.1](../functional-spec/FS-interfaces.md#111-how-akoe-forge-is-named-and-how-it-fails), which
keeps 69 for a connection closed before `akoed` answers and 70 for an answer
`akoe-forge` cannot read.

### 3.3 How a request is written and read

The frame's limit holds the request too, and the same reading answers it
(reading 2026-12-06):

- `akoed` reads the request line as bytes, at most 64 MiB of it, and only then
  as UTF-8 and as JSON. A line that reaches 64 MiB unended is answered
  `internal`, `the request runs past 67108864 bytes`, even where the limit cuts
  inside a character, and a line that is not UTF-8 `internal`, `the request is
  not UTF-8: <why>`. Each is logged `request outcome=unreadable`, as any request
  `akoed` cannot read is ([§AR-rpc.3.1](AR-rpc.md#31-what-answers-the-cases-the-table-leaves-out)), and none is dropped without an answer.
- A client never writes a request longer than the frame. It answers it itself,
  before it connects, with the answer `akoed` would give: `internal`, `the
  request runs past 67108864 bytes`, exit 70. Nothing reaches `akoed`, so
  nothing is admitted.
- A request whose write fails is not yet a connection that broke: `akoed`
  answers a request it cannot read and closes, so the client still reads its
  answer, and only nothing at all is 69 ([§AR-rpc.3.2](AR-rpc.md#32-how-a-client-reads-an-answer)).

**Example.** crop-warden's `akoe send` with a 65 MiB body file exits 70 with
`mail-sourcing: the request runs past 67108864 bytes`, never 69, so a program
reading only the exit code does not retry a send that cannot succeed
([§FS-interfaces.4.1.1](../functional-spec/FS-interfaces.md#411-recipients-the-body-and-answers-the-example-leaves-out)).

Source: reading 2026-12-06; [§AR-rpc.3.1](AR-rpc.md#31-what-answers-the-cases-the-table-leaves-out), [§AR-rpc.3.2](AR-rpc.md#32-how-a-client-reads-an-answer), [§FS-interfaces.4](../functional-spec/FS-interfaces.md#4-the-command-line-for-programs), which keeps 69 for
Akoe not running or not reachable.

## 4. Versions

`v` is the protocol version. `akoed` answers a request with an unknown `v` with
an error naming the versions it speaks, and the clients and `akoed` ship from
one release, so a mismatch means a half-done upgrade. A field is only ever
added, with a default; renaming or removing one is a new version.
