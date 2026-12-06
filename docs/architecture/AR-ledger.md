# AR-ledger: admission is one transaction, an attempt is bracketed by two, and recovery never resubmits

How the account actor carries out [§FS-sending](../functional-spec/FS-sending.md#fs-sending-each-authorized-operation-is-admitted-once-attempted-at-most-once-and-recorded-as-accepted-rejected-or-unknown). The tables are [§AR-store.3](AR-store.md#3-the-ledger-tables); the
crate is `akoe-ledger`, which holds the rules and calls the store and the
adapter through traits, so it is tested without a network or a disk
([§AR-testing.2](AR-testing.md#2-unit-tests-hold-the-rules)).

A conversation here is the physical one the store keeps, one `conversation`
row ([§AR-store.2](AR-store.md#2-the-record-tables)). Where a stream is reported in units, as episodes
`<stream>~<n>` ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes)) or as exchanges in a room read `addressed`
([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)), the conversation is the whole stream: its operations, its
generation and what blocks it belong to the stream, and every unit shares them.

## 1. An operation's states

```text
            admit                 mark                 adapter returns
 request ─────────▶ admitted ─────────────▶ attempting ─────────────▶ accepted
                       │                        │        ├──────────▶ rejected
                       │ crash before mark      │        └──────────▶ unknown
                       ▼                        │ crash                  │ a person's akoe resolve
                    rejected                    ▼                        ▼
             ("not attempted")               unknown          unknown, with a finding:
                                                               sent or not-sent
```

`accepted`, `rejected` and `unknown` are the outcomes, and each is final: Akoe
never changes an outcome. A person's `akoe resolve` adds a finding to an
`unknown` operation, `sent` or `not-sent`, with the evidence it was made on; the
outcome stays `unknown`, because Akoe still does not know
([§FS-sending.3](../functional-spec/FS-sending.md#3-unknown-blocks-the-thread)). An `unknown` operation with a finding no longer blocks its
conversation.

An operation holds: its number (per account, increasing), its kind (`reply` or
`send`), its destination, the request's identity, the frozen bytes the adapter
will submit, the native id Akoe assigned before submission where the network
lets it (a mail `Message-ID`), the caller's uid and
`--as` project, and a timestamp for every state.

- **Destination.** A reply's is its descriptor's conversation key and
  generation. A send's is its caller key and the conversation it goes into: for
  `--reply-to`, the descriptor's conversation and generation as well; on a chat
  network, the contact's or group's stream; for a new mail, the conversation
  created when the key's first operation was admitted, which a definite failure
  tried again under the same key goes into too. So every operation names a
  conversation, which the Blocked step and the generation it advances read.
- **Identity.** A reply's is its trimmed text. A send's is its frozen payload as
  [§FS-interfaces.4.1](../functional-spec/FS-interfaces.md#41-akoe-send) defines it: the recipients, To and Cc, the subject, the label
  and the body's bytes, and for `--reply-to` the descriptor. It never includes
  the command line, the `--body-file` path or `--as`, which is provenance, so
  the same payload sent again from another file or under another `--as` is the
  same operation.

**Example.** Operation 7 on `mail-me`: kind `reply`, conversation 17 at
generation 3, identity "Thanks, confirmed.", frozen bytes the full RFC 5322
message with `Message-ID: <akoe.7.3f9c@example.org>`, uid 1000, as `ephor`.

## 2. Admission is one transaction in the account's actor

The actor admits a request in one store transaction, testing in the order
below. [§FS-sending.5](../functional-spec/FS-sending.md#5-admission) states each test; its lookup comes before every refusal, so
a request the ledger already holds is answered as recorded, whatever would
refuse a new one.

1. **Lookup.** Find an operation with the same destination and identity (for a
   reply, conversation key, generation and text; for a send, the caller key,
   whose newest operation is the one found). A reply matches an operation
   recorded under its descriptor's key, and one recorded under another key of
   its merge set only at a generation from the merge's on, since before the
   merge the two counted apart ([§AR-store.2](AR-store.md#2-the-record-tables), reading 2026-12-06).
   A reply's conversation key and generation are its descriptor's
   ([§AR-forge.4](AR-forge.md#4-the-reply-descriptor)); on a stream the key is the stream's, so an operation is found
   through the descriptor it was drafted on even after a newer unit opened. The
   lookup reads only the ledger: it needs no lease and runs on a restored
   account too.
   - Found `accepted`: answer it, reconciled; send nothing.
   - Found `unknown` with the finding `sent`: answer it as accepted, saying a
     person found it sent; send nothing.
   - Found `unknown` with no finding: answer `unknown`, naming it.
   - Found `admitted` or `attempting`: wait for that attempt's outcome and
     answer it; the request joins the attempt in flight and starts none.
   - Found `rejected`, or `unknown` with the finding `not-sent`: go on, as a new
     operation.
   - A caller key found with a different identity: refuse, naming it
     ([§FS-sending.7](../functional-spec/FS-sending.md#7-new-outbound-mail-takes-a-caller-key)).
2. **Restored.** An account restored from a copy that no person has released
   yet: answer `unknown`, naming the copy, and write nothing, because the
   request may match an operation admitted after the copy ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act)).
   This comes before the Vouch step, since a restored keeper starts without its
   lease. A reply's descriptor that names no conversation of the account is
   refused, a `not-found` of a conversation ([§AR-rpc.3](AR-rpc.md#3-error-codes)), only after this step:
   on a restored account it answers `unknown` like anything new, because the
   copy lacks every conversation first seen after it.
3. **Vouch.** A keeper account without its lease ([§AR-networks.3](AR-networks.md#3-the-lease)): refuse
   `cannot-vouch`, "cannot vouch it has seen the newest messages; nothing
   sent" ([§FS-sending.5.6](../functional-spec/FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new)).
4. **Blocked.** Any `unknown` operation without a finding on the conversation:
   refuse `blocked`, naming it. On a stream that is any operation in any of its
   units, so an `unknown` from `~3` blocks a reply in `~4`.
5. **Stale.** The request's generation is older than the conversation's:
   refuse `stale`, naming the fact that moved it on from the request's
   generation: a message, a revision or a tombstone, with the unit it belongs
   to if any, a tombstone named by its author and time and never by the deleted
   words; an accepted operation; a finding of `sent`; or a merge, named by the
   other issued id and when it was found
   ([§FS-sending.5.3](../functional-spec/FS-sending.md#53-a-stale-never-sent-draft-is-refused)). Each such fact records the generation it advanced to
   ([§AR-store.2](AR-store.md#2-the-record-tables)), which is how the actor finds it.
6. **Used generation.** An operation at this generation with another identity,
   unless it is `rejected` or found `not-sent`: refuse, naming it
   ([§FS-sending.5.4](../functional-spec/FS-sending.md#54-a-used-generation-refuses-a-different-payload)).
7. **Allowed.** The account can send at all (its adapter's `can_send`,
   [§AR-networks.2](AR-networks.md#2-the-adapter-traits)); for `send`, the `--as` project is in the account's
   `senders`; for a reply from ephor, the account has `replies` on
   ([§FS-sending.8](../functional-spec/FS-sending.md#8-the-sender-allowlist-guards-against-mistakes)). Otherwise refuse, naming why, such as "this account cannot
   send"; through `akoe-forge` that is the typed `refused` with exit 0
   ([§AR-forge.3](AR-forge.md#3-reply)). An account whose record quota is full refuses here too,
   naming the quota, because admitting grows the record and an admitted
   operation's later commits must not be refused ([§AR-store.5](AR-store.md#5-quota-backup-and-purge)).
8. **Admit.** Render the frozen bytes, assign the native id, insert the
   operation as `admitted`. A mail reply whose newest message's headers the
   mail index lacks had them fetched before this transaction, and only once
   steps 1 to 7 had found nothing to answer or refuse ([§AR-networks.4](AR-networks.md#4-mail)). For a
   new mail, create in the same transaction its `conversation` row with an
   issued id, its `thread` unit, and the assigned `Message-ID` as an alias, so
   the Sent read-back and every reply join it; on a chat network create the
   contact's or group's stream likewise where Akoe has none. A new mail whose
   key the lookup found `rejected` or found `not-sent` creates none: it goes
   into the conversation that key's first operation created, which keeps its
   id and aliases, and its own `Message-ID` joins them. A mail reply's or
   `--reply-to` send's `Message-ID` joins the aliases of the conversation it
   answers in the same way, so its Sent read-back and every answer to it join
   that conversation even where its headers name none of the thread's ids, as
   when every id the thread holds is 8-bit ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent), reading
   2026-12-07). A conversation no observed message belongs to yet is not
   reported by `messages`.

A refusal writes nothing, so its diagnosis may be finished after the
transaction: on mail, whose words the store does not keep, the actor reads the
words of the message a stale refusal names with `BODY.PEEK` on a connection of
its own, and names that message by its author and time alone when the read does
not finish ([§AR-store.4](AR-store.md#4-words-are-stored-only-where-the-network-keeps-none)).

Because the actor handles one request at a time, two identical requests
arriving together are admitted once and answered twice.

**Example.** Case (d) of [§FS-sending.6](../functional-spec/FS-sending.md#6-the-five-cases): the saved generation-3 request arrives
after the conversation reached generation 5. The lookup finds operation 7
accepted and answers it; the Stale step, which would have refused it, never
runs.

**Example.** On `wa-me`, operation 7 was accepted, operation 10 is `unknown`,
and the keeper has lost its lease. An exact replay of 7 is found by the lookup
and answered accepted; an exact replay of 10 is answered `unknown`, naming it.
A new reply that matches neither reaches the Vouch step and is refused
`cannot-vouch`, "cannot vouch it has seen the newest messages; nothing sent".

**Example.** Operation 14, a reply drafted in
`wa-me-direct:15550142@s.whatsapp.net~3`, is `unknown`, and the stream has
since opened `~4`. A reply drafted in `~4` matches nothing
at the lookup and is refused at the Blocked step, naming operation 14: the two
units are one stream with one ledger.

### 2.1 Where the steps the list leaves out run, and how a merge set is read

- **Another account or version.** For a reply from ephor, the descriptor's
  `akoe` version and account UUID are checked before the lookup: a descriptor
  of another namespace names nothing in this ledger and must never be answered
  from it, so the lookup could find nothing for it. For a `--reply-to` send
  they are checked after the key's own lookup and the restored hold.
- **A descriptor naming no conversation** of the account is refused `not-found`
  right after the restored hold, before the Vouch step.
- **Vouch** refuses every new request on a keeper without its lease, a chat
  send without a descriptor included, as step 3 says; [§FS-sending.5.6.1](../functional-spec/FS-sending.md#561-a-new-chat-send-without-the-lease) states
  it for the person.
- **A new chat send** goes into the stream the actor resolved from its `--to`
  before admission; one that reaches the ledger with no stream is a defect.
- **Stale across a merge.** Before a merge the two conversations counted on
  counters of their own. So the first fact after a draft's generation is looked
  for in the descriptor's own conversation, and in the rest of the set only
  from the merge's generation on: a draft from before the merge is refused
  naming the merge, never the other row's earlier messages. The Blocked step
  reads every operation of the set, as [§AR-store.2](AR-store.md#2-the-record-tables) says; the lookup and the
  Used-generation step read the descriptor's counter as Stale does, an
  operation of the rest of the set only from the merge's generation on
  (reading 2026-12-06). So when rows `k17` and `k18` are each at generation 3,
  and "Thanks!" is operation 7 on `k17`, `unknown`, and operation 8 on `k18`,
  accepted, the replay of `k17`'s saved descriptor after their merge finds
  operation 7 and is answered `unknown`, naming it, never with operation 8's
  acceptance ([§FS-sending.5.1](../functional-spec/FS-sending.md#51-an-identical-request-returns-the-recorded-outcome), [§FS-sending.9](../functional-spec/FS-sending.md#9-what-akoe-never-does-when-sending)).
- **A descriptor newer than its conversation**, which only a restore's counters
  going back can leave ([§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act)), is not stale, and the Used-generation
  step runs at the descriptor's generation.
- **Used generation** never fires in a consistent store: Blocked and Stale run
  first, and an accepted operation or a finding of `sent` always advances the
  generation. It stays, for a store whose generation lags its operations, as
  after a restore. [§FS-sending.5.4](../functional-spec/FS-sending.md#54-a-used-generation-refuses-a-different-payload)'s example, a request at the generation of
  operation 12 while 12 is being attempted, is refused at Blocked, naming 12.
- **Allowed** runs where the list puts it, after Vouch, Blocked and Stale, so a
  request to an account that cannot send, or has replies off, may be refused as
  blocked or stale first. A full quota is a record that has reached it
  ([§AR-store.5.1](AR-store.md#51-how-the-quota-a-copys-date-and-purge-are-read)).
- **Admit** is held to the quota too (reading 2026-12-06). Allowed sees the
  record as it stands, and the operation step 8 inserts, with its payload,
  identity and frozen bytes, grows it; the Admit commit is none of the commits
  [§AR-store.5.1](AR-store.md#51-how-the-quota-a-copys-date-and-purge-are-read) exempts. So once the operation is inserted, a record past the quota
  is refused naming the quota, as Allowed names it, the transaction dropped
  and nothing sent, and one left at the quota exactly is admitted, the quota
  then full ([§FS-record.4.3.1](../functional-spec/FS-record.md#431-how-a-quota-is-written-and-when-it-is-full)).
- **Found sent.** An operation a person found sent is answered as accepted,
  marked found sent, with no acceptance time, since the network never
  acknowledged it ([§FS-interfaces.4.1.1](../functional-spec/FS-interfaces.md#411-recipients-the-body-and-answers-the-example-leaves-out)).
- **Held.** A new request under a restore's hold is answered with no operation,
  and a new mail with no conversation either ([§AR-rpc.2.5](AR-rpc.md#25-what-the-wire-carries-where-the-table-is-silent)).

Source: reading 2026-12-05 and 2026-12-06; [§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor), [§AR-store.2](AR-store.md#2-the-record-tables), [§AR-forge.4](AR-forge.md#4-the-reply-descriptor), [§FS-sending.5](../functional-spec/FS-sending.md#5-admission), [§FS-sending.5.6](../functional-spec/FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new).

## 3. The attempt protocol

An attempt is bracketed by two transactions:

1. **Mark.** Set the operation `attempting` and commit. Nothing has been sent.
2. **Submit.** Hand the frozen bytes to the adapter's `attempt`
   ([§AR-networks.2](AR-networks.md#2-the-adapter-traits)), once. The adapter performs no retry of its own and
   classifies the result as `accepted`, `rejected` or `unknown`.
3. **Record.** In one transaction, write the outcome, the network's own id if it
   returned one, and on `accepted` advance the conversation's generation
   ([§AR-ledger.5](AR-ledger.md#5-the-generation)). On a chat network an `accepted` message is also recorded,
   in the same transaction, as an `observed` row of the owner's under the
   native id the network returned or Akoe assigned, with no generation of its
   own, since the acceptance advanced it, and the cutter gives it its unit as
   for any message:
   the stream's open unit, the next one after a close, or none in a room read
   `addressed` with no exchange open ([§AR-overview.4.1](AR-overview.md#41-messages)). That unit is the
   operation's, and `send` returns its id, or the stream's id where it has
   none or the outcome is `unknown` or `rejected` ([§FS-sending.7](../functional-spec/FS-sending.md#7-new-outbound-mail-takes-a-caller-key)). The keeper's
   later echo of the message, or a read that shows it, carries that native id
   and is that row, so it advances nothing and joins no other unit.

The actor serves other requests on the same account while an attempt is
in flight, but admits none on the attempting operation's conversation: the
Blocked step of admission treats `attempting` as blocking, like `unknown`.

Work that follows acceptance and touches the network again, such as applying a
label ([§FS-interfaces.5](../functional-spec/FS-interfaces.md#5-labels-are-the-senders-act)) or filing the sent copy ([§FS-sending.11](../functional-spec/FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would)), is a
follow-up of the operation, recorded beside it and repeated until it succeeds.
A follow-up never submits the message again. A Sent filing whose `APPEND` did
not finish may have been stored, so the next try first runs `UID SEARCH HEADER
Message-ID` for the operation's `Message-ID` in Sent, and marks the filing done
when the copy is there.

A label is a follow-up only on a server that has labels, which is Gmail; on an
ordinary IMAP server the label is Akoe's record alone, and the thread's room is
read from the operation ([§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)).

**Example.** On a Gmail account, `akoe send --label suppliers` is accepted as
operation 41; the `STORE +X-GM-LABELS` that labels it fails. Operation 41 stays
`accepted`, its label follow-up stays `pending`, and the actor tries the label
again on its next pass. No second SMTP session opens.

### 3.1 What the attempt records where the protocol is silent

- A `--reply-to` send records as its unit the unit it was admitted through, as
  [§AR-store.3](AR-store.md#3-the-ledger-tables) says of every reply, and purge reads that; only a chat send
  without a descriptor records the unit its message joined. For a chat
  `--reply-to` send, `send` names the stream's id ([§FS-interfaces.4.1.1](../functional-spec/FS-interfaces.md#411-recipients-the-body-and-answers-the-example-leaves-out)).
- An accepted chat message for which the network returned no id, and Akoe
  assigned none, is not recorded as an `observed` row, since it has no native
  id to be recorded under.
- `render` needs the account's `Sender` inside the admission transaction, while
  the attempt may take the sender into a task of its own. So the actor keeps
  `render` reachable while an attempt is in flight, by sharing the sender or by
  waiting for it to come back: the ledger borrows the sender at admission, and
  borrows it mutably for the attempt.
- A follow-up's next pass is one of three: right after an acceptance, once at
  `akoed`'s start for what an earlier run left pending, and every 60 seconds
  over every account. One pass runs per account at a time, with a shared
  sender, off the actor. The timer starts each account's pass on its own, so
  an account whose network keeps its pass waiting, or whose actor is busy,
  holds back no other account's (reading 2026-12-07). A pass holds the
  account's actor only for its visits, never while a follow-up waits on the
  network, so a `reload` or `restore` of the account never waits on it
  ([§AR-overview.5.1](AR-overview.md#51-what-a-start-does-where-this-is-silent)). One pass per account holds across that restart too:
  whether a pass runs is kept by the account's name, not on its actor, so
  the restarted account's pass is deferred while a pass the actor before it
  started still has a follow-up on the network, because two tries of one Sent
  filing at once could each search before the other's `APPEND` is stored and
  both append. That pass starts no follow-up once its actor has stopped,
  leaving the rest pending for the next pass (reading 2026-12-07). A pass
  starts no follow-up once it has run 60 seconds either, leaving the rest
  pending for the next pass, and goes round again for
  follow-ups owed while it ran only after a round in which every follow-up it
  tried finished; after any other round the timer comes for them.
- A mark or a record whose transaction fails while `akoed` runs leaves no
  operation in flight that nothing finishes (reading 2026-12-06). An outcome
  whose record the store failed is kept and recorded again, when an identical
  request finds the operation and at the start of each follow-up pass, since
  the record is no submission; the request waits on that record, not on an
  attempt. The account's actor also records each one again as it stops, at a
  `reload`, a `restore` or `akoed`'s stop, before its store closes (reading
  2026-12-07), so a stop leaves recovery no known outcome to settle `unknown`;
  only one whose record fails then too is left to recovery. `akoed`'s stop
  tells every actor at once and waits one bounded grace for them all, which
  an attempt in flight off the actor can outlast, so an actor told of the stop
  records what it holds at once, rather than leave it to its end: it drops the
  visit it is in, a read of the network for `messages`, `thread` or `wait`,
  or a `settle`, whose client is answered `unavailable`, restarting, as every
  request the stop finds is ([§AR-overview.5.1](AR-overview.md#51-what-a-start-does-where-this-is-silent)), and from then on runs only a
  visit that finishes without waiting, such as an attempt's record, so an
  attempt that ends within the grace is recorded too (reading 2026-12-07).
  Every visit runs as far as it goes without waiting before the stop is
  looked at, so one the actor took in just as the stop began, such as an
  attempt's record, is never dropped unrun (reading 2026-12-07). A
  read dropped so leaves nothing half done: what it refilled of the mail index
  is cache, and only a read that finished marks a message gone
  ([§AR-networks.4](AR-networks.md#4-mail)). An operation no attempt of this `akoed` will finish, as after a
  mark that did not commit, is settled as recovery settles it ([§AR-ledger.4](AR-ledger.md#4-recovery-after-a-crash)),
  `admitted` becoming `rejected` with "not attempted: its mark was not
  recorded" and `attempting` becoming `unknown` with "its outcome was not
  recorded", and admission runs again: an identical request joins only an
  attempt that runs, and never blocks on one that does not.
- The Record of an accepted send, and a finding of `sent`, note the label's
  room, and never depend on the label's spelling: a label that spells no room
  that can be read back, as an empty one, which rendering refuses, places
  nothing, and the transaction commits (reading 2026-12-06).
- A pending follow-up whose operation has no frozen bytes left cannot be done.
  A pass passes it over with a line naming the operation, and goes on with
  every other, so one such row holds up no other operation's follow-up
  (reading 2026-12-06).

Source: reading 2026-12-05, 2026-12-06 and 2026-12-07; [§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol), [§AR-store.3](AR-store.md#3-the-ledger-tables), [§AR-networks.2](AR-networks.md#2-the-adapter-traits), [§FS-sending.7](../functional-spec/FS-sending.md#7-new-outbound-mail-takes-a-caller-key), whose "next pass" names no period.

## 4. Recovery after a crash

Before `akoed` opens its sockets, each account's recovery runs in one
transaction:

- `attempting` becomes `unknown`, with "Akoe stopped during the attempt": the
  bytes may have reached the network ([§FS-sending.2](../functional-spec/FS-sending.md#2-one-attempt-three-outcomes)).
- `admitted` becomes `rejected`, with "not attempted: Akoe stopped before the
  attempt": the mark was never committed, so nothing was submitted.
- A pending follow-up of an accepted operation stays pending.

**Example.** `akoed` is killed between the mark and the SMTP `DATA`. Recovery
cannot tell that nothing was sent, because the mark is the last durable fact;
operation 12 becomes `unknown`, and its thread is blocked until a person
resolves it.

## 5. The generation

Each conversation has one generation in the store, on its `conversation` row;
on a stream reported in units, every unit shares it, and two conversations a
merge joined share their canonical conversation's ([§AR-store.2](AR-store.md#2-the-record-tables)). It
advances in the same transaction as the fact behind it, and the fact records
the generation it advanced to, so the Stale step can name it ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)):

- once per message the first time Akoe observes it, by its native id, whether
  or not a reported unit holds it; Akoe's own accepted message, read back later
  with the native id Akoe assigned, does not advance it again;
- once per operation recorded `accepted`, at that moment;
- once per finding of `sent`, unless a message Akoe correlated with the
  operation already advanced it;
- once per revision and once per tombstone, whichever unit holds the message
  ([§FS-record.6.2](../functional-spec/FS-record.md#62-edits-are-revisions-deletions-are-tombstones), [§FS-record.6.4](../functional-spec/FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back));
- once per merge, to one past the greater of the two conversations'
  generations, recorded on the `merge` row ([§AR-store.2](AR-store.md#2-the-record-tables), [§FS-names.1.4](../functional-spec/FS-names.md#14-merged-threads-keep-both-ids)).

These are [§FS-sending.4](../functional-spec/FS-sending.md#4-the-thread-generation)'s events. Not all of them are moves ephor sees: a
room message an exchange leaves out, or an edit in an older unit, advances the
generation while the newest unit shows ephor no new message. The reply
descriptor ([§AR-forge.4](AR-forge.md#4-the-reply-descriptor)) changes with the generation all the same, on purpose,
so a draft made before such a move is refused as stale: the stream moved under
it even where the unit did not.

**Example.** On `wa-me`, the stream with Ana is at generation 12 and ephor
drafts "Lunch on Friday?" in `~4`, its newest unit. Ana then edits "€100" to
"€1,000" in `~3`, which closed weeks ago. The revision advances the stream to
13 and records 13; `~4` shows ephor no new message, but its descriptor now
carries 13. After a refresh ephor refuses the draft itself; before one, `p`
reaches Akoe and is refused `stale`, naming Ana's edit in `~3`.

**Example.** Operation 7 is accepted at generation 3 and the conversation moves
to 4. The next refresh reads the sent copy from Sent with `Message-ID:
<akoe.7.3f9c@example.org>`, finds it is operation 7's, and leaves the
generation at 4.

### 5.1 Akoe's own message read back before its outcome

Akoe's own message read back before its outcome is recorded is that message's
first observation: it advances the generation and is linked to its operation,
and the `accepted` recorded later advances nothing. Read back after the Record,
it advances nothing. Either way the message counts once ([§FS-sending.4](../functional-spec/FS-sending.md#4-the-thread-generation)).

Source: reading 2026-12-05; [§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol), [§AR-ledger.5](AR-ledger.md#5-the-generation), [§FS-sending.4](../functional-spec/FS-sending.md#4-the-thread-generation).

## 6. Resolving an `unknown`

`sudo -u akoe akoe resolve <account> <operation> sent|not-sent` records a
person's finding on an `unknown` operation, with the evidence Akoe showed beside
it ([§FS-sending.3](../functional-spec/FS-sending.md#3-unknown-blocks-the-thread)). `sent` advances the generation ([§AR-ledger.5](AR-ledger.md#5-the-generation)); `not-sent`
does not. Either unblocks the conversation, on a stream every unit of it. The
words match ephor's own `ephor reply ID --resolve sent|not-sent`, which settles
ephor's saved send and not Akoe's ledger. So a person resolves in Akoe first and
then in ephor: ephor reports nothing back, so the actor cannot see a resolution
made only in ephor, and the conversation stays blocked until `akoe resolve`
records a finding ([§FS-loop.4](../functional-spec/FS-loop.md#4-when-a-send-is-unknown)). Until then the operation is among the items
`akoe:attention` lists, whoever started it ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)). Akoe never
resolves an operation from evidence by itself, however strong the evidence.

**Example.** Operation 10 is `unknown`; a message with its `Message-ID` turns up
in Sent and `akoe operation` shows it as evidence. The owner runs `sudo -u akoe
akoe resolve mail-me 10 sent`. The read-back of that message already advanced
the conversation, as a new message, so the finding advances nothing more; the
conversation accepts replies again, and operation 10 leaves `akoe:attention`. Had the
owner resolved it only in ephor, Akoe would have seen nothing: the next reply on
the thread would still be refused, naming operation 10.

### 6.1 A finding asked for again

- The same finding again is answered as recorded, and records nothing.
- A different finding on an operation that already has one is refused, naming
  the finding it has.
- A finding on an operation that is not `unknown` is refused, and one on a
  number the ledger lacks is not found ([§AR-rpc.3.1](AR-rpc.md#31-what-answers-the-cases-the-table-leaves-out)).

Source: reading 2026-12-05; [§AR-ledger.6](AR-ledger.md#6-resolving-an-unknown), [§FS-sending.3](../functional-spec/FS-sending.md#3-unknown-blocks-the-thread); the example above follows [§AR-ledger.5](AR-ledger.md#5-the-generation), under which a finding of `sent` does not advance a generation a correlated message already advanced.
