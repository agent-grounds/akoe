# AR-store: one SQLite file per account, its tables split into record and cache

How [§FS-record.2](../functional-spec/FS-record.md#2-the-per-account-record) is laid out. The crate is `akoe-store`; it owns the schema,
its migrations and every query, and nothing else in Akoe writes SQL. The
account's actor holds the only connection ([§AR-overview.3](AR-overview.md#3-account-actors)).

## 1. The file

Each account's store is `~/.local/state/akoe/<account>/store.sqlite` under
Akoe's home, in WAL mode with `synchronous = FULL`, so a committed transaction
survives a power cut. The schema version is in `PRAGMA user_version`; `akoed`
migrates forward on start and refuses a store newer than itself. A migration
never drops a record table's rows. Neither a migration nor an adapter upgrade
re-spells a room already stored, or changes an issued id or a unit's ordinal: a
room keeps the canonical spelling it was first reported with
([§FS-names.3.1](../functional-spec/FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)), and a key moves only by a person's deliberate decision
([§FS-names.1.3](../functional-spec/FS-names.md#13-an-issued-id-never-changes)).

**Example.** `akoed` 0.3 starts on a store at version 2 and migrates it to 3 in
one transaction before recovery runs; the room `discord:7/42` stored at version
2 keeps that spelling. `akoed` 0.2, started on that store afterwards, refuses
with `mail-me: store version 3 is newer than this akoe`.

## 2. The record tables

The record cannot be rebuilt from the network ([§FS-record.2.2](../functional-spec/FS-record.md#22-record-and-cache)):

| Table | One row per | Holds |
|---|---|---|
| `account` | store | the internal UUID, the verified remote identity, the identity epoch ([§FS-names.4](../functional-spec/FS-names.md#4-accounts-and-identity)), the expiry of the session or OAuth grant where the network or the grant states one, which the pairing warning reads ([§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act)), and, for an account restored from a copy, when it was restored, the copy's date and when a person released it ([§AR-store.5](AR-store.md#5-quota-backup-and-purge)) |
| `conversation` | native thread or stream | an internal integer key that never changes, the reported id for the current identity epoch, whether it is a thread or a stream, the room it is in, spelled as that room was first reported ([§FS-names.3.1](../functional-spec/FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)); a mail thread's room is set once, by its first operation with a label recorded `accepted` or found `sent` ([§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)), which changes the room it is in and never a room's spelling; when Akoe first saw it, the generation; for a mail thread, when it was first selected and the version of the declared scope it was selected under, which keeps it selected while that scope stands ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)) |
| `unit` | issued unit | what a source reports of a conversation ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)) |
| `alias` | native form | a native id (a `Message-ID`, a JID, a LID, a Gmail thread id) and the conversation it belongs to |
| `person_alias` | native form of a person | a native id of a person (a phone JID, a LID, a Signal number or service id, a Slack, Discord or Matrix user id) and the form first reported for that person: the author keeps that form ([§FS-names.4.4](../functional-spec/FS-names.md#44-an-author-is-reported-by-address)), and a native mention, reply or quote is matched through these rows against the owner's identities ([§FS-names.4.2](../functional-spec/FS-names.md#42-the-owners-identities-and-mine), [§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)) |
| `merge` | late-found join | two conversation keys that are one thread, when that was found, and the generation the merge advanced the set to ([§FS-names.1.4](../functional-spec/FS-names.md#14-merged-threads-keep-both-ids)) |
| `observed` | message seen | the conversation and the unit that holds it ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)), the native id, the author, `mine`, whether it natively addresses the owner, its native task and whether that task is open (where the network has tasks), the sent time at the network's full precision, the observation sequence, the generation; for a kept network also the words ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)) |
| `revision` | edit | the message, the revision number, the words where they are stored, the time, the generation |
| `tombstone` | deletion | the message, the time, the network's own deletion text where it gave one ([§FS-record.6.2](../functional-spec/FS-record.md#62-edits-are-revisions-deletions-are-tombstones)), the generation |
| `reaction` | reaction | the message, the emoji, the reacting user, whether that user is one of the owner's identities ([§FS-names.4.2](../functional-spec/FS-names.md#42-the-owners-identities-and-mine)), when it was added and when removed; record on a keeper, cache on a reader ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)) |
| `operation`, `follow_up` | operation | [§AR-store.3](AR-store.md#3-the-ledger-tables) |
| `gap` | unrecoverable interval | the interval, when it was found, who acknowledged it and when, and the period the person chose for its receipt, if any ([§FS-record.3.4](../functional-spec/FS-record.md#34-gaps)) |
| `trouble` | pairing or quota trouble on an account | its kind (a session or grant lost, an expiry within the account's warning period, a quota past its warning level, a quota full), when Akoe first found it and when it cleared; `attention` reads its times here ([§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows), [§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act), [§FS-record.4.3](../functional-spec/FS-record.md#43-a-full-quota-fails-the-source)) |
| `cursor` | adapter cursor | a keeper's committed frontier, Matrix's sync token |

A message natively addresses the owner when it mentions one of the owner's
identities, or replies to or quotes one of the owner's messages
([§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason), [§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). The generation on an `observed`, `revision`,
`tombstone` or `merge` row is the generation it advanced the conversation to
([§AR-ledger.5](AR-ledger.md#5-the-generation)). A row that advanced nothing, such as Akoe's own message read back
and correlated with its operation, records none, and the Stale step never
names it: the operation that advanced the generation is named instead. So
the stale refusal names the first fact after a draft's generation
([§FS-sending.5.3](../functional-spec/FS-sending.md#53-a-stale-never-sent-draft-is-refused)), and whether a retired unit comes back is a comparison
([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)).

`akoe thread` and the diagnostics show a `merge` row
([§FS-interfaces.4.2](../functional-spec/FS-interfaces.md#42-akoe-thread)); `akoe:attention` never does, because a merge asks nothing of
the person ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)).

A `merge` row makes its conversations one set whose canonical conversation is
the oldest, the one with the lowest internal key, so both rows report one
thread with one descriptor and one generation ([§FS-names.1.4](../functional-spec/FS-names.md#14-merged-threads-keep-both-ids)):

- In the transaction that records the merge, the set's generation becomes one
  past the greater of the two, because each row then shows messages a draft on
  it never saw, and its descriptor changes ([§AR-forge.4](AR-forge.md#4-the-reply-descriptor)). From then on the
  canonical conversation's generation is the set's, and every fact on either
  conversation advances it.
- Both rows' descriptors name the canonical key. The lookup matches an operation
  recorded under the descriptor's own key at any generation, so a send saved
  through a row's earlier descriptor is still found, and one recorded under
  the other key from the merge's generation on, where the two count as one
  (reading 2026-12-06): before it each counted on its own, so the same
  generation of the two rows was two destinations. The Blocked step reads
  every operation of the set; the Stale and Used-generation steps read the
  descriptor's counter as the lookup does ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)).
- A message observed after the merge joins the canonical conversation's unit,
  and each row's unit reports the members of both, so a new message appears in
  both rows, and an inbound one brings back either if a person had retired it
  ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)).

An acknowledged `gap` row is never deleted: it is the account's permanent
exception to coverage, which `akoe config show` lists. Acknowledging a gap
changes no lease state ([§AR-networks.3](AR-networks.md#3-the-lease)), so a keeper that cannot vouch now still
fails after it; the receipt period bounds only how long `akoe:attention`
mentions the acknowledgement.

The reported id is derived from the internal key and the epoch, so an identity
reset ([§FS-names.4.3](../functional-spec/FS-names.md#43-an-identity-reset)) changes reported ids by moving the epoch and leaves every
internal key, alias and operation as it was. A unit's id follows its
conversation's ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)), so a reset keeps every ordinal.

**Example.** Conversation 17 is reported as `k17` in epoch 1. After a reset it is
reported as `k17b` in epoch 2; operation 41, which names conversation 17, is
still found by a descriptor issued in epoch 1, because the descriptor carries
the key 17 ([§AR-forge.4](AR-forge.md#4-the-reply-descriptor)).

### 2.1 A unit is what a source reports, and a message joins one once

A `conversation` row is the physical conversation: a native thread, or a stream
such as a WhatsApp chat or a Slack DM's top level. A `unit` row is one issued
unit of it, which a source reports as one row: the thread itself, an episode of
a stream ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes)), or an exchange in a room read `addressed`
([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). The aliases, the generation, the operations and `unknown`
blocking belong to the conversation, so every unit of a stream shares them and
the ledger stays keyed by the conversation ([§AR-ledger.5](AR-ledger.md#5-the-generation)).

A `unit` row holds:

- its conversation's key and its ordinal `n`. A stream numbers its units from 1,
  episodes and exchanges in one sequence, never reuses an ordinal, and reports
  each as the stream's id followed by `~<n>`. A native thread has exactly one
  unit, reported under the thread's own id.
- its kind: `thread`, `episode` or `exchange`.
- when it opened, and, for a unit of a stream, the scope it was reported under
  for a split account and the attention mode its room was read in then; the
  mode is empty for a direct conversation, which has no mode. A native thread's
  unit records neither: which source answers it, and whether its room's mode
  admits it, are worked out at each answer from its current room and the
  current configuration, under the same id ([§FS-names.6](../functional-spec/FS-names.md#6-a-thread-that-changes-scope-changes-its-key)).
- its title, fixed when it opened, and rewritten only when a revision or a
  tombstone lands on the message it was taken from ([§FS-interfaces.3.4](../functional-spec/FS-interfaces.md#34-titles-links-reactions-and-attachments)). A mail thread stores
  none: its first subject is read with it at every refresh ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)).
- the time of its newest message, revision or tombstone, which is its
  `updated_at`; for a mail thread, the latest server receipt time of its
  members ([§AR-forge.2](AR-forge.md#2-messages)).
- when it sealed, and why: `closed`, the natural close of an episode or an
  exchange ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes)); or `mode` or `scope`, a forced seal when the room's
  attention mode or the declared scope changed, which is not a natural close
  ([§FS-names.6](../functional-spec/FS-names.md#6-a-thread-that-changes-scope-changes-its-key)). A native thread's unit never seals.
- its retirement: who, when, and the conversation's generation at that moment
  ([§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act)).

A partial unique index allows one unsealed unit per conversation, so a stream
has at most one open episode or exchange. A sealed unit takes no new member, and
the next message that needs a unit opens the next ordinal.

`observed.unit` is a message's membership. It is written once, when the
message joins a unit, and never changed or cleared: for an episode in the
transaction that records the message, and for an exchange then or in the
transaction that records a later answer of the owner's in the same open
exchange that brings it in, which reaches back no further than the owner's
previous answer in that exchange and never before the exchange opened
([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). A message no reported unit holds, such as room traffic an
exchange leaves out, keeps it empty, and its row is kept because it advanced
the generation. The cutter decides membership and the actor commits it with the
record ([§AR-crates.1](AR-crates.md#1-the-crates)). Seals and memberships are record even where the messages and
reactions that decided them are cache, so a rebuilt cache moves no boundary.

Retiring and purging act on a unit ([§AR-store.5](AR-store.md#5-quota-backup-and-purge)). A retired unit is reported
again once the store records, at a generation after its retirement's, an
inbound message that joins it, or a revision or tombstone of one of its messages
whose `observed.mine` is false: inbound is judged by the message's author,
because no adapter reports who deleted a message
([§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act), [§FS-record.6.4](../functional-spec/FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)).

Which attention mode each room is read in, and which conversations are
excluded, is Akoe's configuration, which `akoe-config` reads and a person edits
with `sudoedit -u akoe` ([§FS-interfaces.7](../functional-spec/FS-interfaces.md#7-commands-for-a-person), [§FS-record.7.1](../functional-spec/FS-record.md#71-attention-per-room-and-exclusion-by-name)). The store keeps only
the mode and the scope each stream unit opened under, so a later change of
either seals the stream's open unit, as `mode` or `scope`, and rewrites none
before it. What a sealed unit stored records only what it opened under: which
source answers it now is worked out like a native thread's, and a room set to
`none`, or left in no scope, answers none of its units ([§FS-names.6](../functional-spec/FS-names.md#6-a-thread-that-changes-scope-changes-its-key)). The listing of rooms seen reads each room from
`conversation.room`, with the earliest time Akoe first saw one of its
conversations.

**Example.** Ana's WhatsApp chat is stream 22, `15550142@s.whatsapp.net`,
reported as rows `wa-me-direct:15550142@s.whatsapp.net~<n>`. The owner had
the last word of `~3` at 21:00, and Ana writes at 09:30 the next day, after 12 quiet hours Akoe vouches for. In
one transaction the actor seals unit 3 as `closed`, inserts unit 4 as an
`episode` titled `Ana: Lunch on Friday?`, and records her message in unit 4.
Weeks later the owner retires `~3` at generation 40, and then Ana edits one of
its messages: the revision is recorded at generation 41, `~3` is reported again,
and its members are the ones it had. In a group read `addressed`, the football
talk after the owner's answer to Bo is recorded with no unit, and each of its
messages still advances the group's generation.

#### 2.1.1 How a unit's dates and its return are read

- A unit opened at the sent time of its opening message, where its span starts;
  the opening message is the first the cutter gave it, and a chat unit's title
  is taken from it.
- A natural close is dated when the close rule first held, not when the actor
  noticed it; a forced seal is dated when the actor applied the change
  ([§FS-names.1.5.1](../functional-spec/FS-names.md#151-when-a-close-holds-and-what-it-reads)). When the scope and the mode both changed, or the stream
  left every scope, the forced seal is recorded as `scope`; a change of the
  mode alone is recorded as `mode` ([§FS-names.6.1](../functional-spec/FS-names.md#61-how-a-split-holds-a-conversation-once-and-a-stream-in-no-scope)).
- Whether a retired unit comes back is judged by the account's observation
  sequence ([§AR-store.2.2](AR-store.md#22-how-the-record-tables-are-read-where-the-table-is-silent)): the message, revision or tombstone must be recorded
  after the retirement. That gives the generation's answer for a conversation
  never merged, and stays right across a merge. A message recorded before the
  retirement that joins the unit later, as an owner's answer brings it into an
  exchange, does not bring the unit back.
- The units reported are the ones not retired that hold at least one member.

Source: reading 2026-12-05; [§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once), [§FS-names.6](../functional-spec/FS-names.md#6-a-thread-that-changes-scope-changes-its-key), [§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act).

### 2.2 How the record tables are read where the table is silent

- **Identity reset.** Only an issued id, `k<key>` with its epoch's letters
  ([§FS-names.4.3.1](../functional-spec/FS-names.md#431-how-an-issued-id-names-its-epoch)), moves with the epoch; it is worked out from the key and
  the epoch at every answer and never stored. A network-native id, a native
  thread's or a stream's, carries no epoch, and neither does a unit's id built
  from it, so a reset reports them unchanged, the Open of [§FS-names.4.3.1](../functional-spec/FS-names.md#431-how-an-issued-id-names-its-epoch).
- **Namespace.** Every new store takes a random account UUID. A verified
  identity checked against the store is the first, the same, or a different
  one; on a different one the store changes nothing, and `akoed` starts the new
  namespace ([§FS-names.4.1](../functional-spec/FS-names.md#41-the-account-namespace)).
- **Observation sequence.** One sequence per account, `account.seq`, stamps
  every `observed`, `revision`, `tombstone`, `reaction`, `merge` and
  `operation` fact. It is `wait`'s cursor: what moved after a number is the
  units those facts touched, and whether an inbound message is among them
  ([§AR-rpc.2](AR-rpc.md#2-methods)). A merge touches the thread units of both its
  conversations, whose descriptors it changes; an operation, when it is
  admitted, given its outcome or advances its conversation, touches the unit
  its message joined, or else its thread's unit, so a mail reply accepted
  before any read shows its Sent copy moves its thread (reading 2026-12-07).
- **Revisions, reactions and tasks.** No network gives an edit an id of its
  own, so a revision counts once per message and time. A reaction advances the
  sequence, so `wait` sees it, and no generation; a change of a task's state
  advances neither ([§AR-ledger.5](AR-ledger.md#5-the-generation)).
- **Merges.** A message observed after a merge is recorded under the canonical
  conversation and its thread unit, and every thread unit of the set reports
  the members of all of them. The merge is named by the other conversation's
  reported id. How the ledger's steps read a merge set is [§AR-ledger.2.1](AR-ledger.md#21-where-the-steps-the-list-leaves-out-run-and-how-a-merge-set-is-read).
- **Label room.** A mail thread's room is written once, on its set's canonical
  conversation, when the actor records the first operation with a label
  `accepted` or found `sent` ([§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)).
  Every row of the set reports that room. A merge keeps the canonical's room,
  or carries the joining set's onto the canonical where it has none; where
  both have one, the canonical's stays, since the store keeps no time a room
  was set (reading 2026-12-06).
- **Scope version.** The version a thread was selected under is a 32-bit FNV-1a
  digest of the scope's choices, its start date and its network's choices, not
  its name and not the owner's identities, encoded by hand so it stays the same
  across releases, and never 0. Any change the person makes to the choices
  judges selection again, with no counter to keep ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)).
- **Trouble.** Its kinds are `session-lost`, `expiring`, `quota-warning` and
  `quota-full`, and each is open at most once at a time ([§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows)).
- **Mail aliases.** A mail thread is found by any of its ids: the aliases the
  adapter names for it, and every `Message-ID` observed in it. Each is
  recorded as an alias of the conversation, so a later message that names any
  of them joins it, and two conversations found to hold the same id are
  merged ([§FS-names.1.4](../functional-spec/FS-names.md#14-merged-threads-keep-both-ids), [§FS-names.2](../functional-spec/FS-names.md#2-threading-generic-mail)). The `Message-ID` of each mail operation
  admitted into a conversation joins it at admission, before any read has
  observed it ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor) step 8, reading 2026-12-07).
- **A chat unit's link** is not stored: `url` is what the current read
  supplies ([§FS-interfaces.3.4.1](../functional-spec/FS-interfaces.md#341-titles-links-and-words-where-the-list-is-silent)).

Source: reading 2026-12-05 and 2026-12-06; [§AR-store.2](AR-store.md#2-the-record-tables), [§FS-names.4.1](../functional-spec/FS-names.md#41-the-account-namespace), [§FS-names.4.3](../functional-spec/FS-names.md#43-an-identity-reset), [§AR-rpc.2](AR-rpc.md#2-methods), [§AR-ledger.5](AR-ledger.md#5-the-generation).

## 3. The ledger tables

`operation` holds one row per operation with the fields of [§AR-ledger.1](AR-ledger.md#1-an-operations-states):
number, kind, state and its timestamps, its destination: the conversation key,
which every operation has, the generation for a reply or a `--reply-to` send,
and the caller key for a send ([§AR-ledger.1](AR-ledger.md#1-an-operations-states)); its unit: for a reply or a `--reply-to`
send, the unit that was its conversation's newest when it was admitted, whose
descriptor it came through, and for a chat send, the unit its message joined
once accepted, if any ([§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol)); the request identity and its hash, the frozen bytes, the
assigned native id, the network's id, the caller's uid and project, the
diagnosis, the resolution, and the generation its acceptance or a finding of
`sent` advanced the conversation to, which the stale refusal names like any
other fact ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)). A unique index on the caller key, partial over the
operations that are neither `rejected` nor found `not-sent`, and an index on
(conversation, generation) serve the lookup of [§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor): a definite failure
tried again under its key is a new operation ([§FS-sending.5.1](../functional-spec/FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)), and the lookup
and `akoe operation --key` read the newest operation with that key. `follow_up` holds
each label or Sent filing owed by an accepted operation and its state. An
operation's kind and caller are its origin, which `akoe:attention` shows for an
unresolved one whoever started it ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)), so origin has no column
of its own. Purge ([§AR-store.5](AR-store.md#5-quota-backup-and-purge)) and the ephor row `attention` names
([§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows)) read the operation's unit.

The ledger is record. An identity reset, a retirement and a purge leave it
untouched ([§FS-sending.10.2](../functional-spec/FS-sending.md#102-an-identity-reset-keeps-the-ledger)).

## 4. Words are stored only where the network keeps none

Where the words live depends on the network ([§FS-record.3.1](../functional-spec/FS-record.md#31-what-is-kept)):

| Network | Words in the store | Class |
|---|---|---|
| Mail | none; read from the server at each refresh | the `observed` rows are record, the mail index is cache |
| WhatsApp, Signal | every received message, revision and reaction | record |
| Slack, Discord, Matrix | every message and reaction the session or a history read delivered | cache |

The cache tables are `mail_index` (folder, UIDVALIDITY, UID, `Message-ID`,
references, flags, the date, `INTERNALDATE` and size, the `Subject`, the From,
Reply-To, To and Cc addresses in lower case, the Bcc addresses too for a message in Sent,
whether it carries list or bulk headers such as `List-Id`, and its `List-Post`
address where it has one), `mail_gone` (the native ids of recorded mail
messages known gone from every declared folder, which a reply never answers;
once it is deleted, a read that finished listing every declared folder marks
again each recorded message whose id no search finds, received and dated in
the days its listing covers, that no row there locates,
[§AR-networks.4](AR-networks.md#4-mail); decided 2026-12-06), `mail_dropped` (the native ids of mail
messages whose index rows a read dropped, kept until a read that finished
marks them gone or finds a row of them, which still marks what that sweep
cannot judge, [§AR-networks.4](AR-networks.md#4-mail); decided 2026-12-06),
`chat_cache` (a
session network's messages), and on a reader `reaction`. Deleting every cache
table changes nothing but the cost of the next answer and what
[§FS-record.2.2](../functional-spec/FS-record.md#22-record-and-cache) names: the store's size, which `status` reports and
the quota measures, and with it whether the quota is full ([§AR-store.5.1](AR-store.md#51-how-the-quota-a-copys-date-and-purge-are-read)),
what the read that rebuilds it sees past the network's edit window, and a mail
reply whose newest message is a deleted mail no search finds, refused until a
read has finished and, where that read cannot judge the mail, while it is the
newest ([§AR-networks.4](AR-networks.md#4-mail), decided 2026-12-06); a test deletes them and compares
([§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec)). Units, memberships and stored titles are record on every
network ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)), so a rebuilt cache regroups and retitles nothing.

`mail_index`'s addresses let a label room's `mentioned` ([§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)) and the
offered mail scope ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)) be worked out without fetching headers
again, and its subject, addresses and references are what a mail reply is
rendered from ([§AR-networks.4](AR-networks.md#4-mail)). The people the owner has written to are derived, never stored: the To,
Cc and Bcc of every message in Sent, whatever its date, read from `mail_index`,
and the recipients of every operation recorded `accepted` on the account, read
from its frozen bytes ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation), [§AR-networks.4](AR-networks.md#4-mail)). They select only threads not yet
selected: a thread already selected stays so by its `conversation` row, which is
record, so a Sent copy deleted later takes nothing out of the answer. Like every address in the store, these never reach a log
([§FS-privacy.2.3](../functional-spec/FS-privacy.md#23-logs-carry-no-content)).

**Example.** The `slack-ag` store is copied to a new host without its
`chat_cache`. The first refresh reads Slack's history for each declared
conversation, refills the cache, and answers the same rows with the same ids,
because the ids, aliases, units, memberships and generations are in the record.

### 4.1 How the mail index and the people written to are read

- The ids a message names in `References` and `In-Reply-To` are indexed in a
  side table, `mail_index_name`, whose rows go with their message's row, so a
  selected thread is completed from the index ([§AR-networks.4](AR-networks.md#4-mail)) without reading
  the references again.
- The recipients of an operation recorded `accepted` are read from the `To`,
  `Cc` and `Bcc` of its frozen bytes, in lower case, by a small header parser.
  Which folder is Sent, whose index rows count, the caller names
  ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)).
- The native ids of Akoe's own messages no read has shown are those of the
  operations recorded `accepted` that no `observed` row is correlated with,
  across the account, the ones a mail answer shows from their frozen bytes
  ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent), reading 2026-12-07).
- The threads already selected that the reader is given list, for each, the
  set's aliases and its observed native ids, so a Gmail thread id may stand
  among them though it is no `Message-ID`.
- The reader of a scope of an account split by label is also given every
  thread in a label room, whichever scope selected it: the canonical
  conversation of each set with a room, its label, and the set's ids, read as
  above ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent)) (reading 2026-12-06).
- The recorded messages whose ids no server search finds, a digest or an id
  holding a byte past 7-bit ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent)), are indexed by a partial index
  of `observed`, `observed_unsearchable`, on when the server received each,
  when it was sent, and the id, added by schema version 4. A read's sweep for those no declared
  folder holds ([§AR-networks.4](AR-networks.md#4-mail)) walks that index from the read's first day and
  looks each id up in `mail_index` by `Message-ID` and in `mail_gone`, so it
  is one query whose cost follows those ids alone, never the size of the
  record or of the mailbox (decided 2026-12-06).

Source: reading 2026-12-05 and 2026-12-06; decided 2026-12-06 (owner-delegated): the gone mark of an id no search finds is rebuilt by a read that finished listing every declared folder, through one indexed query, so deleting the cache leaves no reply refused for good where a read can prove the message gone; decided 2026-12-06 (owner-delegated): a read proves gone only mail sent and received in the days it lists, since only the `Date` bounds every copy, so deleting the cache leaves the rest refused while it is the newest, among the ways [§FS-record.2.2](../functional-spec/FS-record.md#22-record-and-cache) names; [§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none), [§AR-networks.4](AR-networks.md#4-mail), [§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation).

## 5. Quota, backup and purge

- **Quota.** Before each commit that grows the record, a read's refill of the
  mail index among them, the actor compares the record's size to the
  account's declared quota. A full quota fails the source
  ([§FS-record.4.3](../functional-spec/FS-record.md#43-a-full-quota-fails-the-source)), the commit that would have passed it is not made, and a
  keeper's session stops as if Akoe were down: what the network queues
  meanwhile arrives once the quota is raised, and what it does not queue is a
  gap ([§FS-record.3.4](../functional-spec/FS-record.md#34-gaps)). Admission refuses a new operation on a full quota
  ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)). An operation already admitted is exempt: its Mark and Record
  transactions and its follow-ups are always committed, so an outcome the
  network gave is never lost to the quota and turned into `unknown` by
  recovery.
- **Backup.** `sudo -u akoe akoe backup <dir>` writes a consistent copy of every
  store with `VACUUM INTO`, while `akoed` runs; `akoed` also writes one beside
  the store before each migration. Sessions are not in a backup; pairing again
  restores them ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act)).
- **Restore.** `akoe restore <dir>` puts a backup's stores in place with their
  accounts stopped, and marks each restored account, with the time and the
  copy's date, so that it admits no operation, answering anything new
  `unknown` ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)), and answers `operation` for a number or key the
  ledger lacks with that `unknown` rather than `not-found` ([§AR-rpc.2](AR-rpc.md#2-methods)), until a person runs `akoe release-restore
  <account>`, which records when: operations admitted after the backup was
  taken are not in it, and a second press on one of them would send again.
  Until the release, `attention` lists the account ([§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows)). What a
  restore does to the ids and numbers issued after the copy is an Open of
  [§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act).
- **Purge.** `akoe purge` acts on a unit ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)). It refuses unless the
  unit is retired, its conversation has no `unknown` operation without a
  finding, and no operation whose frozen bytes it would delete has a
  `follow_up` still pending, which it names, because the Sent filing submits
  those bytes ([§FS-record.4.2](../functional-spec/FS-record.md#42-nothing-is-deleted-or-cut-automatically)). It deletes the words of the unit's messages from `observed`,
  `revision` and, on a reader, `chat_cache`, leaving in each purged message's
  cache row a hash of its newest words ([§AR-networks.5](AR-networks.md#5-slack-discord-and-matrix)), the unit's title, and the frozen bytes of each operation admitted
  while the unit was its conversation's newest, the one that carried the live
  descriptor, as the operation's row records ([§AR-store.3](AR-store.md#3-the-ledger-tables), [§AR-forge.4](AR-forge.md#4-the-reply-descriptor)). It keeps the rows, the ids, the memberships and each
  operation's identity hash, so an identical request is still found
  ([§FS-record.4.2](../functional-spec/FS-record.md#42-nothing-is-deleted-or-cut-automatically)).

**Example.** `wa-me` declares a 2 GiB quota and reaches it while recording a
message from +1 555 0142. The commit is not made, the WhatsApp session stops,
and `wa-me` fails with its quota diagnosis. The owner raises the quota and
reloads; the session reconnects and receives what WhatsApp queued for it,
including that message.

### 5.1 How the quota, a copy's date and purge are read

- **Quota.** The record's size is the pages in use, the file's pages less
  those on SQLite's freelist, times the page size, as the transaction would
  leave it: the whole file's, every cache table's pages included, a mail
  account's index among them, since the quota bounds the disk an account
  takes ([§FS-record.4.3.1](../functional-spec/FS-record.md#431-how-a-quota-is-written-and-when-it-is-full)). A purge deletes bytes mostly from rows smaller than a page,
  which leaves their pages in use and frees none, so once its transaction has
  committed the purge compacts the file with `VACUUM`, on the actor, and then
  truncates the log: the size falls by what it deleted, and a purge is one
  remedy a full quota's item names ([§FS-interfaces.8.1](../functional-spec/FS-interfaces.md#81-the-titles-words-and-a-run-at-a-terminal)). It deletes no row of
  `mail_index` or `mail_index_name`, so it does not shrink the index, and a
  quota set near what the index alone takes is cleared by the other remedy
  the item names, raising the quota, or its warning level, and running
  `reload`. A compaction that
  fails is answered as an error, the deletion kept, and a purge run again
  compacts. Nothing else vacuums the file, which fills the pages on its
  freelist before it grows (reading 2026-12-07).
  The quota is full once that size reaches it. A
  commit that would take the record past it is rolled back and names the quota;
  one that leaves it at the quota exactly is made, and the quota is then full.
  A read's refill of the mail index, each a commit of its own, is held to the
  check as the read's record is: one it refuses fails the read naming the
  quota, so the file stays within the quota from a mailbox's first read on,
  rather than past it by all the index that read would have written
  (decided 2026-12-06).
  The Mark, the Record and follow-ups commit without the check. When the
  warning level has been passed is the actor's to raise, as the trouble
  `quota-warning`. On start and after each job it runs, such as a visit or a
  purge, the actor raises
  `quota-full` once the record has reached the quota, or else `quota-warning`
  once it has passed the warning level, and clears the other, or both where
  it stands below them or the account declares no quota. It writes only when
  that moves, and without the check (reading 2026-12-06).
- **A copy's date.** `backup` writes the time it copied into the copy, and
  `restore` reads the copy's date from there, or from the file's modification
  time where a copy carries none. What a restore does to the ids and numbers
  issued after the copy stays the Open of [§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act).
- **Purge** also clears an operation's payload and identity bytes, which hold
  the words its frozen bytes hold, for each operation whose unit is the purged
  unit or a thread unit merged with it, and keeps the identity's hash. A chat
  send's unit is the unit its message joined ([§AR-ledger.3.1](AR-ledger.md#31-what-the-attempt-records-where-the-protocol-is-silent)). It
  also refuses, naming it, while an operation whose frozen bytes it would
  delete is `admitted` or `attempting`: the attempt runs off the actor, so a
  purge may land between its Mark and its Record, and once accepted the
  operation owes the Sent filing those bytes are for ([§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol); reading
  2026-12-06).
- **A copy's place.** `backup` writes `<dir>/<account>/store.sqlite` for every
  running account, each with `VACUUM INTO` on its actor, after checking that
  none of them exists; `restore` reads the same paths, for each configured
  account that has one. `akoed` takes only an absolute `<dir>`, and `akoe`
  resolves a relative one against the directory it runs in ([§FS-interfaces.7.1](../functional-spec/FS-interfaces.md#71-what-a-persons-command-prints)).
- **Restore** copies the copy beside the store, under the store's name with
  `.restoring` added, and opens it there. A copy SQLite cannot read, one that
  fails its check, one with no schema or no account, such as an empty file,
  and one whose schema is newer than this Akoe are refused. The copy is
  migrated, marked restored, and taken out of WAL mode so its one file is
  whole; only then are the old store's `-wal` and `-shm` files deleted and the
  copy renamed over the store, so the file that replaces the store is held
  from the moment it is in place, even if `akoed` stops right after. A copy
  that is refused, or cannot be read or written, stops before anything of the
  old store is touched, and the account starts again on its old store
  (reading 2026-12-06).

Source: reading 2026-12-05 and 2026-12-06; decided 2026-12-06 (owner-delegated): the quota measures the whole file, the mail index included, because it bounds the disk an account takes and keeping the index out would split the file, so a purge, which leaves the index, is one remedy beside raising the quota; decided 2026-12-06 (owner-delegated): a read's refill of the index is held to the quota like the record's commit, because a quota that bounds the disk must bound what a read writes; [§AR-store.5](AR-store.md#5-quota-backup-and-purge), [§FS-record.4.2](../functional-spec/FS-record.md#42-nothing-is-deleted-or-cut-automatically), [§FS-record.4.3](../functional-spec/FS-record.md#43-a-full-quota-fails-the-source).
