# AR-networks: an adapter either reads the network's history or keeps a live session, and Akoe's own trait is all the actor sees

How each network is reached. Every adapter is a crate `akoe-net-<network>`
built on the library [§DA-network-libraries](../decisions/architectural/DA-network-libraries.md#da-network-libraries-akoe-builds-on-the-libraries-zeroclaw-wraps-not-on-zeroclaw) chose, behind the traits of
`akoe-net`. No library type crosses that boundary ([§FS-interfaces.6](../functional-spec/FS-interfaces.md#6-no-library-crate-and-no-mcp-server)).

## 1. Readers and keepers

Where the network keeps history Akoe can read, the adapter reads it; where it
does not, the adapter keeps the session ([§GRUND-akoe](../grund.md#grund-akoe-no-person-carries-a-conversation-into-the-work-loop-or-an-answer-back), [§FS-record.3.1](../functional-spec/FS-record.md#31-what-is-kept)):

| Shape | Networks | What vouches | Words in the store |
|---|---|---|---|
| **reader** | mail, Slack, Discord, Matrix | a read that completes during the request ([§FS-record.1.2](../functional-spec/FS-record.md#12-the-read-is-the-observation)) | mail: none; the others: cache |
| **keeper** | WhatsApp, Signal | a lease from the live receiving session ([§FS-record.3.2](../functional-spec/FS-record.md#32-the-vouching-lease)) | record |

A reader holds no connection between requests and needs no lease: the
completed read is the evidence. Only a keeper runs between requests.

**Example.** Slack's API is unreachable during a refresh. The `slack-ag` read
does not complete and both `slack-ag-direct` and `slack-ag-rooms` fail; the next
refresh that completes its read answers again, with nothing to backfill and no
gap, because Slack kept every message.

## 2. The adapter traits

`akoe-net` defines, in Rust, roughly:

```rust
trait Adapter {
    fn facts(&self) -> NetworkFacts;            // can_send, can_settle, has_tasks, reports_edits, reports_deletions, …
}
trait Reader: Adapter {                         // mail, Slack, Discord, Matrix
    async fn observe(&mut self, scope: &Scope, cache: &mut dyn ReadCache)
        -> Result<Observation, ReadFailure>;    // complete, or an error naming what did not finish
}
trait Keeper: Adapter {                         // WhatsApp, Signal
    async fn run(&mut self, sink: EventSink) -> SessionEnd;   // until the connection ends
}
trait Sender: Adapter {
    fn render(&self, op: &Admitted) -> Frozen;  // the exact bytes, and the native id assigned
    async fn attempt(&mut self, frozen: &Frozen) -> Attempt;  // Accepted{network_id} | Rejected{why} | Unknown{why}
    async fn follow_up(&mut self, f: &FollowUp) -> Result<(), Transient>;  // a label, the Sent filing
}
trait Settler: Adapter {                        // mail only
    async fn settle(&mut self, thread: &ThreadRef) -> Settle;  // Settled | Refused{why} | Failed{why}
}
```

`EventSink::commit(event)` returns only after the actor has committed the
event to the store. A keeper acknowledges a message to its network only after
`commit` returns, or else it passes the kill-and-replay proof
([§FS-record.3.5](../functional-spec/FS-record.md#35-a-kill-loses-no-received-message), [§AR-testing.5](AR-testing.md#5-kill-points)). The events are:

- `Received`, and `OwnSent` for the owner's message from another client: the
  message's native id, author and time, its words where the store keeps them,
  its attachments, and how it addresses people natively, which is the ids each
  native mention targets and, for a native reply or quote, the message it
  refers to and that message's author as a native id;
- `Edited`: new words for a known message, which keeps its first time;
- `Deleted`: a tombstone for a known message, with the network's own deletion
  text where it gives one, and never the deleted words;
- `Reaction`: its author, the message it is on, the emoji, and whether it was
  added or removed;
- `Task`: the state, open or resolved, of a message the network tracks as a
  task, from an adapter whose `has_tasks` is true;
- `Lease` (evidence for the lease), `Frontier` (the committed catch-up position)
  and `Gap`.

An `Observation` carries the same facts for a reader, applied in one
transaction: each message's reactions as the read found them, and each
conversation's link where the network issues one. The mail reader also reports
each message's `To` and `Cc`, and for a message in Sent its `Bcc`
([§AR-networks.4](AR-networks.md#4-mail)).

These are the facts the cutter ([§AR-crates.1](AR-crates.md#1-the-crates)) reads and the reasons
([§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)) are drawn from. An episode closes once one of the owner's
identities had the last word or reaction, no native task is open, and the quiet
period has passed as far as Akoe vouches ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes)); an exchange opens on a native mention, reply or
quote of the owner ([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). An adapter reports native ids only, and the
actor decides which are the owner's from the identities of [§FS-names.4.2](../functional-spec/FS-names.md#42-the-owners-identities-and-mine), so a
mention, a quote or a reaction is the owner's from whichever account it came.
`Frontier` also bounds a unit's quiet: quiet counts only up to the newest
frontier a keeper committed under its lease, or up to a reader's completed read
([§AR-overview.4.1](AR-overview.md#41-messages)).

Every time keeps the network's full precision, such as Slack's microseconds or
Matrix's milliseconds, and is never rounded to the second. Where a network gives
a reaction no time, as Slack and Discord give none, the read that first saw it
dates it. Attachment metadata the adapter could not read is reported as
unknown, never as no attachments ([§FS-interfaces.3.4](../functional-spec/FS-interfaces.md#34-titles-links-reactions-and-attachments)). The conformance kit
asserts for each adapter that a mention of a member other than the owner is
decoded as that member's id and, handed to the cutter, selects nothing; that
times keep their full precision; and that a tombstone never carries the
deleted words ([§AR-testing.3](AR-testing.md#3-adapter-conformance)).

**Example.** In WhatsApp group G, Bo writes "@Cy, are you coming?". The keeper
commits `Received` with Cy's JID as the mention's target. No identity of the
owner's is among the targets, so in a room read `addressed` the message joins
no exchange. Bo then quotes the owner's message from the day before; that
`Received` carries the quoted message's id and the owner's JID as its author,
and it opens an exchange.

`attempt` makes one submission and never retries: library-level retries,
reconnect-and-resend and connection pools that replay a request are turned off,
and the conformance kit asserts it for each adapter ([§AR-testing.3](AR-testing.md#3-adapter-conformance)). An
adapter classifies by where the failure fell: before any byte of the message
could have reached the network is `rejected`; after that point and without an
acknowledgement is `unknown`.

**Example.** The mail `Sender` opens the SMTP session, and the server answers
`RCPT TO` with 550: `rejected`, because `DATA` was never sent. The connection
resets after the final `.` and before the server's reply: `unknown`.

`settle` is the act behind ephor's settle ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)), and it happens
at the network or not at all: a change to Akoe's own record never answers it.
Only the mail adapter implements `Settler` ([§AR-networks.4](AR-networks.md#4-mail)). Every other adapter's
`can_settle` is false, and the actor refuses settle on its accounts before
reaching the network, with a diagnosis naming the account and why
([§AR-networks.5](AR-networks.md#5-slack-discord-and-matrix), [§AR-networks.6](AR-networks.md#6-the-keepers)). `Settled` also answers a repeat; `Refused` is
definite and moved nothing; `Failed` means the move did not finish, and asking
again finishes it. The actor answers them as done, `refused` and `failed`
([§AR-rpc.2.3](AR-rpc.md#23-settle-acts-at-the-network-and-is-not-an-operation)). Settle writes nothing to the record: no unit closes, no
generation advances, and nothing leaves the answer.

## 3. The lease

The actor keeps one lease per keeper account, built only from `Lease` events of
the session that is receiving ([§FS-record.3.2](../functional-spec/FS-record.md#32-the-vouching-lease)):

- **granted** when the session has connected, caught up to a committed
  frontier, and produced fresh network evidence;
- **renewed** by each new piece of network evidence on that same connection;
- **lost** when the newest evidence is older than the account's maximum lease
  age on a monotonic clock ([§FS-record.3.7](../functional-spec/FS-record.md#37-a-lease-has-a-maximum-age)), when the session ends, or when a
  `Gap` is found.

A `messages` request on a keeper account answers from the store only while the
lease is held and no gap is unacknowledged; otherwise it fails, naming why.

**Example.** `wa-me` exchanges a harmless query with WhatsApp every 60 seconds,
so its maximum lease age is 120 seconds. When the network is cut, no evidence
arrives; at 120 seconds the lease is lost, and the next refresh fails `wa-me:
cannot vouch: no network evidence for 121s`, which is [§GRUND-akoe.3](../grund.md#3-when-it-shrinks)'s
check 1.

## 4. Mail

The mail reader keeps no connection between requests. Each `observe`:

1. connects with TLS (a server that offers none is refused) and authenticates
   with the account's OAuth grant or app password ([§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act));
2. for each folder of the declared scope ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope)), the archive folder
   included, opens it with `EXAMINE`, never `SELECT`, and lists every UID since
   the scope's start date, except that for the scope offered first Sent is
   listed from its first UID, headers only, to learn whom the owner has written
   to;
3. fetches, with `BODY.PEEK[HEADER.FIELDS (…)]`, the headers that threading and
   the scope's filter read, `Message-ID`, `References`, `In-Reply-To`, `Date`,
   `Subject`, `From`, `To`, `Cc` and the list and bulk headers, and `Bcc` for a
   message in Sent, for UIDs the mail index does not hold, or holds under an
   older UIDVALIDITY;
4. threads the messages by their headers ([§FS-names.2](../functional-spec/FS-names.md#2-threading-generic-mail)) and selects the
   threads in the source's scope that are not retired: a thread is selected when
   one of its messages dated on or after the start date passes the scope's
   filter, or was sent by one of the owner's identities ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)),
   judged from step 3's headers. The people the owner has written to are taken
   from every message in Sent, whatever its date, and from accepted operations
   ([§FS-record.6.1](../functional-spec/FS-record.md#61-the-owners-own-messages-from-other-clients));
5. completes each selected thread, because a selected thread is reported whole:
   it adds the messages the thread names in `References` and `In-Reply-To`, and
   the messages that name one of the thread's ids there, from the mail index
   where it holds them and otherwise by `UID SEARCH HEADER` in each declared
   folder, fetching their headers as in step 3, until the thread gains no
   message;
6. fetches the bodies of the selected threads' messages with `BODY.PEEK`, and
   holds them in memory for this answer only.

Any step that does not finish fails the whole observation
([§FS-record.1.2](../functional-spec/FS-record.md#12-the-read-is-the-observation)). The reader never issues `STORE`, `APPEND`, `EXPUNGE`, `MOVE`
or `SELECT` while observing. What changes the mailbox is made on a connection
of its own and never during an `observe`: the Sent filing and labels, which are
follow-ups of an accepted operation ([§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol)), and settle.

The cost of steps 5 and 6 grows with the selected threads not retired, and
nothing in Akoe caps it ([§FS-record.4.2](../functional-spec/FS-record.md#42-nothing-is-deleted-or-cut-automatically)). The start date selects threads
but does not cut them: a selected thread's older messages are read too, however
far back it began. The person's retirements bound the cost. A read that cannot
finish within the source's timeout fails like any incomplete read, and its cost
is measured ([§AR-testing.7](AR-testing.md#7-measurements)).

**Example.** The owner reads a supplier's mail on the phone while `akoed` is
stopped. The next `observe` lists the folder's UIDs from the scope's start date,
not from the last UID it saw and not by `UNSEEN`, finds the message, and fetches
it with `BODY.PEEK`; it stays read on the phone, and nothing is flagged.

**Example.** The start date is 2026-11-05. A thread Ana began on 2026-10-02
gets Bo's reply on 2026-11-10, sent To the owner with no list header. In INBOX,
step 2 lists only Bo's reply; step 4 selects the thread, because that reply
passes the filter; step 5 finds Ana's October message through the reply's
`References`, and the owner's October answer, already indexed from Sent,
because it names Ana's message in `In-Reply-To`. The thread is reported with
all three.

Settle moves a thread to the account's archive folder ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)).
That folder is named in the account's configuration and read by its declared
scope, so the moved messages are still read and a later reply brings the thread
back whole; an account whose scope reads no archive folder refuses settle. The
actor runs a settle between observations, never while one is in flight, so no
read sees a thread half moved. On its own connection the adapter `SELECT`s each
folder holding a message of the thread, other than Sent and the archive, checks
its UIDVALIDITY against the mail index, and moves those messages with
`UID MOVE`.

- A server that does not offer `MOVE` is refused, rather than served with
  `COPY` and `EXPUNGE`, which sets `\Deleted` and can expunge messages another
  client marked.
- `MOVE` carries each message's flags with it and settle sets none, so `\Seen`
  stays as it was.
- A message found in the archive under a `Message-ID` Akoe holds is the same
  message: the mail index gains its new folder and UID, and the conversation's
  id, generation and reply descriptor do not change. That is how settle removes
  nothing from the answer.
- A thread with no message left outside Sent and the archive is `Settled`
  without a command, so a repeat is success, and a settle that failed halfway
  finishes when it is asked again.
- A Gmail account refuses until a Gmail test account has proven the move.

**Example.** On the synthetic IMAP account the reader presses `s` on
`mail-me:k12`, a supplier's two messages in INBOX and the owner's answer in
Sent. Between two refreshes the adapter opens its own connection, sends `SELECT
INBOX` and `UID MOVE 4012,4015 Archive`, and answers `Settled`. The next
`observe` finds both messages in Archive under their `Message-ID`s; `k12` keeps
its id and descriptor, the messages are still unread on the phone, and ephor's
done mark is what clears the row. When the supplier writes again, the reply
lands in INBOX, joins `k12` by its `In-Reply-To`, and the row comes back with
all four messages.

## 5. Slack, Discord and Matrix

These readers keep a cursor and a cache, so a read fetches what is new instead
of everything since the scope's start:

| Network | A read is | Edits and deletions |
|---|---|---|
| Slack | `conversations.history` and `conversations.replies` for each conversation in scope, from the cursor, plus a re-read of the account's edit window | found by comparing the edit window with the cache: changed words are a revision, a missing message a tombstone |
| Discord | each channel's messages after the last id in the cache, plus a re-read of the edit window | the same comparison |
| Matrix | one `/sync` from the persisted token, until it has caught up | edit relations and redactions, as the sync delivers them |

For a message whose words were purged ([§AR-store.5](AR-store.md#5-quota-backup-and-purge)), the comparison checks what
the read found against the hash purge left. An equal hash changes nothing and
caches nothing; a different one is a revision like any other
([§FS-record.4.2](../functional-spec/FS-record.md#42-nothing-is-deleted-or-cut-automatically), [§FS-record.6.4](../functional-spec/FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)).

The cursor and the sync token are committed with what they cover, in one
transaction. Losing the cache costs one full read from the scope's start, and
changes no id ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)). What a network cannot report is one of the
adapter's `NetworkFacts`, which `akoe config show` states
([§FS-record.6.3](../functional-spec/FS-record.md#63-what-a-network-cannot-report-is-stated)).

Like the mail reader's step 5, each reader completes what it selects: a native
thread with a message on or after the scope's start date is read whole, its
root and earlier replies included ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope)). Such a reply is found from
its thread, because a reply that is not broadcast to the channel is not in the
channel's history: Slack gives each root in that history its `latest_reply`,
Discord lists a channel's threads, active and archived, each with its last
message id, and Matrix lists a room's threads by their latest activity. So a
read looks past its cursor and the start date at roots and threads, never at
their messages, and reads in full each thread whose latest activity is on or
after the start date and newer than the cache holds. That is part of what a
read costs ([§AR-testing.7](AR-testing.md#7-measurements)).

The edit window is re-read over every conversation in scope, the retired ones
included, and Matrix's sync delivers the edits and redactions of every room in
scope. So a late edit or deletion is found wherever the message is: it lands in
the unit that holds the message, under that unit's key, and an inbound one
brings the unit back if a person had retired it ([§FS-record.6.4](../functional-spec/FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)). The mail reader needs no such
re-read: a sent mail is never edited, and a deletion is not reported
([§FS-record.6.3](../functional-spec/FS-record.md#63-what-a-network-cannot-report-is-stated)).

None of these adapters implements `Settler` ([§AR-networks.2](AR-networks.md#2-the-adapter-traits)). A channel's or a
direct conversation's top level is a stream cut into episodes
([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes)), and putting it away would put away the venue rather than one
episode; a native thread has no archive of the owner's own, and a Discord
thread archived is archived for every member. The actor refuses settle on
these accounts with a diagnosis. To clear the row, the reader presses `m`; to
stop a conversation for good, the person excludes it from scope.

**Example.** A Discord message from three weeks ago is edited; `discord-ag`'s
edit window is seven days. The read does not see the edit, and the message keeps
its old words. `akoe config show` already says that Discord edits are seen only
within seven days.

**Example.** Bo deletes a message in his Slack DM with the owner, in episode
`D0456WXYZ~3`, two days after the person retired that episode. The next read's
edit window still covers `~3`, finds the message missing, and records a
tombstone in `~3`; `~3` comes back in the feed with the deletion, and nothing
of it is copied into `~4`.

## 6. The keepers

| Network | Library | Lease evidence | Own messages | Send acceptance |
|---|---|---|---|---|
| WhatsApp | `whatsapp-rust` | a harmless query answered on the linked socket, after the offline sync completes; presence is never set to available | own-message and device-sync events | the server's ack for the message id |
| Signal | `signal-cli` JSON-RPC, one child per account | the daemon's receive loop reporting the server, with Akoe's own subscription continuous | sync-sent events | `send` results with `SUCCESS` for each recipient |

Each keeper turns off everything that a contact or the owner's other devices
would see on reception: read receipts, typing, presence, automatic reactions
([§FS-record.5](../functional-spec/FS-record.md#5-receiving-has-no-side-effects)). A delivery acknowledgement the protocol requires is sent, after
commit.

**Example.** A message from +1 555 0142 arrives on `wa-me`. The adapter commits
it through the sink, then lets the library send the protocol's delivery ack. It
sends no read receipt, and the contact's phone shows two grey ticks, not blue.

The addressing facts and reactions of [§AR-networks.2](AR-networks.md#2-the-adapter-traits) come from the protocol's
own fields: on WhatsApp, a message's context info, with its mentioned JIDs and
the quoted message's id and participant, and reaction messages, where an empty
reaction removes one; on Signal, a data message's `mentions` and `quote` by
service id, and its `reaction`, with `isRemove` for a removal. A WhatsApp
mention may name a phone JID or a LID. The keeper records it as the network
sent it, and the actor matches it against the owner's identities through the
person aliases the network has revealed ([§AR-store.2](AR-store.md#2-the-record-tables), [§FS-names.4.2](../functional-spec/FS-names.md#42-the-owners-identities-and-mine)). That the
mapping holds for a mention of the owner and of someone else is shown live, in a
group with a third participant ([§AR-testing.10](AR-testing.md#10-the-addressed-room-proof)).

Neither keeper implements `Settler`. A WhatsApp or Signal chat is the venue, so
archiving it would put away every later episode with it; the actor refuses
settle with a diagnosis ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)), and Akoe never archives a chat.

## 7. How an adapter spells a room

Each adapter derives a conversation's room from the network's own ids, by one
rule per network, so every account that sees a venue writes its room byte for
byte the same, and ephor, which matches a room only when it is equal, places it
from one claim ([§FS-names.3.1](../functional-spec/FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)):

| Adapter | Room | Derived from |
|---|---|---|
| mail | `mail:<address>/label/<label>` | the account's address in lower case, and the label's name decoded from IMAP's modified UTF-7 ([§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)) |
| WhatsApp | `whatsapp:<group JID>` | the group's JID, `<id>@g.us` |
| Signal | `signal:group:<group id>` | the group id, as signal-cli reports it |
| Slack | `slack:<team id>/<channel id>` | the team id and a channel id: the channel's, the group DM's, or for a thread its parent channel's |
| Discord | `discord:<guild id>/<channel id>` | the guild id and the channel id; for a thread, its parent channel's, read from the thread channel's `parent_id` |
| Matrix | `matrix:<room id>` | the room id, `!<opaque>:<server>`, never an alias; a thread's is its room's |

A one-to-one conversation, such as a WhatsApp or Signal chat with one person, a
Slack or Discord DM, or a Matrix room marked direct whose only members are the
owner and one other, is direct and has no room, and so is a native thread in
one ([§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)).

Every part is written in one canonical form:

- it is the network's id, never a display name or an alias: a Matrix room's id
  and not its `#alias`, a Slack channel's id and not its name;
- text is Unicode in NFC;
- `%`, `/`, U+0000 to U+0020 and U+007F are each written as `%` and two
  upper-case hex digits per UTF-8 byte, and every other character as it is, so
  no part holds a `/`, and a Signal group id's base64 `/` is written `%2F`;
- the mail address is lower case, and every other id keeps the network's case,
  because the network tells its ids apart by case.

A native thread's room is its parent's. An adapter that cannot establish a
thread's parent spells no room from the thread's own id: it gives the thread no
room, the thread is still reported, with `"reasons": []`, and `akoe config
show` lists the unsupported mapping ([§FS-names.3.1](../functional-spec/FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)). Because the parent's
attention mode cannot be read, the actor reports such a thread only from a
scope that reads every room it admits with `all`; in any other scope the source
fails, naming the account and the unsupported mapping. Before the adapter
ships, a network-layer proof in the test workspace or the test guild
([§AR-testing.3](AR-testing.md#3-adapter-conformance)) shows that its parent mapping holds; the adapter is not done until
it does. It never reports native threads some other way meanwhile, because a
thread first reported inside its channel's episodes could not later become a
conversation of its own without moving its key and revising membership
([§FS-names.1.3](../functional-spec/FS-names.md#13-an-issued-id-never-changes), [§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes)). A room, once reported, keeps its spelling.

**Example.** The label `Suppliers/Café` on `Sourcing@Example.org` reaches the
adapter as `Suppliers/Caf&AOk-`, and its room is
`mail:sourcing@example.org/label/Suppliers%2FCafé`. A Discord thread whose
`parent_id` is channel 42 in guild 7 is in room `discord:7/42`, from whichever
account reports it.
