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

### 2.1 The traits as built

- `render` is `fn render(&self, op: &Admitted) -> Result<Frozen, Refusal>`:
  synchronous, because it runs inside the admission transaction ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)),
  and able to refuse a message it cannot render,
  `cannot render the message: <why>`, which admits nothing.
- The cache a reader is given also answers what the mail scope's selection
  reads from the record: the conversation a native id belongs to, the threads
  already selected, and the people the owner has written to ([§AR-networks.4](AR-networks.md#4-mail),
  [§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)), and the native ids of Akoe's own accepted
  messages no read has shown yet, whose list copy speaks for none of them
  ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent), reading 2026-12-07).
- `Sender` also has `share`, a second sender the actor hands an attempt or a
  follow-up pass so that `render` stays reachable meanwhile ([§AR-ledger.3.1](AR-ledger.md#31-what-the-attempt-records-where-the-protocol-is-silent)),
  or none where the adapter cannot share; `headers_of`, which reads a
  message's headers on the account's own connection when the index lacks the
  newest message's row; and `words_of`, which reads the words a stale refusal
  names ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)). The three read and send nothing.

Source: reading 2026-12-05 and 2026-12-06; [§AR-networks.2](AR-networks.md#2-the-adapter-traits), which gives the traits only roughly; [§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor), [§AR-ledger.3.1](AR-ledger.md#31-what-the-attempt-records-where-the-protocol-is-silent), [§AR-networks.4](AR-networks.md#4-mail).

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

### 3.1 Which connection is the receiving one

No event says that a connection began, so a session's receiving connection is
the one it committed its `Frontier` on. The lease is granted there, evidence
naming any other connection counts for nothing, a session catches up on exactly
one connection, and each session uses a connection number of its own. The
conformance kit and the actor hold the same rule ([§AR-testing.3.1](AR-testing.md#31-how-the-kit-reads-its-checks)).

Source: reading 2026-12-05; [§AR-networks.3](AR-networks.md#3-the-lease), [§FS-record.3.2](../functional-spec/FS-record.md#32-the-vouching-lease).

## 4. Mail

The mail reader keeps no connection between requests. Each `observe`:

1. connects with TLS and authenticates with the account's OAuth grant or app
   password, as every mail connection does (below);
2. for each folder of the declared scope ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope)), the archive folder
   included, and each archive folder another mail scope of the account
   declares, opens it with `EXAMINE`, never `SELECT`, and lists every UID since
   the scope's start date, by `UID SEARCH SINCE`, which reads `INTERNALDATE`,
   except that for the scope offered first Sent is
   listed from its first UID, headers only, to learn whom the owner has written
   to;
3. fetches, with `BODY.PEEK[HEADER.FIELDS (…)]`, the headers that threading and
   the scope's filter read, `Message-ID`, `References`, `In-Reply-To`, `Date`,
   `Subject`, `From`, `Reply-To`, `To`, `Cc`, the list and bulk headers and
   `List-Post`, and `Bcc` for a message in Sent, with each message's
   `INTERNALDATE` and `RFC822.SIZE`, for UIDs the mail index does not hold, or
   holds under an older UIDVALIDITY;
4. threads the messages by their headers ([§FS-names.2](../functional-spec/FS-names.md#2-threading-generic-mail)); records every message
   new to the store that joins a thread the record holds, retired threads
   included, or a thread this step selects, so that an inbound message joining
   a retired thread brings it back in that same transaction
   ([§AR-store.2.1](AR-store.md#21-a-unit-is-what-a-source-reports-and-a-message-joins-one-once)); and then selects, among the threads in the source's scope
   that are not retired once that is applied, the ones it reports, so a thread
   brought back is completed and has its bodies fetched in the same read. A
   thread is selected when
   one of its messages whose `INTERNALDATE` is on or after the start date, the
   same test step 2 made, and whose `From` the scope does not exclude
   ([§FS-record.7.1](../functional-spec/FS-record.md#71-attention-per-room-and-exclusion-by-name)), passes the scope's filter or was sent by one of the owner's
   identities ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)), judged from step 3's headers. A list
   or bulk mail passes the filter when its `From`, or its `List-Post` address,
   is one the owner has written to. The people the owner has written to are
   taken
   from every message in Sent, whatever its date, and from accepted operations
   ([§FS-record.6.1](../functional-spec/FS-record.md#61-the-owners-own-messages-from-other-clients)). A thread the record already marks selected under the scope's
   current version stays selected whether or not one of its messages still
   passes ([§AR-store.2](AR-store.md#2-the-record-tables)), and a thread newly selected is marked so in the
   transaction that records the read;
5. completes each selected thread, because a selected thread is reported whole:
   it adds the messages the thread names in `References` and `In-Reply-To`, and
   the messages that name one of the thread's ids there, from the mail index
   where it holds them and otherwise by `UID SEARCH HEADER` in each declared
   folder, fetching their headers as in step 3, until the thread gains no
   message; a thread selected earlier of which step 2 listed nothing starts
   from the `Message-ID`s the record holds for it;
6. fetches the bodies of the selected threads' messages with `BODY.PEEK`, and
   holds them in memory for this answer only.

A mail answer reports only the members this read found on the server
([§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act), [§FS-record.6.3](../functional-spec/FS-record.md#63-what-a-network-cannot-report-is-stated)). The mail index is cache and may still hold a message
another client expunged, so a message step 5 takes from it counts as present
only where step 2's listing of its folder holds its UID, or, for one dated
before the start date, where a `UID FETCH` of it returns it. A `UID FETCH` or
`BODY.PEEK` that completes and returns nothing for a UID means the message is
gone from that folder, which is not an unfinished read; the index row is
dropped. A thread with no member found on the server is not reported. Its
record rows stay, so it comes back with the same id if one of its messages
reappears.

A message with no `Message-ID` header is given a native id of Akoe's own, a
digest of its `Date`, `From`, `To`, `Cc`, `Subject` and `RFC822.SIZE`, which
moving the message between folders does not change. Threading, the counting of
the generation ([§AR-ledger.5](AR-ledger.md#5-the-generation)) and settle's recognition of a moved message use
it as they use a `Message-ID`.

Every mail connection, IMAP or SMTP, the observe and every other (the Sent
filing, labels, settle, a reply's header fetch, a stale diagnosis's
`BODY.PEEK`, `akoe thread`'s read), uses TLS, implicit or by STARTTLS, with the
server's certificate verified, and refuses a server that offers neither, or
whose certificate does not verify, before it sends any credential
([§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act)).

Any step that does not finish fails the whole observation
([§FS-record.1.2](../functional-spec/FS-record.md#12-the-read-is-the-observation)). The reader never issues `STORE`, `APPEND`, `EXPUNGE`, `MOVE`
or `SELECT` while observing. What changes the mailbox is made on a connection
of its own and never during an `observe`: the Sent filing and, on Gmail, labels,
which are follow-ups of an accepted operation ([§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol)), and settle.

Each message is reported the same way on every read
([§FS-interfaces.3.4](../functional-spec/FS-interfaces.md#34-titles-links-reactions-and-attachments)): its `when` is its `Date` header in UTC, or its
`INTERNALDATE` where `Date` is missing or cannot be parsed; its text is its
first `text/plain` part, decoded by its transfer encoding and charset to UTF-8,
or else its first `text/html` part rendered to plain text, whole, quoted
history included; its attachments are its parts with `Content-Disposition:
attachment` or a file name, other than the part its text came from and an
inline part its HTML draws by `Content-ID`.

A mail reply is rendered from the mail index: the newest message's `Subject`,
`From`, `Reply-To`, `To`, `Cc`, `Message-ID` and `References`
([§FS-sending.11](../functional-spec/FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would)), read from the copy that speaks for it where the index holds
more than one, of those in the folders the account's mail scopes read
([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent), reading 2026-12-07). Where the newest message is an
accepted operation of Akoe's own that no read has shown yet, as while its Sent
filing is still owed, they are taken from that operation's frozen bytes. The
newest message is the last by its place in the thread ([§AR-forge.2.1](AR-forge.md#21-order-and-when-where-the-table-is-silent)), so Akoe's own mail, shown or not,
goes by its `Date` and a late-filed Sent copy is not the newest for its
`INTERNALDATE`; the message whose headers the actor fetches is the one
admission found newest (reading 2026-12-06). Where the index lacks the newest
message's row, as after the cache was deleted, the actor first runs admission's
steps 1 to 7 as a read ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)): a request the lookup finds, or one a
step refuses, is answered as that step says and needs no headers. Only for a
request that would be admitted does it fetch the headers, as in step 3, on a
connection of its own and outside any transaction, so `render` stays
synchronous; the admission transaction then runs every step again. A fetch
that does not finish runs them again too, the lookup first, before any refusal
(reading 2026-12-07): the actor served other requests during the fetch, so a
request identical to one admitted meanwhile joins it or is answered from the
ledger, and one a step now refuses is refused as that step says. Only a request
that would still be admitted is refused with `cannot-vouch`, "cannot read the
newest message's headers; nothing sent", and nothing is admitted.
A request holds its fetch until its admission is over, admitted, answered or
refused, and a request identical to it, as the lookup finds requests identical,
that needs the headers too does not fetch beside it: it waits for that
admission to be over and then runs every step again, the lookup first, so it
joins what the first was admitted as, and fetches for itself only where the
first was not admitted (reading 2026-12-07). A request whose fetch did not
finish while an identical one waits behind it says nothing sent of neither:
the one behind may yet be admitted, so it is answered `unavailable`, "cannot
vouch: the newest message's headers were not read, and an identical request
reads them now; ask again", and `akoe-forge` exits non-zero, so ephor keeps
the send pending and its replay reads what the other came to
([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), [§AR-overview.4.2](AR-overview.md#42-reply-and-send), [§AR-forge.3](AR-forge.md#3-reply)).

A message gone from the server is never the newest, since no answer shows it
([§FS-record.6.3](../functional-spec/FS-record.md#63-what-a-network-cannot-report-is-stated), [§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message)): the newest message is the last of those not
known gone (reading 2026-12-07). A message is known gone once a read that
finishes has dropped the last index row it had in any declared folder, a
`UID FETCH` or a complete listing having proved each gone, once a reply's
header fetch searches every declared folder, finishing, and finds no copy,
and, where its id cannot be searched for, once a read that finishes has
listed every declared folder and finds no row of it in any (below, decided
2026-12-06); it is marked in `mail_gone`, a cache table ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)). A row put for it again, as when the message is restored,
unmarks it; a row dropped for a new UIDVALIDITY proves nothing gone. A row the
index still holds of a folder no scope reads any longer, as after the person
took the folder out of the scope or renamed it, keeps nothing from being gone:
no read lists that folder or drops the row, and no copy there speaks, so the
mark drops such rows with it, and a read of the folder once it is declared
again fetches the message afresh and unmarks it (reading 2026-12-07). A read
marks only once it finishes, in one cache write, those of the messages whose
rows it dropped that have no row left: it lists incoming before the archive,
so a read cut between the two has dropped the row of a message the owner
archived and not yet put its new one, and that message is not gone
([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), [§FS-record.1.2](../functional-spec/FS-record.md#12-the-read-is-the-observation); reading 2026-12-07).
The message stays dropped in `mail_dropped`, a cache table written with the
row's removal, until a read that finishes marks it gone or finds a row of it,
which settles it either way: once the row is gone and the message gone from
the server, no later read finds a row of it to drop, so a read that does not
finish leaves the mark to the next one that does rather than lose it
(reading 2026-12-07).

A drop is cache, though, and so is the mark: once the cache is deleted
([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)), a message that left the server before then has no row for any
read to drop, so no drop marks it again. Where its id can be searched for, a
reply's header fetch finds it gone, at the cost of one search. Where it is a
digest or an 8-bit id ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent)), no search can, and every reply in
its thread would be refused `cannot read the newest message's headers` for
good. So the gone mark of such an id is a property of a read that finished
listing every declared folder: that read marks gone every message the record
holds of the account whose id cannot be searched for, that its sender dated,
and the server received, at least a day after the scope's start date, or at
any time where it has none, and that has no row in any declared folder and no
mark yet (decided 2026-12-06). Such a listing has a row of every copy those
folders hold that the server received on or after the start date, `UID
SEARCH SINCE` reading `INTERNALDATE`'s day in the server's time zone, and a
message's copies, which may come days apart, as a list's held copy does, all
come after the `Date` they share; the day's margin covers the zone and half a
day of a sender's clock, so a message the read judges and holds no row of is
in no declared folder. The record dates a mail with no `Date` by the copy it
took, which bounds no other, so a read with a start date judges none (decided
2026-12-06). One dated or received earlier may have no row after the cache is
deleted and still be on the server, where completion cannot search for it,
and marking it would have a reply answer the message before one still there,
a send no later read undoes, where leaving it unmarked only refuses the
reply, nothing sent. So such a message is marked only from a drop, and after
the cache is deleted a reply whose newest message it is stays refused while
it is the newest ([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), decided 2026-12-06). The sweep
marks as a drop does, in the same cache write: a row of a folder no scope
reads any longer is dropped with the mark, and a row put for the message
again unmarks it, so no mark stands beside a row a read found.
`mail_dropped` keeps its role beside the sweep: it alone marks a message the
sweep cannot judge that a read proved gone, and the ids that can be searched
for stay on its path and the header fetch's, since for them a missing row
proves nothing (decided 2026-12-06). The sweep is one query a read on a
partial index of `observed` ([§AR-store.4.1](AR-store.md#41-how-the-mail-index-and-the-people-written-to-are-read)), so on a
100,000-message account a read with nothing to mark lists nothing more and
writes nothing ([§FS-record.1.1.1](../functional-spec/FS-record.md#111-what-a-read-costs), decided 2026-12-06).

A read marks any only once it has listed every folder of the account's mail
scopes, incoming, Sent and archives alike, each scope's own `sent` among them
(reading 2026-12-07). On an account whose scopes read
different incoming folders, one scope's own folders cannot show a message that
moved into a folder only another reads. So where a message whose row the read
dropped, or one the sweep judges, has no row left in any declared folder and
its scope does not read every one, the read lists the others too before it
marks, as it lists its own and after its answer is made, so their messages
join no answer of its scope's.
A message moved into one of them gets its row there and is not taken for gone,
and one in none is marked, also one known by a digest or an 8-bit id, which no
header search finds ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent)). So a reply in a thread whose newest
message was deleted answers the message before it whichever scope read first
since, also where no scope reads every folder ([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), reading
2026-12-07). Where every dropped message still has a row and the sweep judges
none without one, the read lists nothing more (decided 2026-12-06). Where that
listing does not finish, the read marks none and its answer stands, and the
messages stay dropped, or unmarked, for the next read that finishes, of any
scope, to list the folders and mark. Until then a reply whose newest message
is one of them has no row of it, and searches every declared folder,
finding the message or proving it gone, where its id can be searched for;
where it is a digest or an 8-bit id, the reply is refused `cannot read the
newest message's headers` until that next read has marked it
([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), reading 2026-12-07).
Each `sent` a scope declares is such a folder, besides the Sent folder Akoe
files into: its scope reads it ([§FS-record.7.3](../functional-spec/FS-record.md#73-how-a-scope-is-written-and-how-activation-writes-it)), so its rows keep a message
from being gone, a reply's newest message may be the owner's mail filed only
there, and the header fetch searches it. So on an account whose scopes declare
different `sent` folders, a read of a scope that does not list another's own
lists it before it marks any message gone (reading 2026-12-07).
A search that finds no copy is not a fetch that does not finish: the actor
marks the message gone and runs admission again, on the newest message still
there. So a reply in a thread whose newest message was deleted answers the one
before it, also after the cache is deleted, at the cost of one search, or,
where no search finds the message, once a read has finished
(decided 2026-12-06).

**Example.** Under the filtered scope that starts on 2026-11-05, Ana's "Still
on?", sent on 2026-11-10 with no `Message-ID`, is deleted on the phone, and
the next refresh drops its row and marks it gone. The cache is then deleted.
A reply in `k1` is refused `cannot read the newest message's headers`, nothing
sent: nothing says the message left, and no search can find its digest. The
next refresh lists INBOX, Archive and Sent, holds no row of the digest in any,
and marks it, as Ana dated it, and the server received it, on or after
2026-11-06; the reply then answers "October plans?".

The cost of steps 5 and 6 grows with the selected threads not retired, and
nothing in Akoe caps it ([§FS-record.4.2](../functional-spec/FS-record.md#42-nothing-is-deleted-or-cut-automatically)). The start date selects threads
but does not cut them: a selected thread's older messages are read too, however
far back it began. The person's retirements bound the cost. A read that cannot
finish within the source's timeout fails like any incomplete read, and its cost
is measured ([§AR-testing.7](AR-testing.md#7-measurements)). One message names at most 20 ids to steps 4
and 5, though: of a longer `References` or `In-Reply-To`, step 3 keeps the
first and the last 19, as a mail client trims a long `References`, so one
header of made-up ids cannot make every read search for thousands of them
([§FS-record.1.1.1](../functional-spec/FS-record.md#111-what-a-read-costs), reading 2026-12-07).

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

Settle moves a thread to the archive folder of the request's own scope
([§FS-interfaces.3.3.1](../functional-spec/FS-interfaces.md#331-what-a-refused-settle-says)), which must be the scope holding the thread now
([§FS-names.6.1](../functional-spec/FS-names.md#61-how-a-split-holds-a-conversation-once-and-a-stream-in-no-scope)), or nothing moves.
That folder is named in the account's configuration and read by that
scope, so the moved messages are still read and a later reply brings the thread
back whole; an account whose scope reads no archive folder refuses settle. The
actor runs a settle between observations, never while one is in flight, so no
read sees a thread half moved. On its own connection the adapter `SELECT`s each
declared folder other than Sent and the archive, checks its UIDVALIDITY against
the mail index, and moves the thread's messages in it with `UID MOVE`. It finds
them from the mail index only where the index holds them under that
UIDVALIDITY; otherwise, as after the cache was deleted, it finds them by `UID
SEARCH HEADER Message-ID` for each `Message-ID` the record holds for the thread.
A search that does not finish answers `failed`, never `Settled`.

- A server that does not offer `MOVE` is refused, rather than served with
  `COPY` and `EXPUNGE`, which sets `\Deleted` and can expunge messages another
  client marked.
- `MOVE` carries each message's flags with it and settle sets none, so `\Seen`
  stays as it was.
- A message found in the archive under a `Message-ID` Akoe holds is the same
  message: the mail index gains its new folder and UID, and the conversation's
  id, generation and reply descriptor do not change. That is how settle removes
  nothing from the answer.
- A thread with no message left outside Sent and the archive, as a search of
  every declared folder that finished shows, is `Settled` without a command, so
  a repeat is success, and a settle that failed halfway finishes when it is
  asked again. An empty mail index never counts as that showing.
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

### 4.1 What the mail adapter decides where the steps are silent

- **Rooms.** The reader reports every mail thread as direct. Whether a thread
  is in a label room is the actor's, from the record ([§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)), since a
  plain IMAP server has no labels. A thread's venue name is its first message's
  `Subject` by `INTERNALDATE`; the title the actor gives the thread follows
  each member's place instead ([§AR-forge.2.1](AR-forge.md#21-order-and-when-where-the-table-is-silent), reading 2026-12-07).
- **Digest.** A message with no `Message-ID` is known as `akoe-digest:` and 32
  hex digits, the first 128 bits of SHA-256 over the length-prefixed fields,
  its addresses in lower case. A digest is never searched for on the server,
  and never written into a reply's `In-Reply-To` or `References`.
- **8-bit ids.** An id holding a byte past 7-bit, a raw UTF-8 `Message-ID` or
  one whose stray bytes were read as U+FFFD, is never searched for either,
  completion, settle and the header and words reads alike: a quoted string
  carries 7-bit only (RFC 3501 section 9), and a server holding to that
  answers `BAD`, which would leave every read of the folder unfinished until
  the message left it. Such a message is found as a digest is, through the
  listing and the index (reading 2026-12-07). A reply names it in
  `In-Reply-To` and `References` as it was written, in UTF-8 (RFC 6532), one
  id to a line, where lettre would write an RFC 2047 encoded word that no
  reader takes for an id; its attempt then declares `SMTPUTF8`, as an address
  past ASCII does (below). An older id past 7-bit, one the newest message's
  `References` or `In-Reply-To` name, is named in the reply's `References`
  only where the newest message's own id is past 7-bit too, which needs
  `SMTPUTF8` anyway: a reply to a 7-bit id stays 7-bit, so a server without
  `SMTPUTF8` sends it, threaded under the newest message's id, however the
  thread began ([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), reading 2026-12-07). An id read with U+FFFD for bytes that were not
  UTF-8 is not the id its sender wrote, and a reply leaves it out, as it
  leaves a digest out. Akoe's record does not depend on the two headers: the
  reply's own `Message-ID` joins the conversation's aliases when it is
  admitted ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor) step 8), so its Sent copy and every answer that
  names it join the conversation on the next read (reading 2026-12-07).
- **Akoe's own ids.** The `Message-ID` Akoe assigns is
  `<akoe.<operation>.<16 hex digits>@<domain>>`, the domain the from
  address's, written in ASCII: a domain past it, as `müller.example.org` is,
  in its IDNA form, `xn--mller-kva.example.org`. So every id Akoe issues can
  be searched for, and its Sent filing, a Gmail label and a later reply's
  header fetch find the message, where an 8-bit id would leave each follow-up
  owed for good and `akoe purge` refused (reading 2026-12-07).
- **Addresses.** An address is read as written, in lower case, a quoted
  local part with its quotes: mail-parser reads a bare `"john doe"@example.org`
  as a display name and `@example.org`, so where the header holds the quoted
  form the local part is put back. The SMTP envelope is read from the frozen
  headers the same way, and a recipient they name that cannot be an envelope
  address rejects the attempt before `MAIL FROM`, so no message is accepted
  with a recipient it shows left out of the envelope. The envelope writes a
  domain past ASCII in its IDNA form, `owner@xn--mller-kva.example.org`,
  which a server holding to RFC 6531 takes without `SMTPUTF8`; a local part
  past ASCII declares `SMTPUTF8` where the server offers it and is rejected
  before `MAIL FROM` where it does not, nothing sent. So does a message id
  past ASCII in `In-Reply-To` or `References`, which has no ASCII form either,
  rejected `the SMTP server offers no SMTPUTF8 for a message id past ASCII`.
  The headers keep each address as the account and the newest message wrote
  it, so the owner's copy in Sent reads back as the owner's identity
  (reading 2026-12-07).
- **Retired threads** (step 4). An inbound message new to the store is one
  present on the server whose id is not among the thread's ids in the record
  and whose `From` is not one of the owner's identities. A retired thread with
  nothing new is reported as found, with no words and no body fetched.
- **Held threads** the scope does not select are found by the conversation
  their ids belong to, and reported as not selected, with no words and their
  attachments unknown, so the messages that join them are recorded (step 4).
- **A split by label** (step 4). On an account split by label, the threads in
  the source's scope are the ones the record places in its label rooms, or,
  for the scope of the threads in no label room, every other thread, a new
  one included. The reader is given each thread in a label room with its
  label and ids ([§AR-store.4.1](AR-store.md#41-how-the-mail-index-and-the-people-written-to-are-read)), and selects, completes and reads the bodies
  of no thread another scope holds. The read marks a thread selected only
  under the version of the scope holding it, so another scope's read never
  moves the mark that keeps it selected ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)), and a thread a
  person retired stays retired to its own scope (reading 2026-12-06). Each
  scope's read lists every archive folder of the account's mail scopes, not
  its own alone (step 2): settle moves a thread into the archive of the scope
  holding it, and a first label may later move it to a scope with another
  archive, which must still find the settled messages to report the thread
  whole ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle), [§FS-names.6](../functional-spec/FS-names.md#6-a-thread-that-changes-scope-changes-its-key), reading 2026-12-07). It lists the
  Sent folder Akoe files into too, the first `sent` of the account's mail
  scopes, after its own: another scope's read records Akoe's reply as a
  message of a held thread, and from then on only a read that finds its copy
  shows it, so a scope declaring another `sent`, or none, would lose the
  reply from the thread it holds ([§FS-record.7.3](../functional-spec/FS-record.md#73-how-a-scope-is-written-and-how-activation-writes-it), reading 2026-12-07). A
  scope's own `sent` other than that one is a declared folder of the account
  all the same, though only its scope's read lists it, and a Sent folder: a
  copy there speaks for the owner's message, a reply's header fetch searches
  it with the other Sent folders, a mark of a message gone keeps its rows,
  and a read of another scope lists it before it marks a message gone. So the
  owner's mail filed there by a client of that scope's identity is the newest
  message a reply answers, while the answer shows it ([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message),
  reading 2026-12-07).
- **Author's name.** `author_name` is read from the `From` display name only
  where the body was read, so a retired or held thread's message has none; the
  index keeps no display name. It is the name of the mailbox the author is
  read from, the first with an address: `Smith, John <john@…>`, which
  mail-parser splits at the comma, is named `John`, never `Smith`, and a bare
  quoted local part, which mail-parser reads as a display name, gives none
  ([§FS-names.4.4.1](../functional-spec/FS-names.md#441-a-mail-with-no-address-to-report), reading 2026-12-07).
- **Settle** carries the archive folder of the request's own scope, which the
  actor reads from the configuration, and moves into it; the adapter refuses
  one its account does not declare (reading 2026-12-06). It works in the
  folders of every mail scope of the account. In each it moves the UIDs the
  index holds under the current UIDVALIDITY, and searches a folder with none
  by `Message-ID`, so a repeat with nothing found is `Settled` with no command.
  A message known by a digest alone is found only through the index, so a
  folder with no rows and no `Message-ID` to search is passed over, and a
  thread with a digest answers `Failed`, never `Settled`, only where the index
  locates none of it: no row under the current UIDVALIDITY in a folder settle
  moves from, and none in Sent or the archive, where a row shows the message
  already put away (reading 2026-12-06).
- **`can_settle`** is true until a settle learns the server lacks `MOVE`, then
  false. On Gmail it stays true, so the Gmail refusal reaches the caller.
- **Settle again.** Settle writes nothing, so after a move the index still
  holds the moved UIDs under the incoming folder's UIDVALIDITY until the next
  read. A second settle before then moves those absent UIDs, which moves
  nothing, and answers `Settled`.
- **Times.** The record keeps a time as a 64-bit count of nanoseconds since
  the Unix epoch, which holds 1677-09-21 to 2262-04-11, and a row it cannot
  write fails the whole header fetch it came in. So a `Date` header outside
  that span is read as missing, as one that does not parse is, and an
  `INTERNALDATE` outside it as the span's nearest end, rather than leave every
  read of the folder unfinished while the message is there
  ([§FS-interfaces.3.4.1](../functional-spec/FS-interfaces.md#341-titles-links-and-words-where-the-list-is-silent), reading 2026-12-07).
- **Steps.** Each network step, a connection, a handshake, a command, may take
  20 seconds before it counts as not finished; the `QUIT` or `LOGOUT` that
  ends a session is a step too, and one unanswered changes no outcome
  (reading 2026-12-06). The adapter names itself `localhost` in `EHLO`, a
  name that is no host of the owner's.
- **Untagged answers.** A server may tell of another session's change, such
  as a flag the owner set on the phone, by an untagged `FETCH` inside the
  reader's own `UID FETCH`. Every answer for one UID is taken together, each
  item from whichever answer carries it, so an answer of flags alone is no
  unfinished step, and a UID counts as returning nothing only where no answer
  for it carries the item asked for (reading 2026-12-06).
- **Refusals.** A command finishes only on its own tagged `OK`. A `NO` or
  `BAD`, to `CAPABILITY`, `LIST`, `UID SEARCH`, `UID FETCH`, `UID STORE` or
  any other, is a step that did not finish, whatever untagged answers came
  before it: a refused fetch is no message gone, a refused search no empty
  folder and no copy missing from Sent, a refused label `STORE` no label set,
  and a refused `CAPABILITY` no server without `MOVE` (reading 2026-12-06).
  The other way round, an untagged `NO` or `BAD` refuses nothing: it is a
  warning (RFC 3501 7.1.2), such as the quota alert a server sends as
  `EXAMINE` or `SELECT` opens a folder, and a command it came during
  finishes on its tagged `OK`, so a read, settle or Sent filing is not failed
  for as long as the warning lasts (reading 2026-12-07).
- **Copies** (step 6). A message listed in more than one place, delivered
  twice or in both INBOX and the archive, has its body read from its first
  present copy in reading order. Where that copy's `BODY.PEEK` returns
  nothing, the copy is gone from its folder and the next present copy is read,
  so a live thread leaves a message out only when none of its copies is left
  (reading 2026-12-06). The owner's own copy comes first, though: a copy in
  Sent, then one whose `From` is one of the owner's identities, and only then
  the rest in reading order. A copy in a scope's own `sent` is a copy in Sent
  too, as the read of that scope takes it ([§FS-record.7.3](../functional-spec/FS-record.md#73-how-a-scope-is-written-and-how-activation-writes-it), reading
  2026-12-07). Its author, headers, time and words are all that
  copy's, and the actor titles the thread from it, because the owner's mail
  is captured from Sent ([§FS-record.6.1](../functional-spec/FS-record.md#61-the-owners-own-messages-from-other-clients)) and a list that rewrites `From` for
  DMARC sends the owner's post back under the same `Message-ID`, with the list
  as its author, a subject tag and a footer. So the owner's post stays
  `mine`, and Akoe's own reads its frozen bytes before the list's copy is read
  and after ([§AR-forge.2.1](AR-forge.md#21-order-and-when-where-the-table-is-silent), reading 2026-12-07). A reply is rendered from that
  copy's index row too, never from the first the index lists, and the header
  fetch where the index lacks the row picks the same copy: it searches Sent
  and every scope's own `sent` first, then the rest in reading order, and
  takes the first copy whose `From` is one of the owner's identities, or else
  the first found. So a reply to Bo's mail whose list copy sits in Archive
  goes to Bo, and one after the owner's post comes back from the list keeps
  the post's subject
  ([§FS-sending.11.1](../functional-spec/FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message), reading 2026-12-07). Where the list's copy is all the
  server holds of Akoe's own accepted message that no read has shown yet, as
  while a Sent filing that failed waits on its next pass, the copy does not
  speak for it either: the read leaves the message out, and the answer goes
  on showing it from its frozen bytes until its copy in Sent is read, so the
  order the two copies arrive in changes neither its author, nor its words,
  nor `mine` (reading 2026-12-07). Whichever copy a read does report it
  from, a message whose `Message-ID` is an operation's of its conversation
  is recorded as Akoe's own: by the account's address, `mine`, at the `Date`
  of its frozen bytes (reading 2026-12-07).
- **Labels.** A Gmail label is written into the `UID STORE` command line as a
  quoted string, which carries no CR or LF, so rendering refuses a label
  holding any control character, and a label follow-up never writes one
  (reading 2026-12-06). Rendering also refuses an empty label, which names no
  room ([§FS-interfaces.4.5](../functional-spec/FS-interfaces.md#45-what-akoe-prints-when-it-fails)), so no operation is admitted whose accepted
  Record could not note its label (reading 2026-12-06). A quoted string is
  7-bit too, so the follow-up writes the name in IMAP's modified UTF-7 (RFC
  3501 section 5.1.3), `Suppliers/Café` as `Suppliers/Caf&AOk-` ([§AR-networks.7](AR-networks.md#7-how-an-adapter-spells-a-room)),
  and a server holding to that grammar takes it; the room keeps the label as
  the operation gave it (reading 2026-12-07).
- **Trust.** A `ca_file`'s roots are added to the Mozilla roots, for IMAP and
  SMTP alike ([§FS-privacy.1.1](../functional-spec/FS-privacy.md#11-expiry-the-mail-connection-and-secrets-in-the-configuration)).

Source: reading 2026-12-05, 2026-12-06 and 2026-12-07; decided 2026-12-06 (owner-delegated): a read that finished listing every declared folder marks gone the recorded messages no search finds and no row locates, within the days its listing covers, and `mail_dropped` stays for the rest, so a deleted cache leaves no reply refused for good where a read can prove the message gone, and none answers a message before one still there; decided 2026-12-06 (owner-delegated): those days are judged by the `Date` as well as by the copy the record took, and a mail with no `Date` not at all, because a message's copies may reach the server days apart and only its `Date` bounds them all, so the decision holds for mail sent and received from the day after the start date, and the rest stays refused while it is the newest; [§AR-networks.4](AR-networks.md#4-mail), [§AR-store.4.1](AR-store.md#41-how-the-mail-index-and-the-people-written-to-are-read), [§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room), [§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle), [§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act), [§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act).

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

On Slack and Discord the channel's history holds a native thread's root, and
on Slack also a reply sent to the channel as well. The reader marks such a
message, so the cutter gives it no unit of the channel's stream and it is
recorded as a member of its thread ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes), [§AR-crates.1](AR-crates.md#1-the-crates)): on Slack a message
with replies whose `thread_ts` equals its own `ts` is a root, and one with
`subtype: thread_broadcast` is its thread's reply; on Discord a channel message
is a root when a thread was started from it, which the thread's channel shares
its id with. A root recorded into a unit before its first reply arrived stays
the Open of [§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes).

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
the unit that holds the message, under that unit's key, and one of a message
none of the owner's identities wrote brings the unit back if a person had
retired it ([§FS-record.6.4](../functional-spec/FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)). The mail reader needs no such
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

A keeper records every message it receives, one dated before the scope's start
date included, such as history the linked device receives at pairing; the
cutter gives such a message no unit ([§AR-overview.4.1](AR-overview.md#41-messages), [§FS-record.7](../functional-spec/FS-record.md#7-declared-scope)).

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
| mail | `mail:<address>/label/<label>` | the account's address in lower case, and the label as the first labelled operation's `--label` gave it, read from the ledger and never from the server ([§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)) |
| WhatsApp | `whatsapp:<group JID>` | the group's JID, `<id>@g.us` |
| Signal | `signal:group:<group id>` | the group id, as signal-cli reports it |
| Slack | `slack:<team id>/<channel id>` | the id of the team that hosts the conversation, as Slack reports it, never the reading account's own team, so a channel shared between workspaces is spelled the same from each; and a channel id: the channel's, the group DM's, or for a thread its parent channel's |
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

**Example.** `akoe send --label Suppliers/Café` on `Sourcing@Example.org` puts
its thread in room `mail:sourcing@example.org/label/Suppliers%2FCafé`, on an
ordinary IMAP server as on Gmail; on Gmail the label follow-up writes the name
as `Suppliers/Caf&AOk-`, IMAP's modified UTF-7, which the room never reads. A
Slack channel hosted by team `T024BE7LD` and shared with another workspace is
`slack:T024BE7LD/C0123ABCD` in the answers of an account in each. A Discord
thread whose `parent_id` is channel 42 in guild 7 is in room `discord:7/42`,
from whichever account reports it.
