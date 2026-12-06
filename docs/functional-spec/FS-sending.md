# FS-sending: each authorized operation is admitted once, attempted at most once, and recorded as accepted, rejected or unknown

How Akoe sends, and what it never does when sending. This is the outbound half
of [§GRUND-akoe.1](../grund.md#1-what-it-removes). Who may ask Akoe to send is [§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes) and
[§FS-privacy.4](FS-privacy.md#4-confinement-is-a-precondition-not-a-feature); the command surfaces are [§FS-interfaces](FS-interfaces.md#fs-interfaces-ephor-reads-akoe-through-the-forge-protocol-and-programs-through-a-small-command-line).

## 1. Operations and the ledger

An operation is one authorized outbound message: its account, its destination,
and its full payload. The destination is a thread's reply descriptor for a reply
([§FS-interfaces.3.2](FS-interfaces.md#32-reply)), or a caller's key for a new conversation ([§FS-sending.7](FS-sending.md#7-new-outbound-mail-takes-a-caller-key)).
Akoe freezes the payload when it admits the operation and writes the operation
to the account's ledger ([§FS-record.2.2](FS-record.md#22-record-and-cache)) before any attempt. Every later change
to the operation is written in the same transaction as the fact behind it.

**Example.** The owner posts "Thanks, confirmed." to a supplier thread. Akoe
writes operation 7, with the thread, its generation and those exact bytes, to
the `mail-me` ledger, and only then opens the SMTP session.

Source: V-A04, V-A08.

## 2. One attempt, three outcomes

Akoe makes at most one attempt per operation: one submission of the frozen
message to the network. The attempt ends in one of three outcomes:

- `accepted`: the network acknowledged that it accepted the message;
- `rejected`: the network definitively refused it, or the attempt failed before
  the message could reach the network;
- `unknown`: the attempt may have reached the network and no acknowledgement
  came.

Success is reported only on `accepted`, never on a queue append or a handoff to
a local daemon. `accepted` promises acceptance, not delivery. An operation found
in flight after a crash or kill is recorded `unknown` and is not attempted
again. A request to send the words of a `rejected` operation again is a new
operation ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)).

**Example.** Three SMTP attempts end three ways. The connection is refused
before `MAIL FROM`: `rejected`. The server answers the message data with a 550:
`rejected`. The session times out after the final `.` with no reply: `unknown`.

Source: V-A01, V-A02, V-A08.

## 3. `unknown` blocks the thread

While any operation on a thread is `unknown`, Akoe admits no operation on that
thread: an exact replay of the `unknown` operation answers `unknown`
([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)), and any other request is refused with a diagnosis naming the
operation. On a stream the thread is the whole stream, not one of its units
([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)): an `unknown` operation sent from `~3` blocks every other reply in
the stream, `~4` included, until a person resolves it. Only a person resolves an `unknown`; Akoe never resolves
one by itself and never resubmits. A message Akoe can correlate with the
operation by a native id, such as the Message-ID it set, is shown beside the
operation as evidence. Correlation is not resolution, and absence from the Sent
folder does not prove that the network did not accept the message. After a
person resolves an `unknown`, sending the same words again is a new operation.

**Example.** Operation 10, "See you Monday", is `unknown`. Every other reply to
that thread is refused with `blocked: operation 10 may have been accepted`, and
an exact replay of operation 10 answers `unknown` ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)). A message
with operation 10's Message-ID later appears in Sent; Akoe shows it beside
operation 10, and the thread stays blocked until a person resolves it.

A person resolves an `unknown` with `sudo -u akoe akoe resolve <account>
<operation> sent|not-sent`, the same words as ephor's own `ephor reply ID
--resolve`. The outcome stays `unknown`, because Akoe still does not know; the
finding, its time and the evidence Akoe showed are recorded beside it, and the
thread admits operations again. `sent` advances the generation
([§FS-sending.4](FS-sending.md#4-the-thread-generation)); `not-sent` does not, and frees the operation's generation
([§FS-sending.5.4](FS-sending.md#54-a-used-generation-refuses-a-different-payload)). Resolving in ephor settles ephor's saved send and not Akoe's
ledger, and ephor tells Akoe nothing of it, so a person resolves in Akoe first
and then in ephor ([§FS-loop.4](FS-loop.md#4-when-a-send-is-unknown)). While an `unknown` has no finding, whoever started
it, `akoe:attention` lists it and asks for the person ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)); the
entry gives Akoe's resolve command, and the ephor send it came from when Akoe
knows it. Resolving in ephor alone leaves it listed, because Akoe cannot see
that resolution.

**Example.** The owner checks the supplier's inbox by phone, sees "See you
Monday" arrived, and runs `sudo -u akoe akoe resolve mail-me 10 sent`. The
thread moves to the next generation and admits replies again; `akoe operation
--account mail-me 10` shows `"outcome": "unknown", "finding": "sent"`, and
`akoe:attention` no longer lists operation 10. The owner then settles ephor's
saved send with `ephor reply mail-me:k1 --resolve sent`.

Source: V-A01, V-A08; ephor's FS-005-dispatch (`--resolve`, 2026-10-08); matters V-C13, matters V-A01, matters V-A12, matters V-A17, matters ruling V-D03; settled 2026-10-13, amended 2026-12-05 because Akoe cannot see a resolution made only in ephor, so a person resolves in Akoe first.

## 4. The thread generation

Each thread has a generation, a counter that advances on:

- every message observed in the thread, whoever wrote it, including the owner's
  own from other clients ([§FS-record.6.1](FS-record.md#61-the-owners-own-messages-from-other-clients)), once, the first time it is observed;
- every operation Akoe records as `accepted` on the thread, at the moment it
  records it, before any read shows the message, because SMTP submission alone
  files no copy in the mailbox Akoe reads;
- every finding of `sent` on an `unknown` operation ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)), unless the
  operation's message was already observed;
- every revision and every tombstone, where the network reports them
  ([§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones));
- every merge of two issued ids into one thread ([§FS-names.1.4](FS-names.md#14-merged-threads-keep-both-ids)), which gives
  each row messages a draft on it never saw, so a draft made on either row
  before the merge is stale.

Each message counts once. Akoe's own accepted message, read back later and
correlated with its operation by the native id Akoe set, is that operation's
message and does not advance the generation again. A read-back Akoe cannot
correlate counts as a new message; at worst that costs one stale refusal, which
the person answers by typing the words again ([§FS-sending.5.5](FS-sending.md#55-there-is-no-override)). A deletion
changes what was said, so a draft made before it is stale, and the refusal names
the deletion, never the deleted words ([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)).

On a stream the thread is the whole stream ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)). Its generation is
one counter, shared by all its episodes and exchanges, and every message of the
stream advances it, including one that no reported unit holds: in a room read
with `addressed`, a room message that no exchange holds still advances the
stream's generation ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). So does an edit or deletion in an older
unit, which stays in that unit ([§FS-record.6.4](FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)).

The reply descriptor Akoe puts on a native thread, or on a stream's newest
unit, carries the generation the thread had when ephor read it; an older unit
of a stream carries no live descriptor. A draft made from that read keeps that
generation.

**Example.** The supplier's mail H offers €100, and ephor drafts "I accept €100"
at generation 1. Before posting it, the owner types `ephor reply ID "Can you
deliver by Friday?"`, and Akoe records that reply accepted: the generation
becomes 2. Nothing new arrives from the supplier. When the owner presses `p` on
the €100 draft, Akoe refuses it as stale and names "Can you deliver by Friday?"
([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)).

**Example.** In Ana's WhatsApp chat, the owner's "See you Friday" at 21:00 is
the last word of `~3`. The next morning the owner has ephor draft "Bring the
invoice, please." on `~3`, still the newest unit. At 09:05 Ana writes "Lunch
at 1?", which opens `~4` and moves the stream's generation. `p` on the draft
before ephor's next refresh is refused by Akoe as stale and names Ana's
message, unless the lookup finds an operation already admitted through `~3`'s
descriptor ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)); after it, ephor refuses the draft itself, since `~3`
no longer carries a reply target.

**Example.** In a group read with `addressed`, Bo writes at 10:02 "@owner, can
you bring the projector?", and the owner answers at 10:20 "Which one?". At
10:22 Bo natively replies to that answer, "The small one", which joins the
exchange, and ephor drafts "Yes, I'll bring it." From 10:25 the group talks
about football. Past the owner's latest answer only native addressing joins, so
no exchange holds those messages and the exchange's row does not change. They
still advance the group's generation, so `p` on the draft at 10:30, before
ephor has refreshed, is refused by Akoe as stale and names the 10:25 message;
after a refresh ephor refuses it itself, because its reply target changed.

Source: ruling V-D04, V-A08; matters V-A01, matters V-A02, matters V-A08, matters V-A09, matters V-A17; settled 2026-10-13 and 2026-12-05.

### 4.1 A message no read has observed yet

The generation counts what Akoe has observed. A mail that has reached the
server and that no read has observed yet has not moved it, so a reply drafted
before that mail arrived is admitted until a refresh, an `akoe wait` or an
`akoe thread` reads it. A program that wants the stale floor to hold against
the newest mail observes the account before it sends, as [§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)'s
example refreshes before the owner presses `p`.

Source: reading 2026-12-06; [§FS-sending.4](FS-sending.md#4-the-thread-generation), [§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused), [§FS-record.1.2](FS-record.md#12-the-read-is-the-observation).

## 5. Admission

Akoe tests each request in this order: the lookup of [§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome), a
restored account's hold, which answers anything new `unknown` ([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act)),
the lease of [§FS-sending.5.6](FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new), then [§FS-sending.5.2](FS-sending.md#52-a-blocked-thread-admits-nothing) to 5.4. The lookup comes before every refusal, a lost keeper lease
included, so a request Akoe has already admitted always gets its recorded
outcome.

Source: matters V-A12, matters V-A17; settled 2026-12-05.

### 5.1 An identical request returns the recorded outcome

A request with the same destination and generation, or the same caller key, and
the same payload as an admitted operation is that operation. Akoe sends
nothing and answers with its recorded outcome: `accepted` is success, and so is
an `unknown` a person found `sent`; an `unknown` with no finding is answered
`unknown`, naming the operation ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)). A request identical to one still
being attempted waits for that attempt's outcome and starts no other. An
identical request for a `rejected` operation, or for an `unknown` one a person
found `not-sent`, is admitted as a new operation, subject to [§FS-sending.5.6](FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new)
and [§FS-sending.5.2](FS-sending.md#52-a-blocked-thread-admits-nothing) to 5.4, because a definite failure may be tried again.

A descriptor that an older unit of a stream carried while it was the newest
still finds the operation admitted through it after a newer unit has opened,
because the descriptor names the whole stream ([§FS-sending.4](FS-sending.md#4-the-thread-generation)) and the lookup
comes before every refusal. A saved send replayed after `~4` opened is answered
with its recorded outcome; only a request that matches no operation goes on to
the lease, blocked and stale tests.

**Example.** "Thanks, confirmed." was accepted as operation 7 and the
acknowledgement was lost. The same descriptor and the same words arrive again;
Akoe answers with operation 7's acceptance and opens no SMTP session.

**Example.** In Ana's WhatsApp chat, the owner posts "Yes, Friday works" from
`~3`; it is accepted as operation 14, and the acknowledgement is lost. Ana's
next message, after the quiet period, opens `~4`. ephor replays its saved send
with `~3`'s descriptor, and Akoe answers with operation 14's acceptance and
sends nothing, though a new request with that descriptor would be refused as
stale.

Source: V-A01, V-A08; matters V-A01, matters V-A12, matters V-A17; ephor's FS-001-forge-interface (typed reply outcomes, 2026-10-08); settled 2026-10-13, amended 2026-12-05 because a send saved through an older unit's descriptor must still be found after the stream's next unit opens.

### 5.2 A blocked thread admits nothing

Any `unknown` operation on the thread that no person has resolved refuses the
request ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)), and so does an operation still being attempted.

**Example.** Operation 10 on the thread is `unknown`. A different reply,
"Sorry, wrong date", is refused and names operation 10.

Source: V-A08.

### 5.3 A stale never-sent draft is refused

A request that matches no admitted operation, and whose generation is older than
the thread's current generation, is refused. The refusal names what moved the
generation past the draft's, so the person can read what changed: a newer
message, a reply accepted or found `sent`, an edit or deletion together with
the unit it is in, or a merge with another issued id, named by that id and when
the merge was found ([§FS-sending.4](FS-sending.md#4-the-thread-generation)). A deletion is named by its author, its time and its
unit, with the deletion text of [§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones), never by the deleted words. What
moved need not be the thread's newest message.
On a stream an edit can land in an older unit, and in a room read with
`addressed` the message can be one that no exchange holds, which the row never
showed ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). Naming it is intended.

**Example.** The supplier's mail H offers €100, and ephor drafts "I accept €100"
at generation 1. A refresh fetches the supplier's new mail M, "€1,000", and the
generation becomes 2. The owner runs `ephor reply ID`; Akoe refuses with
`stale: newer message from orders@supplier.example.org: "€1,000"` and sends
nothing.

**Example.** Weeks after `~3` of Ana's WhatsApp chat closed, Ana edits "€100"
to "€1,000" in it, then writes "Lunch at 1?" in `~4`. A draft made in `~4`
before the edit and posted before ephor's next refresh reaches Akoe and is
refused with `wa-me: stale: +15550142 edited a message in ~3: "€1,000"`, not
with the lunch message. Posted after that refresh, it is refused by ephor
itself, which names the lunch message, the newer message of the draft's own
unit: today's ephor cannot name a change in another unit, and `~3`'s return to
the feed is what shows the edit ([§FS-record.6.4](FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)). Akoe's own log records `wa-me conv=23 refused=stale`, and nothing more
([§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content)).

Source: ruling V-D02, ruling V-D04, V-A14; matters V-A02, matters V-A08, matters V-A09, matters V-A17; ephor's FS-005-dispatch.13.2 (2026-12-05); amended 2026-12-05, because a stream's generation moves for any of its units, so the refusal must name what moved it rather than the newest message.

### 5.4 A used generation refuses a different payload

A request whose generation already carries an admitted operation with a
different payload is refused, naming that operation. An operation that was
`rejected`, or found `not-sent`, never took effect and does not use its
generation, so a corrected draft can be posted after a definite failure.

**Example.** Operation 12, "See you Monday", is being attempted at generation 6.
A request at generation 6 with "See you Tuesday" is refused and names operation
12.

Source: V-A08; matters V-A12, matters V-A17; settled 2026-10-13 and 2026-12-05.

### 5.5 There is no override

Akoe offers no flag and the forge request no field to send a stale draft
anyway. To send the old words, the person types them again, or drafts again.
The typed reply carries the thread's current generation and replies to the
newest message.

**Example.** After the refusal above, the owner still wants to accept €100 and
types `ephor reply ID "I accept €100"`. It is admitted at generation 2 and goes
out as a reply to M, in the same mail conversation.

Source: ruling V-D02.

### 5.6 A keeper without its lease admits nothing new

A keeper account that holds no lease ([§FS-record.3.2](FS-record.md#32-the-vouching-lease)) cannot tell whether its
generation is current, because the network may hold a message Akoe has not yet
received. It refuses every reply that matches no admitted operation, from ephor
or through `akoe send --reply-to`, with
`cannot vouch it has seen the newest messages; nothing sent`. The lookup of
[§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome) reads the durable ledger, needs no lease and runs first, so an
exact replay still gets its recorded outcome. This test runs before the blocked,
stale and used-generation tests.

**Example.** On `wa-me`, operation 7 was accepted and its acknowledgement lost,
and operation 10 is `unknown`. Then the WhatsApp link drops and `wa-me` loses
its lease. ephor's replay of operation 7 answers `accepted`, and operation 10's
exact request, asked again, answers `unknown`; neither sends anything. A new
reply, "Running late", is refused with
`wa-me: cannot vouch it has seen the newest messages; nothing sent`.

Source: matters V-A12, matters V-A17; settled 2026-12-05.

#### 5.6.1 A new chat send without the lease

A new chat send, `akoe send --to` on a keeper's account, is refused the same
way while the account holds no lease: the stream may hold a message Akoe has
not received, and the send would join it.

Source: reading 2026-12-05; [§FS-sending.5.6](FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new), [§FS-sending.7](FS-sending.md#7-new-outbound-mail-takes-a-caller-key).

### 5.7 What a refusal says

After `<account>: refused: ` from `akoe`, or before `; nothing sent` in a
refused reply's note, a refusal says why:

- `blocked: operation <n> may have been accepted`, or
  `blocked: operation <n> is being attempted` ([§FS-sending.5.2](FS-sending.md#52-a-blocked-thread-admits-nothing));
- `stale: ` and what moved: `newer message from <author>: "<words>"`, or
  `at <time>` where Akoe keeps no words;
  `<author> edited a message: "<words>"`;
  `<author> deleted a message at <time>: "<deletion text>"`;
  `operation <n> was accepted`; `operation <n> was found sent`; or
  `found to be one thread with <id> at <time>`. Where it moved another unit of
  the stream, ` in ~<n>` follows the author ([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused));
- `used generation: operation <n> holds generation <g> with other words`
  ([§FS-sending.5.4](FS-sending.md#54-a-used-generation-refuses-a-different-payload));
- `this account cannot send`, `replies are off on this account`, or
  `<project> is not among this account's senders` ([§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes));
- `record quota <bytes> bytes reached` ([§FS-record.4.3](FS-record.md#43-a-full-quota-fails-the-source));
- `the reply target names another account`, or
  `the reply target is of akoe version <v>, which this akoe does not know`;
- `cannot read the newest message's headers`, for a mail reply;
- `a chat account takes no subject`;
- `cannot render the message: <why>`.

`<words>` are a message's words with the space around them trimmed: on mail,
the whole text Akoe reads from the server for the newer message, and
`at <time>` in their place when they cannot be read there. On `akoe`'s line
their line breaks and other control characters are escaped
([§FS-interfaces.4.5](FS-interfaces.md#45-what-akoe-prints-when-it-fails), reading 2026-12-07). Where Akoe still
holds an accepted operation's words, the refusal quotes them as well,
`operation <n> was accepted: "<words>"`, as [§FS-sending.4](FS-sending.md#4-the-thread-generation)'s first example
names "Can you deliver by Friday?". Since the blocked and stale tests run
first ([§FS-sending.5](FS-sending.md#5-admission)), `used generation: …` is reached only by a store whose
generation no longer counts an operation it holds, as after a restore: a
different payload at the generation of an operation still being attempted
is refused `blocked: operation <n> is being attempted`, as [§FS-sending.5.4](FS-sending.md#54-a-used-generation-refuses-a-different-payload)'s
example is.

Source: reading 2026-12-05, 2026-12-06 and 2026-12-07; [§FS-sending.5](FS-sending.md#5-admission), [§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes), [§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content), [§FS-sending.4](FS-sending.md#4-the-thread-generation), [§FS-sending.5.4](FS-sending.md#54-a-used-generation-refuses-a-different-payload), [§FS-interfaces.4.5](FS-interfaces.md#45-what-akoe-prints-when-it-fails).

## 6. The five cases

The thread below is a supplier thread at generation 3. Cases (b), (d) and (e)
rely on ephor's change E6a, which has shipped: ephor saves each draft's original
reply target, and a pending intent for each typed reply, before calling Akoe,
and a refresh never replaces a saved target with the latest one. Akoe's rules
alone answer two byte-identical requests identically.

| Case | What happens | ephor sends | Akoe answers | Attempts |
|---|---|---|---|---|
| (a) | "Thanks, confirmed." is accepted as operation 7 (generation becomes 4); the acknowledgement to ephor is lost; the owner refreshes and presses `p` again | the saved target, generation 3, same text | operation 7's acceptance; ephor retires the draft | 1 |
| (b) | the owner types "Thanks" at 14:02, accepted as operation 8 and confirmed; after a refresh, types it again on purpose at 14:10 | the current target, generation 4, same text | admits operation 9 and sends it | 2, as intended |
| (c) | `p` admits operation 10, which ends `unknown`; the owner presses `p` again | nothing: ephor holds the saved send until a person resolves it | (asked again, it would answer operation 10's `unknown`) | 1 |
| (d) | as (a), but before the second `p` the supplier writes "See you Monday" (generation 5) and the feed refreshes | the saved target, generation 3, same text | operation 7's acceptance, found before the stale test | 1 |
| (e) | the owner types "Thanks, see you Monday", accepted as operation 11; the acknowledgement is lost; the supplier writes; the owner types the same command again | the pending intent's saved target, generation 3, same text | operation 11's acceptance | 1 |

Without the saved target, case (d) would reach Akoe with generation 5's
descriptor, which matches no operation, and the words would be sent a second
time.

Case (b) is ephor's to get right, and ephor does: a typed reply takes the
thread's descriptor from the latest refresh, and ephor refuses a typed repeat
whose descriptor still equals the one its last send confirmed, asking for a
refresh first. A repeat that reached Akoe with the generation-3 descriptor
would be answered as case (a) and sent nothing; either way the failure is to
send too little.

Source: V-A08, V-C12; matters V-A12, matters V-A17; ephor's FS-005-dispatch (typed replies, 2026-10-08); settled 2026-10-13 and 2026-12-05.

## 7. New outbound mail takes a caller key

`akoe send` takes a key from its caller, unique within the account. The key
identifies the operation, and where a definite failure was tried again under it
as a new operation ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)), the newest one: a request with a key
already in the ledger and the same payload is answered by [§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome), and
one with a different payload is refused. The payload is the recipients, the subject, the label and the body
([§FS-interfaces.4.1](FS-interfaces.md#41-akoe-send)). On mail a send opens a new conversation, and a definite failure
tried again under its key goes into that same conversation, so the id the
caller stored stays good. On a chat network
it goes into the contact's or group's stream ([§FS-names.1.1](FS-names.md#11-network-native-where-that-is-enough)): it joins the
stream's open unit or, after a close, opens the next ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)), and an
`unknown` on that stream refuses it ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)). Akoe returns the key of the
thread or unit the message joined, or the stream's id where it joins none, as
in a room read `addressed` with no exchange open, or where the send did not end
`accepted`, since then no unit is known to hold it. The caller reads replies
through that key, later units included, because `akoe thread` on a unit prints
the whole stream ([§FS-interfaces.4.2](FS-interfaces.md#42-akoe-thread)).

A send with `--reply-to <descriptor>` answers within an existing conversation
instead. It is admitted as ephor's reply is, by the descriptor's generation:
lease, blocked, stale and used-generation refusals apply to it as well as the
key's own lookup. Its recipients are the conversation's ([§FS-sending.11](FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would)).

**Example.** crop-warden runs `akoe send --account mail-sourcing --as
crop-warden --key lead-12-outreach-1 --to orders@supplier.example.org --subject
"Seed potatoes" --label suppliers --body-file F`, and the session times out:
`unknown`. crop-warden's program state runs again after a restart with the same
key and the same file; Akoe answers `unknown` and sends nothing.

Source: V-A08, V-A17; matters V-A01, matters V-A12; settled 2026-10-13, amended 2026-12-05 because a chat stream is now reported as units, so a send on a chat network joins one rather than opening a conversation; reading where matters is silent: a retried new mail keeps its key's conversation, and a chat send that did not end `accepted` returns the stream's id.

## 8. The sender allowlist guards against mistakes

Each account's configuration lists the projects allowed to send through it.
`akoe send --as <project>` is refused when the project is not listed. `--as` is
provenance, not authentication, and it places nothing ([§FS-names.3.4](FS-names.md#34-origin-does-not-place)):
anything that can run Akoe can name an allowed project. What stops an agent
from sending is confinement
([§FS-privacy.4](FS-privacy.md#4-confinement-is-a-precondition-not-a-feature)), not this list.

**Example.** `~/.config/akoe/mail-sourcing.toml` says `senders =
["crop-warden"]`. An agent in another project that runs `akoe send --as rhei`
by mistake is refused. An agent that passes `--as crop-warden` on purpose is
stopped only by confinement.

The allowlist does not apply to `akoe-forge reply`. A reply goes back through
the account the conversation came from, on the person's behalf; gating it on
ephor's project would make Akoe judge where work belongs. Whether an account
answers ephor at all is its own `replies` setting: with `replies = false`, its
threads carry no reply descriptor and a reply is refused.

**Example.** `mail-sourcing.toml` says `senders = ["crop-warden"]` and `replies
= false`. ephor's rows for `mail-sourcing` offer drafts as text to copy, and
crop-warden's `akoe send` goes on working.

Source: V-A13, V-A17, V-A22; matters V-A15; settled 2026-10-13 and 2026-12-05.

### 8.1 What an account allows when its file is silent

`replies` is true and `senders` is empty when the account's file does not say,
so a new account answers ephor and admits no `akoe send` until the person names
a project.

Source: reading 2026-12-05; [§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes).

## 9. What Akoe never does when sending

- It never makes a second attempt for an operation.
- It never attempts on a thread that has an `unknown` operation.
- It never reports success before the network's known acceptance.
- It never admits a never-sent draft older than its thread.
- It never changes an admitted operation's payload.
- It never sends again to repair something that failed after acceptance: a
  failed label is applied again, and a failed mirror into another system is
  retried there.
- It never sends because something was received: no automatic reply, reaction
  or receipt ([§FS-record.5](FS-record.md#5-receiving-has-no-side-effects)).
- It never resubmits on its own: Akoe has no retry loop.

Each of these has a test.

**Example.** crop-warden's lead 12 mail is accepted, but mirroring it into the
lead's issue fails. Lead 12 is sent, the mirror is retried, and Akoe sends no
second mail to give the mirror something to record.

Source: V-A01, V-A08, V-A16, V-A17, V-A19.

## 10. Receipts and resets

### 10.1 A reconciled receipt says the send was accepted earlier

An answer that returns an earlier recorded acceptance says that the earlier send
was accepted. It never says the message was posted or sent now, and implies no
new transmission or delivery. The forge's reply answer is `{"status":
"accepted"}` in both cases; ephor knows from its own pending intent which one
it is, and words its receipt accordingly. `akoe send` reports the acceptance it
recorded, with `"accepted_at"` the recorded time and `"attempted_now": false`,
and its line for a person reads `accepted earlier at <time>; nothing sent now`.

**Example.** A retry after a timeout prints "reply confirmed accepted" in ephor,
while a new send prints "↩ reply posted". `akoe send` rerun with an accepted
key reports the acceptance it recorded at 14:02, not a send at 14:10.

Source: V-A27, V-A15; matters V-A12, matters V-A17; ephor's FS-001-forge-interface (typed reply outcomes, 2026-10-08); settled 2026-10-13 and 2026-12-05.

### 10.2 An identity reset keeps the ledger

A deliberate reset of an account's conversation identity ([§FS-names.4.3](FS-names.md#43-an-identity-reset)) keeps
the operation ledger. Every operation and its recorded outcome survive, and are
still found by the descriptors and keys issued before the reset.

**Example.** After a reset gives the account's conversations new row names,
operation 41 and its recorded acceptance are still in the ledger. A second press
on a draft made before the reset is answered with that acceptance and sends
nothing.

Source: V-A27.

## 11. A mail reply is addressed and filed as a mail client would

A reply to a mail conversation, from ephor or `akoe send --reply-to`, goes to
the newest message's sender, read from its `Reply-To` where it has one and
otherwise from its `From`, and every other recipient of that message, less
every identity of the owner's ([§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine)), as a mail client's Reply All
does. It carries the newest message's subject, prefixed `Re: ` once, and
`In-Reply-To` and `References` that put it in the same conversation
([§FS-names.2](FS-names.md#2-threading-generic-mail)). Akoe sets `From`, `Date` and `Message-ID`.

After acceptance, Akoe files a copy into the account's Sent folder, unless the
account's server files submitted mail itself, as Gmail does. The filing is a
follow-up of the accepted operation: a failed filing is tried again, and never
by sending the message again ([§FS-sending.9](FS-sending.md#9-what-akoe-never-does-when-sending)). An `APPEND` that timed out may still
have been stored, so before filing again Akoe searches Sent for the
operation's `Message-ID`, and counts the filing done if the copy is there.

**Example.** The supplier's newest message came from orders@supplier.example.org
to the owner and to sales@supplier.example.org. "Thanks, confirmed." goes to
orders@ and cc sales@, with subject `Re: Order 12`, and a copy is appended to
the Sent folder of `mail-me`'s IMAP server. The `APPEND` times out; on its next
pass Akoe finds no copy with that `Message-ID` in Sent, appends again, and opens
no SMTP session. Had the timed-out `APPEND` been stored, the search would have
found it and nothing would be appended. A supplier's mail from
noreply@supplier.example.org with `Reply-To: sales@supplier.example.org` is
answered to sales@.

Source: V-A08, V-A16; settled 2026-10-13; decided 2026-12-06 (owner-delegated): Reply All reads `Reply-To` in place of `From`, because the settled rule says "as a mail client's Reply All does" and mail clients honour `Reply-To` (RFC 5322 3.6.2); reading where matters is silent: a retried Sent filing first looks for the copy.

### 11.1 Filing, and a reply to the owner's own message

- Every filing searches Sent for the operation's `Message-ID` before it
  appends, the first included, since a filing cannot know whether an earlier
  one was stored.
- When the newest message is the owner's own, Reply All has no sender to
  answer: the reply goes to that message's `To`, with its `Cc` as Cc, both less
  the owner's identities, as a mail client does.
- `akoe send --reply-to` is addressed and given its subject in exactly this
  way, never from its own arguments. A mail reply whose newest message's
  headers Akoe cannot read is refused
  `cannot read the newest message's headers`, unless a request identical to
  it ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)) waits to read them: that one may yet be sent, so this
  one cannot say nothing was sent. It is answered `cannot vouch: the newest
  message's headers were not read, and an identical request reads them now;
  ask again`, and nothing is admitted for it. Through `akoe-forge` it exits
  non-zero, never `refused`, so ephor keeps the send pending
  ([§FS-interfaces.3.2](FS-interfaces.md#32-reply)); `akoe send` exits 4. Asked again, it is answered with
  what the other was admitted as, or, where the other was not admitted, reads
  the headers itself (reading 2026-12-07).
- A recipient of the newest message other than its sender that no mail can
  be addressed to, such as a local-only `sales` that internal mail carries or
  `bo@supplier..example.org`, is left out of the reply, as a mail client
  leaves it, rather than refuse every reply in the thread for one
  participant's header. Only the sender's own address refuses the reply,
  `cannot render the message: the sender's address does not parse`, since
  then there is no one to answer (reading 2026-12-07). So does a sender with
  no address at all: a `(no-from)` mail ([§FS-names.4.4.1](FS-names.md#441-a-mail-with-no-address-to-report)) is no message of
  the owner's, and a reply to it is refused the same way, never sent to its
  other recipients alone (reading 2026-12-07).
- A newest message whose `Message-ID` holds a byte past 7-bit, as a sender
  on an internationalized domain may write it, is named in the reply's
  `In-Reply-To` and `References` as it was written, in UTF-8, as a message
  sent under `SMTPUTF8` may carry it (RFC 6532), so the reply is threaded at
  the recipient as [§FS-sending.11](FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would) asks. Such a reply needs `SMTPUTF8`: where
  the owner's submission server does not offer it, the reply is rejected
  before any of it is sent,
  `the SMTP server offers no SMTPUTF8 for a message id past ASCII`, nothing
  sent. An id whose bytes were not UTF-8, which Akoe reads with U+FFFD in
  their place, is not the id its sender wrote, and the reply does not name
  it. Ana writes from `ana@münchen.example.org` under
  `<1@münchen.example.org>`; the owner's reply goes out with
  `In-Reply-To: <1@münchen.example.org>`, and `k1` shows the reply read back
  from Sent, then her answer to it, which names only the reply's id
  (reading 2026-12-07). Only the newest message's own id makes a reply need
  `SMTPUTF8`: an older id past 7-bit, such as the one a thread began under,
  is named only beside a newest one past 7-bit. Where Bo answers Ana's
  question under `<b2@example.org>`, the owner's reply to him names his id
  alone and goes out through a server with or without `SMTPUTF8`
  (reading 2026-12-07).
- The newest message is the newest one the answer shows. A mail deleted from
  the server is no longer read ([§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)) and is never the one a reply
  answers, so a reply in a thread whose newest message was deleted answers the
  message before it, rather than being refused for the deleted one's headers
  (reading 2026-12-07). Where the refresh that found it missing could not
  list a folder only another source reads, where it may have moved, and its
  `Message-ID` is 8-bit or missing, which no search finds, the reply is
  refused `cannot read the newest message's headers` until a later refresh
  has listed that folder, and from then on answers the message before
  (reading 2026-12-07). So too after the cache is deleted
  ([§FS-record.2.2](FS-record.md#22-record-and-cache)), which forgets that the mail was deleted: such a reply is
  refused, nothing sent, until a refresh has finished, and from then on
  answers the message before. A deleted mail sent or received before the day
  after the source's start date, by its `Date` or by when the server received
  it, or one with no `Date`, is the exception, since no refresh lists the days
  before then, where a copy of it may still sit, as when a list releases its
  copy days after the one sent to the owner: once the cache is deleted, a
  reply whose newest message it is stays refused while it is the newest,
  rather than risk answering the message before a mail still on the server
  (decided 2026-12-06). Ana's "Still on?", sent on 2026-11-10 with no
  `Message-ID` under a source that starts on 2026-11-05, is deleted and the
  cache deleted after; the reply is refused until the next refresh, then
  answers "October plans?". Had she dated it 2026-11-04, or sent it with no
  `Date`, the reply would stay refused while "Still on?" is the newest.
- A mail moved to another folder the scope reads, as archiving it on the
  phone or `settle` moves it, is not deleted. A read that fails before it
  reaches that folder ([§FS-record.1.2](FS-record.md#12-the-read-is-the-observation)) does not change which message a reply
  answers: it still answers the newest message the last answer showed
  (reading 2026-12-07).
- A message the server holds in more than one folder, as when a list sends
  it back under the same `Message-ID` with its `From` rewritten and its
  subject tagged, is answered as the answer shows it, the owner's own copy
  first ([§FS-record.6.1](FS-record.md#61-the-owners-own-messages-from-other-clients)). Bo's mail to the owner, Cc a list, whose list
  copy is filed in Archive, is answered to Bo with the list in Cc and
  subject `Re: Order 12`, never to the list alone under
  `Re: [Growers] Order 12`; a reply after the owner's own post comes back
  from the list keeps the post's subject (reading 2026-12-07).

Source: reading 2026-12-05 and 2026-12-07; decided 2026-12-06 (owner-delegated): a deleted cache must not leave a reply refused for good where a refresh can prove the mail gone, nor make one answer the message before a mail still there; decided 2026-12-06 (owner-delegated): a refresh proves such a mail gone only where both its `Date` and its receipt fall in the days the refresh lists, because copies of one mail may reach the server days apart and only the `Date` bounds them all; [§FS-sending.11](FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would), [§FS-record.2.2](FS-record.md#22-record-and-cache), [§FS-interfaces.4.1](FS-interfaces.md#41-akoe-send), [§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated), [§FS-record.1.2](FS-record.md#12-the-read-is-the-observation), [§FS-record.6.1](FS-record.md#61-the-owners-own-messages-from-other-clients).
