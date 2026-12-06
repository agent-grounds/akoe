# FS-record: Akoe reads what a network keeps, keeps what it does not, and fails when it cannot vouch

What Akoe holds for each account, how it shows that an answer is complete, and
what receiving may never change. This is the receiving half of [§GRUND-akoe.1](../grund.md#1-what-it-removes).
Message ids and threads are [§FS-names](FS-names.md#fs-names-a-conversations-id-never-changes-a-room-names-a-venue-and-the-owner-is-one-person-across-accounts); the operation ledger is [§FS-sending.1](FS-sending.md#1-operations-and-the-ledger).

## 1. Mail is read at refresh

### 1.1 No listener and no body store

A mail account has no listener. Each `messages` call reads the account's
declared incoming, archive and Sent folders ([§FS-record.7](FS-record.md#7-declared-scope)) from the server at
that moment. The archive folder that settle moves threads into
([§FS-interfaces.3.3](FS-interfaces.md#33-settle)) is part of every read, so a settled thread stays observed
and a later reply in it arrives. Akoe keeps no copy of incoming message bodies;
what it keeps for mail is the record of [§FS-record.2.2](FS-record.md#22-record-and-cache).

**Example.** The owner's mailbox `owner@example.org` holds a supplier thread.
Between refreshes Akoe holds no connection to the server and has no file
containing the supplier's words; the next refresh reads them from the server.

A complete read is complete for the declared scope, which may begin at a start
date the person chose ([§FS-record.7](FS-record.md#7-declared-scope)). The read lists every message of each
thread the scope selects, including a selected thread's messages from before
the start date, and fetches the words only of the conversations that are not
retired. For the scope offered first ([§FS-record.7.2](FS-record.md#72-the-mail-scope-offered-at-activation)), the read also uses all of
Sent, whatever its date, to know whom the owner has written to. What one read costs on a mailbox of ten
thousand and of a hundred thousand messages is measured on synthetic mailboxes
before any real account is read, and stated here.

Source: V-A04, matters V-A04, matters V-A13; settled 2026-10-13, amended 2026-12-05 because a start date now selects whole threads and every read takes in the archive folder settle moves threads into.

#### 1.1.1 What a read costs

`tests/e2e/mail/cost.rs` measured a refresh through `akoe-forge messages`, as
ephor runs it, in a release build, on synthetic mailboxes of threads of one to
five messages with the owner's turns in Sent:

| Messages | A cold read, its mail index empty | A warm read, nothing new |
|---|---|---|
| 10,000 | 2.8 s, 560 IMAP commands | 1.6 s, 510 IMAP commands |
| 100,000 | 29.8 s, 5,510 IMAP commands | 17.7 s, 5,010 IMAP commands |

The scripted IMAP server ran in the test's own process, over loopback, so the
times bound Akoe's own side. A real server adds a round trip to each of the
read's commands: at 10 ms a round trip, the read of 100,000 messages takes
about 85 seconds cold and 68 warm, past the 60 seconds a mail block carries, so
an account on such a server sets its own `timeout_seconds`
([§FS-interfaces.2.3.1](FS-interfaces.md#231-claims-timeouts-and-rooms-where-the-printer-is-silent)). The read of 10,000 messages stays under 10 seconds either way.

A read searches the server for each id a live thread names that it has not
found, so one message must not name many. Of a message's `References`, and of
its `In-Reply-To`, Akoe keeps at most 20 ids, the first and the last 19, as a
mail client trims a long `References`. So a stranger's mail to the owner whose
`References` lists 8,000 made-up ids, which fits under a mail server's header
limit, costs each read a few searches more, not 2,000 round trips more, which
at 10 ms each add 20 seconds to every refresh and take a warm read of about
60,000 messages past the block's 60 seconds (reading 2026-12-07).

Source: reading 2026-12-06 and 2026-12-07; [§FS-record.1.1](FS-record.md#11-no-listener-and-no-body-store); measured on 2026-12-06 at 2e238d80ab.

### 1.2 The read is the observation

A complete read of the declared scopes, made without marking anything, is the
evidence that the account is observed now. If the read cannot finish, the source
fails with a diagnosis and ephor shows the last good rows as stale. A partial
read is never answered as complete.

Because the read covers the whole scope, rather than the unread flag or the
mail that arrived while Akoe was running, it also finds mail the owner read on
the phone while Akoe was down.

**Example.** The server drops the connection after the Inbox is read and before
Sent is. The source fails with `mail-me: read of Sent did not finish`. Answering
with the Inbox alone would have hidden the owner's reply in Sent and shown the
thread as waiting.

**Example.** Akoe's host is off for an hour. A supplier's mail arrives and the
owner reads it on the phone. The next refresh lists it, because the read does
not start from the server's next UID or depend on `\Seen`.

Source: V-A04, V-A05, V-C05; ephor's FS-001-forge-interface.6, rule 1.

#### 1.2.1 What a source that cannot vouch says

After the account's name ([§FS-interfaces.1.1.1](FS-interfaces.md#111-how-akoe-forge-is-named-and-how-it-fails)), a source that cannot vouch
says why:

- `cannot vouch: no network evidence for <n>s`, a lease past its maximum age
  ([§FS-record.3.7](FS-record.md#37-a-lease-has-a-maximum-age)), `<n>` being the evidence's age in whole seconds rounded
  up, so it is always past the maximum;
- `cannot vouch: the session has not caught up`, a keeper that holds no lease
  yet: its session has not committed its frontier, or has and has given no
  fresh evidence since, or a gap took its lease;
- `cannot vouch: the session ended`;
- `messages <interval> cannot be recovered`, a gap ([§FS-record.3.4](FS-record.md#34-gaps));
- `<what> did not finish`, such as `read of Sent did not finish`, or
  `login to the IMAP server did not finish` for a login the server refused;
- `cannot vouch: <what is missing>`, an account with no adapter, such as
  `cannot vouch: not paired: no secret` ([§FS-privacy.1.1](FS-privacy.md#11-expiry-the-mail-connection-and-secrets-in-the-configuration)) or
  `cannot vouch: no whatsapp adapter in this build`;
- `record quota <bytes> bytes reached` ([§FS-record.4.3](FS-record.md#43-a-full-quota-fails-the-source));
- `cannot vouch: a native thread's parent room cannot be established, and this scope does not read every room with all`
  ([§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)).

These are the diagnoses, which `akoe` and `akoe status` print as they stand;
through `akoe-forge` one that carries none of ephor's words is led by
`cannot vouch: ` ([§FS-interfaces.1.1.1](FS-interfaces.md#111-how-akoe-forge-is-named-and-how-it-fails)). So the refused login of
[§FS-loop.2.1](FS-loop.md#21-when-a-source-cannot-vouch)'s example reaches ephor as `mail-me: cannot vouch: login to the
IMAP server did not finish`, not as `read failed: authentication refused`, and
the read of [§FS-record.1.2](FS-record.md#12-the-read-is-the-observation)'s example as `mail-me: cannot vouch: read of Sent
did not finish`.

Source: reading 2026-12-05 and 2026-12-06; [§FS-record.1.2](FS-record.md#12-the-read-is-the-observation), [§FS-record.3.2](FS-record.md#32-the-vouching-lease), [§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it), [§FS-loop.2.1](FS-loop.md#21-when-a-source-cannot-vouch), [§FS-interfaces.1.1.1](FS-interfaces.md#111-how-akoe-forge-is-named-and-how-it-fails).

## 2. The per-account record

### 2.1 One store per account

Each account has exactly one transactional SQLite store, under
`~/.local/state/akoe/<account>/` ([§FS-privacy.2.1](FS-privacy.md#21-configuration-secrets-and-record)). A message and the cursor
that covers it change in one transaction, and so do an operation and its state.

**Example.** Akoe records an incoming Signal message and advances its receive
cursor past it in one transaction. A crash between the two writes leaves
neither, never a cursor past a message that is not in the record.

Source: V-A04.

### 2.2 Record and cache

The store holds two kinds of data. The **record** cannot be rebuilt from the
network and is backed up:

- the conversation ids Akoe issued, and their aliases ([§FS-names.1](FS-names.md#1-conversation-ids));
- the units Akoe issued for each stream: their ordinals, when each opened and
  closed and why, and the unit each message was recorded into
  ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). Membership was fixed against what Akoe could vouch
  for at the time, so no later read of the network can rebuild it;
- the operation ledger ([§FS-sending.1](FS-sending.md#1-operations-and-the-ledger));
- the messages a keeper received ([§FS-record.3](FS-record.md#3-keepers)), which are the only record that
  they arrived;
- each account's verified remote identity ([§FS-names.4.1](FS-names.md#41-the-account-namespace)).

The record also holds what only a person decided, because no network can say
it: each retirement, naming the retired unit and the last change that unit had
when it was retired ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)), so that a later inbound member of that unit,
or an edit or deletion of one of its inbound messages, reactivates it and traffic in another unit of the same
stream does not; and each gap a person acknowledged, with its exact interval, which stays an
exception to the account's coverage for good ([§FS-record.3.4](FS-record.md#34-gaps)).

The **cache** can be rebuilt from the network: the index of mail headers, and the
messages of the networks read from their history ([§FS-record.3.1](FS-record.md#31-what-is-kept)). Deleting
the cache changes no answer, only the cost of the next one and the size a quota
measures ([§FS-record.4.3.1](FS-record.md#431-how-a-quota-is-written-and-when-it-is-full)), except that the read
which rebuilds it also sees edits and deletions older than the network's edit
window ([§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)), and that a mail reply whose newest message is a deleted
mail no search finds is refused until a refresh has finished, and while that
mail is the newest where it was sent or received before the day after the
source's start date or carries no `Date` ([§FS-sending.11.1](FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message)).

**Example.** Mail C arrives citing only B, and Akoe issues `k1`; ephor shows
row `mail-me:k1` and a run drafts a reply on it. Later B turns up citing an
older A, and A and B join `k1`, so the draft stays on its row. Had the record
been deleted and rebuilt, the thread would come back as `mail-me:k0` with no
draft, and an `unknown` send on `k1` would be forgotten, so a second press could
send twice.

Source: V-A04, V-A21, V-C10, matters V-A01, matters V-A02, matters V-A17, matters V-C10; settled 2026-10-13, amended 2026-12-05 because a retirement now names one unit of a stream; decided 2026-12-06 (owner-delegated): the cache counts toward the quota, because a quota bounds the disk an account takes; decided 2026-12-06 (owner-delegated): a deleted cache may leave a mail reply refused while its newest message is a deleted mail no refresh can judge, because marking that mail gone could have the reply answer the message before a copy still on the server, a send nothing undoes, so the decision that a deleted cache leaves no reply refused for good holds for mail sent and received from the day after the start date.

### 2.3 Backup is a person's act

Akoe writes a consistent copy of every account's record before each change to
the store's format, and whenever a person runs `akoe backup <dir>`. A copy holds
no session: a session is a key ([§FS-privacy.2.1](FS-privacy.md#21-configuration-secrets-and-record)), and a restored account is
paired again ([§FS-names.4.1](FS-names.md#41-the-account-namespace)). Where copies go after that, and whether they
are encrypted, is the owner's choice.

A record restored with `akoe restore <dir>` may lack operations admitted after
the copy was made, so a request that matched one of them would be sent again.
A restored account therefore sends nothing until a person runs `akoe
release-restore <account>`, having checked the network for what went out since
the copy. The lookup still comes first ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)): a replay of an operation
in the restored ledger answers its recorded outcome. Anything new is held,
because Akoe cannot tell it from an operation admitted after the copy: it
answers `unknown`, through `akoe-forge` with exit 0 ([§FS-interfaces.3.2](FS-interfaces.md#32-reply)), so ephor
holds the saved send for a person rather than end it as not sent. That holds for
a descriptor naming a conversation the copy lacks too, since it may be one first
seen after the copy. Through `akoe send` a new request exits 6 with `"operation":
null`, since nothing was admitted, and `akoe operation` answers a key or number
the restored ledger lacks the same way rather than `not-found`
([§FS-interfaces.4.3](FS-interfaces.md#43-akoe-operation)). Until the person releases the account, `akoe:attention` lists
it and asks for them ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)), so something asks even after the held
sends were resolved in ephor.

**Open:** a restore also puts back the copy's counters, so a conversation id, a
unit's ordinal, a generation or an operation number issued between the copy and
the restore could be issued again for something else after the release, which
[§FS-names.1.3](FS-names.md#13-an-issued-id-never-changes) forbids for ids and ordinals, and a draft made on a conversation
first seen after the copy could then match another one. Moving each restored
account's identity epoch ([§FS-names.4.3](FS-names.md#43-an-identity-reset)) would keep reported ids new, at a
reset's cost to every draft, but not internal keys, generations or operation
numbers; how a restore avoids reissuing them is not yet settled.

**Example.** The disk holding `/var/lib/akoe` fails. The owner restores
yesterday's copy and pairs `mail-me` again. `p` on a draft is answered
`unknown`, with the note `mail-me: restored from a copy of 2026-10-12; this
reply may have gone out after the copy; check what was sent since and run akoe
release-restore mail-me`, while a replay of operation 7, accepted before the
copy was made, still answers `accepted`. ephor holds the send. The owner finds
this morning's reply already in Sent, resolves the held send in ephor as sent,
and releases the account.

Source: V-A04, V-A21, matters V-A12, matters V-C13, matters ruling V-D03; settled 2026-10-13, amended 2026-12-05 because a reply through `akoe-forge` now answers a typed outcome, and a restored ledger cannot show that a new request was never sent; reading where matters is silent: the hold is listed in `akoe:attention`, and what a restore does to issued ids is left Open.

## 3. Keepers

### 3.1 What is kept

A network that cannot supply a conversation later is kept: Akoe holds the
linked session and writes each received message to the record. WhatsApp and
Signal are kept. Where a network keeps history that Akoe can read, Akoe reads
that history rather than keeping a copy: mail ([§FS-record.1](FS-record.md#1-mail-is-read-at-refresh)), Slack, Discord
and Matrix are read at refresh, and a read that completes during the request is
the observation ([§FS-record.1.2](FS-record.md#12-the-read-is-the-observation)), with no session and no lease.

**Example.** A WhatsApp message from +1 555 0142 arrives while ephor is not
refreshing. Akoe's WhatsApp session receives it and writes it to the `wa-me`
record; the next `messages` call answers from the record, because WhatsApp
offers no history Akoe could ask for later.

**Example.** Slack's API cannot be reached during a refresh. The `slack-ag`
read does not complete, and its sources fail; the next refresh that completes
answers again with nothing missing, because Slack kept every message.

Each keeper network passes the checks of [§GRUND-akoe.3](../grund.md#3-when-it-shrinks) on its own test pair. A
network whose library fails them leaves scope alone.

**Open:** whether the Signal keeper stays when Akoe's own keeper core, its
lease, its commit before acknowledgement or its replay after a kill, fails the
checks of [§GRUND-akoe.3](../grund.md#3-when-it-shrinks) and Akoe shrinks to adapters that read history at
refresh.

Source: V-A01, V-A02, V-A04; the owner's choice of 2026-10-13 that the specs cover every network, on which a library's failure takes out only its own network; matters V-D02 (shared by both final positions: Signal's survival after a keeper shrink stays an Open); settled 2026-10-13, amended 2026-12-05 to restore the Open matters V-D02 keeps.

### 3.2 The vouching lease

A keeper source answers only while it holds a lease, granted from the real
receiving session: the network's own recent answer on that same connection, when
the connection started, how far it has caught up (its catch-up frontier), and
any known gaps. A restart starts without a lease and earns it again. A running
process is never a lease, nor is a probe on another connection or a local health
endpoint, nor the age of the newest message. Without a lease the source fails as
unable to vouch, and ephor shows its rows as stale rather than as nothing new.

**Example.** signal-cli is running and answers its local `/api/v1/check`, but its
link to Signal's servers has expired. The `signal-me` source fails as unable to
vouch, and ephor shows its rows stale.

Source: V-A05; ephor's FS-001-forge-interface.6, rule 1.

### 3.3 Per-network lease contracts

Each keeper is required to establish the lease as follows; these are
contracts Akoe must meet, not properties assumed of the libraries.

| Network | The lease is |
|---|---|
| WhatsApp | a harmless exchange on the linked socket, plus a completed sync; never setting presence to "available" |
| Signal | proven upstream receive health, plus continuity of Akoe's own subscription to the signal-cli daemon |

A network read from its history needs no lease ([§FS-record.3.1](FS-record.md#31-what-is-kept)). Were a live
session ever added for one, its lease would be stated here first: for Slack's
Socket Mode, the subscribed socket plus history reconciliation after a gap; for
Discord's gateway, `HEARTBEAT_ACK` with sequence and resume.

**Example.** signal-cli's receive loop stops reporting Signal's servers while
Akoe's process keeps running. Akoe loses the `signal-me` lease, and the source
fails until the loop reports the servers again.

Source: V-A05.

### 3.4 Gaps

A restart, reconnect or resume that reveals an interval Akoe cannot recover
makes the source fail, naming the account and the interval. "The network has
no catch-up" is not proof that nothing was missed. A gap that cannot be
backfilled stays a failure until a person acknowledges it.

**Example.** The WhatsApp keeper restarts after its linked device was offline
longer than the network queues messages for it. The source fails with
`wa-me: messages between 2026-03-01T08:00Z and 2026-03-03T09:00Z cannot be
recovered`, and ephor shows `wa-me` rows as stale.

A person acknowledges a gap with `sudo -u akoe akoe ack-gap <account> <gap>`,
having looked at the network for what the interval held. The acknowledgement
records that exact interval, for good, as an exception to what the account's
record covers: the record keeps it ([§FS-record.2.2](FS-record.md#22-record-and-cache)), and `akoe config show` lists
it from then on. It does not vouch for now. The source answers again only once
current observation is re-established, meaning the keeper holds its lease again
([§FS-record.3.2](FS-record.md#32-the-vouching-lease)); a keeper that still cannot see the network keeps failing after
the acknowledgement. The forge answer cannot say that messages may be missing,
so nothing in it marks the gap; the person's acknowledgement is the only way
past it.

While a gap is unacknowledged, Akoe's status row `akoe:attention` lists it,
naming the account, the interval and `akoe ack-gap`, and asks for the person
([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)); the source still fails. A person acknowledging a gap may
choose a period during which the row lists the interval as a receipt. The
receipt never asks for the person and leaves the row when its period ends; the
interval stays in the record and in `akoe config show` for good.

**Example.** A keeper gap on `wa-me` from 2026-12-01T08:00Z makes `messages`
fail, and `akoe:attention` asks for the owner. The owner checks the phone and
acknowledges the interval, choosing a week's receipt. Once the keeper observes
WhatsApp again, `messages` answers; the row lists the interval for that week
without asking for anyone, and the interval is listed for good in the record and
in `akoe config show`. Had the keeper still been cut off, `messages` would have
kept failing with `wa-me: cannot vouch` after the acknowledgement.

Source: V-A05, matters V-A17, matters V-C10, matters ruling V-D03; settled 2026-10-13, amended 2026-12-05 because an acknowledgement records the interval for good and vouches for nothing now, so the source answers again only once the keeper observes the account.

#### 3.4.1 How an interval is written

An interval is written `between <from> and <to>`, each time to the minute,
`2026-03-01T08:00Z`, when its seconds are zero, and otherwise in full RFC 3339,
`2026-03-01T08:00:07Z`. A fraction of a second is not zero seconds: it is
written in full too, `2026-03-01T08:00:00.5Z`, never rounded to the minute
(reading 2026-12-06).

Source: reading 2026-12-05; [§FS-record.3.4](FS-record.md#34-gaps).

### 3.5 A kill loses no received message

A message the network handed to Akoe is not lost if Akoe is killed before
recording it. Either Akoe commits it to the record before the network may
consider it delivered to Akoe, or the adapter is shown, by killing Akoe
between receipt and commit, to receive it again after the restart.

**Example.** On the test pair, Akoe is killed while a message from +1 555 0142
is in memory and not yet committed. After the restart the message is in the
record, because the network delivered it again.

Source: V-A03 (item 4), V-A24, V-A25.

### 3.6 Downtime

After downtime, mail is recovered from the server ([§FS-record.1.2](FS-record.md#12-the-read-is-the-observation)) and keepers
from the network's own queues and history. How long each network holds messages
for an offline linked device is unverified; the measured values belong in this
section.

**Example.** Akoe is down for six hours. On restart, the WhatsApp keeper
receives what the network queued for its linked device, and Signal what
signal-cli's daemon received meanwhile; anything beyond the network's window is a
gap ([§FS-record.3.4](FS-record.md#34-gaps)).

Until a network's window is measured on its test pair, the window is the longest
downtime a test has shown fully recovered on that network. Downtime longer than
that fails as a gap, even where the network may in fact have queued everything.

Source: V-A07; settled 2026-10-13.

### 3.7 A lease has a maximum age

A keeper's lease is lost when its newest network evidence is older than the
account's maximum lease age, measured on a clock that does not jump. The default
is twice the interval of the keeper's own harmless exchange with the network,
and an account may set it. Check 1 of [§GRUND-akoe.3](../grund.md#3-when-it-shrinks) asserts that a cut
connection fails the source within it.

**Example.** `wa-me` exchanges a harmless query with WhatsApp every 60 seconds,
so its maximum lease age is 120 seconds. The network is cut at 10:00:00; a
refresh at 10:01:30 still answers, and one at 10:02:01 fails with `wa-me: cannot
vouch: no network evidence for 121s`.

Source: V-A05; settled 2026-10-13.

#### 3.7.1 Where a maximum lease age is set

The maximum lease age is `max_lease_age_seconds`, set on a keeper's account,
WhatsApp or Signal. Any other account holds no lease, and refuses it. An
account that sets none takes twice the interval of a keeper's harmless
exchange, which is 60 seconds on every keeper, so 120 seconds.

Source: reading 2026-12-05 and 2026-12-06; [§FS-record.3.7](FS-record.md#37-a-lease-has-a-maximum-age), whose example's interval is taken for every keeper.

## 4. Retirement and quotas

### 4.1 Retirement is a person's act

Akoe takes a conversation out of its answers only on a person's act: a person
runs `akoe retire` on it ([§FS-interfaces.7](FS-interfaces.md#7-commands-for-a-person)), or chooses a declared scope that leaves
it out, a room set to `none` or a conversation excluded by name
([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)). A mail thread deleted from the server, or moved out of the folders the
scope reads, also leaves the answer, because mail is read from the server
([§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)). Akoe infers no retirement, from age or from the owner having had the
last word. Retirement applies to one unit: a thread, an episode or an exchange
([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). Retiring hides that unit from the source's answers and
changes nothing in the remote mailbox or chat.

Leaving Akoe's answer is also the only way a finished conversation leaves
ephor's feed. ephor retires no conversation work itself, and it keeps a reported
conversation that is not waiting in its all-items view and in `ephor feed`
indefinitely; once Akoe stops reporting the conversation, its work rows leave
the feed and the overview, and its plans stay on ephor's work board, and on the
Waiting screen only while a ticket is parked at a gate or a run is live, without
the matter ([§FS-loop.3.4](FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)). Two things that
look like an ending are not retirements. Settling a conversation at its network
([§FS-interfaces.3.3](FS-interfaces.md#33-settle)) leaves it in the source's answers; ephor's done mark, written
by `m` or by an accepted settle, only clears it from the overview's unread view.
An episode's close only fixes which messages belong to it, so the closed episode
stays in every answer until a person retires it ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)).

A retired unit comes back when it changes: when a new inbound message becomes
its member, or when an inbound edit or deletion changes one of its messages
([§FS-record.6.4](FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)). An inbound message is one none of the owner's identities wrote, and
an inbound edit or deletion is one of such a message: an edit is always its
author's, and on Slack and Discord a deletion is found only as a message
missing from the edit window, which cannot say who deleted it. A message that
arrives after an episode has closed opens the next episode. After an exchange
has sealed, a message that addresses the owner opens the next exchange, and any
other message joins no unit ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). Neither joins the closed unit, so a
retired closed unit stays retired until someone else changes one of its own
messages. Reactivation is judged per unit, not by the stream's generation,
which traffic in any unit of the stream advances.

**Example.** In a WhatsApp DM, Ana asks the owner to check a delivery date, and
the owner answers "I will check tomorrow". No task is open, and after 12 vouched
hours of quiet, episode `~3` closes. It stays reported: one `m` clears it from
the overview's unread view, it stays in the all-items view and in `ephor feed` until a
person retires it, and it stays in `akoe thread` and on the phone. On day 90 Ana
writes "So, did you check?", which opens `~4`. `~4` waits, and neither its
history nor its `answer` dossier holds "I will check tomorrow": that stays in
`~3`.

A site can offer `akoe retire` on Akoe's rows through the action menu `x` opens
on ephor's overview, as an action in ephor's site configuration rather than a built-in key. The
action is filtered to Akoe's message sources and runs with `"cwd": "root"`,
which works for a row under `me` although `me` has no checkout. It is not marked
`background`, so ephor runs it in the terminal it hands over, and it stays a
person's command at a terminal ([§FS-interfaces.7](FS-interfaces.md#7-commands-for-a-person)).

**Example.** On an old WhatsApp episode row the reader opens `x` and picks
"retire in Akoe". ephor runs `sudo -u akoe akoe retire "$EPHOR_ITEM_ID"`, the
row's key `<provider>:<id>`, in `me`'s registry root; sudo asks for the owner's
password, and the episode leaves the next answer.

Source: V-A07, matters V-A01, matters V-A02, matters V-A03, matters V-A05, matters V-A09, matters V-A10, matters V-A13, matters V-A17, matters V-C01, matters V-C02, matters V-C07, matters V-C14, matters ruling V-D01; ephor's FS-004-quick-actions.3 and FS-019-waiting.1.1 and 1.3; amended 2026-12-05: the example, because the episode cut leaves the old promise in the closed unit; reactivation, so that a changed retired offer reappears; and retirement now names one unit, and a narrowed declared scope also takes a conversation out; reading where matters is silent: an edit or deletion is inbound by the author of its message, which every adapter can observe.

### 4.2 Nothing is deleted or cut automatically

A reported conversation, a thread, an issued episode or an exchange, carries
every message Akoe holds as its member. Akoe deletes nothing automatically and
caps no unit. An exchange's members are the messages the room's chosen
`addressed` selection admits ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). ephor's answer still has no way to
say that messages were left out, so what `addressed` leaves out is stated at
activation ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)). Akoe invents no "earlier messages" placeholder, and
asks ephor for no count of omitted messages: today's ephor would ignore one,
and a count alone would not make waiting or drafting safe. Purging a retired
conversation's words is a separate, deliberate act.

**Example.** A family group with 300 messages is reported as its episodes, each
with all its members. Cut to the last 50 of its open episode, it would still
wait on "Are you coming Sunday?", but a drafted answer would read a history
that silently starts in the middle. A Slack thread with 300 messages is
reported with all 300.

An episode carries only its own messages. Nothing from the previous episode is
prepended or marked as context. Context returns only if ephor gains a supported
way to show a message as context that counts for neither placement nor waiting,
with draft handling defined: the optional ephor change matters E1
([§FS-loop.7.1](FS-loop.md#71-e1-a-message-shown-as-context)).

**Example.** On day 90 in the example of [§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act), `~4` holds only "So, did
you check?" and what follows; `~3`'s last turn is not copied in.

A person purges a retired conversation's words with `sudo -u akoe akoe purge
<account> <conversation>`. It refuses a conversation that is not retired, or
that has an `unknown` operation no person has resolved; for an episode or an
exchange, that is any such operation on its stream, where operations belong
([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)). It also refuses, naming the operation, while an accepted
operation whose words it would delete still owes a follow-up, such as the Sent
filing, which needs the message's words ([§FS-sending.11](FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would)), and while an operation whose words
it would delete is still being sent, since once accepted it owes that filing. It deletes the messages
Akoe holds for it, and keeps the conversation's ids, its aliases and its operations; each operation keeps a hash
of its payload in place of the words, so an identical request is still
recognised ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)). A purged conversation that a new inbound message, or
an edit or deletion of one of its inbound messages ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)), reactivates
starts from that change.

Source: V-A07, V-C11, matters V-A01, matters V-A02, matters V-A07, matters V-A09, matters V-A10, matters V-A17, matters V-C02; settled 2026-10-13, amended 2026-12-05 because the reported unit is now a thread, an issued episode or an exchange, each whole over its members; reading where matters is silent: purge waits for an operation's owed follow-up; reading 2026-12-06: and for an operation still being sent.

### 4.3 A full quota fails the source

An account may declare a byte quota for its record. When the quota is full, the
source fails as a whole, naming the account and the bytes, and every new send or
reply on the account is refused, nothing sent; an operation already admitted
still records its outcome. Akoe never drops messages to stay under it. While the quota is full, or past the warning level
the account declares beside it, Akoe's status row `akoe:attention` lists it and
asks for the person ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)).

**Example.** `wa-me` declares a quota of 2 GiB. When it is reached, the source
fails with `wa-me: record quota 2147483648 bytes reached`, every message
already recorded stays, and `akoe:attention` under `me` lists `wa-me`'s quota.

Source: V-A07, matters ruling V-D03; settled 2026-12-05; reading where matters is silent: a full quota refuses new operations and never an admitted operation's outcome.

#### 4.3.1 How a quota is written and when it is full

- `quota` is written in bytes, or as a whole number with `B`, `KiB`, `MiB`,
  `GiB` or `TiB`, such as `"2 GiB"`. `quota_warning` is written the same way,
  or as a percentage of the quota from 1% to 99%; it must be below the quota,
  and is declared only beside one.
- The quota is full once the record reaches it, and the warning level is passed
  once the record is past it.
- What would take the record past the quota is not recorded, and the source
  fails; what leaves it at the quota exactly is, and the quota is then full.
- A quota measures the record as the account's whole store file, its cache
  included ([§FS-record.2.2](FS-record.md#22-record-and-cache)), such as a mail account's index of headers: a
  person sets a quota to bound the disk an account takes, the index costs a
  few hundred bytes a message, and keeping it out would split the file in two.
  So what a read would add to the cache past the quota is not written either,
  and the source fails the same way. Deleting the cache also changes the size,
  and with it whether the quota is full; [§FS-record.2.2](FS-record.md#22-record-and-cache) says what else it
  changes.
- A purge deletes a retired conversation's words ([§FS-record.4.2](FS-record.md#42-nothing-is-deleted-or-cut-automatically)) and never
  the index, so it does not shrink the index. A quota set near what the index
  alone takes is not cleared by purging; it is cleared by raising the quota,
  which `akoe:attention` names beside the purge ([§FS-interfaces.8.1](FS-interfaces.md#81-the-titles-words-and-a-run-at-a-terminal)).

**Example.** `wa-me` declares `quota = "2 GiB"` and `quota_warning = "90%"`.
`akoe:attention` lists its quota once the record passes 90% of 2 GiB, and the
source fails once the record holds 2147483648 bytes.

**Example.** `mail-me` reads a mailbox of 20000 messages, whose index takes
about 6 MiB, and declares `quota = "8 MiB"`. Once the record reaches 8 MiB the
source fails. Had it declared `"4 MiB"`, its first refresh would fail once the
index had filled the 4 MiB, and the store would hold no more. A purge of a
retired thread frees what the store held of its
words and none of the index, so the owner raises the quota to `"64 MiB"` in
`mail-me.toml` and runs `sudo -u akoe akoe reload`, and the quota leaves
`akoe:attention`.

Source: reading 2026-12-05; decided 2026-12-06 (owner-delegated): the quota counts the whole store file, the mail index included, because a quota bounds the disk an account takes and keeping the index out would split the file, and so a purge, which leaves the index, is not the only remedy; decided 2026-12-06 (owner-delegated): what a read writes to the cache is held to the quota too, because a quota that bounds the disk must bound what a read writes; [§FS-record.4.3](FS-record.md#43-a-full-quota-fails-the-source).

## 5. Receiving has no side effects

Reading through Akoe leaves no trace a contact, or the owner's other clients,
can see: no read receipts, typing indicators, presence, automatic reactions, or
`\Seen` flags, and no label or flag written on reception. Each invariant holds
below the library boundary too, and each has a test. A transport-level delivery
acknowledgement that the protocol requires is kept distinct from a human read
receipt. Settle is neither reading nor reception: it is the reader's own move,
and the archive it makes is meant to show in the owner's other clients
([§FS-interfaces.3.3](FS-interfaces.md#33-settle)). Nothing received ever settles.

**Example.** A supplier's mail is read through ephor. It stays unread in the
owner's desktop client, and no read-receipt mail goes to the supplier.

Source: V-A16, V-A17, matters V-C12; settled 2026-12-05.

## 6. Own messages, edits and deletions

### 6.1 The owner's own messages from other clients

A message the owner sends from any other client is captured as the owner's: for
mail from the Sent folder (or All Mail), for WhatsApp and Signal from
own-message and device-sync events. A message is the owner's when any of the
owner's identities wrote it ([§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine)).

**Example.** The owner answers a WhatsApp chat on the phone. The next refresh
reports that reply with `mine: true`, and ephor stops showing the chat as
waiting.

Source: V-A02, V-A16, V-C05.

### 6.2 Edits are revisions, deletions are tombstones

Where a network reports an edit, Akoe records a new revision of the message;
where it reports a deletion, a tombstone. Where a network cannot report them,
Akoe says so rather than implying that nothing was edited
([§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)). An edit or a deletion advances the generation of its thread or
stream ([§FS-sending.4](FS-sending.md#4-the-thread-generation)).

The forge answer reports a revised message in place, with the words of its
newest revision and its first time, author and `mine` unchanged; its time keeps
the network's full precision. No marker such as "[edited]" is added to the
words, so a drafted answer never quotes words the author did not write. A
deleted message stays in place with the network's own deletion text where the
network gives one, and otherwise with the neutral `(message deleted)`. It never
shows the deleted words, and it carries no attachment: its files go with its
words, as a title taken from it loses them ([§FS-interfaces.3.4](FS-interfaces.md#34-titles-links-reactions-and-attachments)).

Each message also carries Akoe's own keys `revision`, a number from 1, and
`deleted`, a boolean, and a message at revision 2 or later carries `edited:
true`. `edited` and `deleted` are the fields of the optional ephor change
matters E3 ([§FS-loop.7.3](FS-loop.md#73-e3-edits-and-deletions-as-fields)), sent now so that a future ephor can read them.
Today's ephor ignores keys it does not know: such a key is safe to send and
changes nothing ephor shows or decides, so no rule of Akoe's relies on ephor
reading one. `akoe thread` shows them.

**Example.** On Signal, Ana edits "€100" to "€1,000". Akoe records revision 2
of that message, and a draft made against revision 1 is refused as stale,
naming the edit ([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)). The message reads "€1,000" at its original time, with no
"[edited]" prefix. It is reported with `"revision": 2` and `"edited": true`, and
shows in ephor exactly as it would without those keys; only its words show the
edit.

Source: V-A16, ruling V-D04, matters V-A08, matters V-A17, matters V-C03; settled 2026-10-13, amended 2026-12-05 because a deleted message now shows the network's own deletion text where it gives one, and an edited message carries `edited` for the optional ephor change E3; reading where matters is silent: a deleted message's file names are deleted words too.

### 6.3 What a network cannot report is stated

| Network | Edits | Deletions |
|---|---|---|
| mail | none: a sent mail is never edited | not reported: a mail deleted from the server is no longer read, and leaves the answer unmarked |
| WhatsApp, Signal | reported, as the session receives them | reported, as the session receives them |
| Slack, Discord | seen within the account's edit window | seen within the account's edit window |
| Matrix | reported, as the sync delivers them | reported, as redactions |

An edit window is how far back each read looks again for changes, set per
account. `akoe config show` states each account's line of this table in words.
ephor recognises a thread by its first message, so a mail conversation whose
first message is deleted from the server reaches ephor as a new thread.

**Example.** `akoe config show` reports `discord-ag: edits and deletions seen
within 7 days`. A message edited three weeks after it was sent keeps its old
words in the answer, as the owner was told.

Source: V-A16; settled 2026-10-13.

#### 6.3.1 Where an edit window is set

The edit window is `edit_window_days`, a whole number of days, set on a Slack
or Discord account. Any other account refuses it: mail is never edited, and
WhatsApp, Signal and Matrix report edits as they arrive.

Source: reading 2026-12-05; [§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated).

### 6.4 A late edit or deletion stays in its unit and brings it back

An edit or deletion of a message in a closed episode, a sealed exchange or an
old thread is recorded in that message's own unit, under its original key, and
the unit's update time becomes the time of the change. It is never copied into
the current episode. It advances the generation of its thread or stream
([§FS-sending.4](FS-sending.md#4-the-thread-generation)), so a draft made before it, in that thread or in any unit of the
stream, is refused. Akoe's refusal names the change and its unit
([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)); that is the refusal when the draft reaches Akoe before ephor has
fetched the change. Once ephor has refreshed, ephor refuses the draft itself,
before it calls Akoe ([§FS-interfaces.3.2](FS-interfaces.md#32-reply)): for a draft in another unit than the
change, its reason is that the bound reply target changed, or a newer message of
the draft's own unit, and what shows the change is the changed unit coming back
into the feed. An edit or deletion of an inbound message, one none of the
owner's identities wrote ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)), brings the unit back if a person had
retired it. Whether the unit then waits is ephor's to decide from its messages,
as for any other.

This works because units are cut from one physical stream, which keeps one
generation; it is first useful on a network that reports edits
([§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)).

**Example.** Weeks after `~3` closed, Ana edits "€100" to "€1,000" in it. `~3`
comes back into the feed with the new words although the owner had retired it,
`~4` is unchanged, and a draft prepared in `~4` before the edit is refused.
Posted before ephor's next refresh, it reaches Akoe and is refused naming the
edit in `~3`; after that refresh, ephor refuses it itself because its reply
target changed, and `~3`'s return shows the edit.

Source: matters V-A09, matters V-A17; ephor's FS-005-dispatch.13.2 and its `src/replies/binding.rs` freshness check (2026-12-05); settled 2026-12-05; matters V-A09's "the refusal names the edit" is Akoe's refusal, which a draft reaches only before ephor has refreshed; reading where matters is silent: an edit or deletion is inbound by the author of its message.

## 7. Declared scope

Which messages an account answers for is chosen when the account is activated,
from choices that each say what they leave out. No filter applies that nobody
chose, and no choice takes effect until the person confirms it. `akoe config
show` reports the chosen scope, every room seen with its attention mode, every
exclusion and the archive folder. A chosen boundary is not a claim that the
mail it leaves out was irrelevant, and ephor grows no newsletter policy. There
is no automatic age limit: every selected conversation the person has not
retired is reported ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)).

| Network | Choices |
|---|---|
| mail | the folders or labels read, among them the archive folder settle moves threads into, if the account names one; the scope offered first, or all delivered mail from the beginning ([§FS-record.7.2](FS-record.md#72-the-mail-scope-offered-at-activation)); senders excluded by name; for an account split by label ([§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key)), the label rooms a scope holds, or the threads in none ([§FS-names.3.3](FS-names.md#33-a-label-the-owner-applies-can-be-a-room)) |
| WhatsApp, Signal | direct chats, groups, or both, or a named list of either; each group's attention mode ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)); direct chats excluded by name |
| Slack, Discord | every conversation the token can see, or a named list of them; each room's attention mode; direct conversations excluded by name |
| Matrix | every room the account has joined, or a named list of them; each room's attention mode; direct rooms excluded by name |

A mail account that names no archive folder refuses settle
([§FS-interfaces.3.3](FS-interfaces.md#33-settle)).

Every network's scope may also carry a start date, which bounds what every read
of a large mailbox lists. It is a fixed calendar date the person confirms at
activation, and it never moves: a date that advanced with time would be the age
horizon [§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act) forbids. A start date selects whole units, not a suffix of
their history. A thread, mail or native, with a message on or after the date
that its scope admits is reported whole, its earlier messages included, and one
wholly before the date is not reported. A mail message counts as on or after
the date by the day its server received it, the same in every step of a read.
A stream is cut into units only from its first message on or after the date, so no episode or exchange reaches back
before it ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)). A split account declares each of its scopes under a
name ([§FS-interfaces.1.2](FS-interfaces.md#12-each-source-has-its-own-block)).

**Example.** `slack-ag`'s start date is 2026-11-05. A channel thread begun in
October that got a reply on 2026-11-10 is reported with every message, the
October ones included; a thread whose last message is from October is not
reported. In March the date is still 2026-11-05.

Source: V-A16, matters V-A03, matters V-A04, matters V-A13, matters V-A15, matters V-A17, matters V-C02; settled 2026-10-13, amended 2026-12-05 because a start date now selects whole units and never moves, and the scope names the archive folder settle needs; reading where matters is silent: a mail message is dated for the start date by its server's receipt, and an account split by label selects by label room.

### 7.1 Attention per room and exclusion by name

For each room, the person chooses whether Akoe reports everything in it, only
what addresses the owner, or nothing:

- `all` reports the room's native threads, and its stream cut into episodes
  ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes));
- `addressed` reports the room's stream as exchanges, each opened by a native
  mention, reply or quote of the owner ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)), and of its native threads
  those in which a message addresses the owner natively or one of the owner's
  identities wrote, each whole and never cut ([§FS-names.1.1](FS-names.md#11-network-native-where-that-is-enough));
- `none` reports nothing from the room.

This is a choice of what the source reports, which ephor leaves to the source
("the conversations addressed to the user"); it is not waiting policy, which
stays ephor's. The activation offers `addressed` first and shows what it would
leave out. Nothing is excluded until the person chooses, so a room with no
chosen mode is read as `all`. A change of a room's mode seals its open unit, and
the numbering continues ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)).

A direct conversation has no attention mode, but the person may exclude one by
name, such as a delivery bot's chat; on mail, where each message can start a
new thread, the exclusion names the sender's address. An exclusion stops that
conversation or sender for good, which settle cannot do ([§FS-interfaces.3.3](FS-interfaces.md#33-settle)). A
mail from an excluded address never selects a thread; a thread another message
selects is still reported whole ([§FS-record.7](FS-record.md#7-declared-scope)), the excluded sender's messages
in it included.
`akoe config show` lists every room seen with its mode, and every exclusion.

**Example.** The activation shows that with `addressed`, a family group's
unaddressed "Are you coming Sunday?" would be left out, and the person sets that
small group to `all` once. A delivery bot that writes in a WhatsApp chat every
day is excluded by name, and `akoe config show` lists both the group's mode and
the exclusion.

Source: matters V-A01, matters V-A02, matters V-A03, matters V-A07, matters V-A13, matters V-A17; ephor's FS-001-forge-interface.1; settled 2026-12-05; reading where matters is silent: an excluded mail sender selects no thread, and a thread selected otherwise stays whole.

#### 7.1.1 Where attention is chosen

A chat account chooses its rooms' attention once, in its `[attention]` table,
each room spelled as `akoe config show` lists it and set to `all`, `addressed`
or `none`, and the choice applies to every scope of the account. A room must be
one of the account's network. A mail account refuses `[attention]`: it chooses
no attention per room.

Source: reading 2026-12-05; [§FS-record.7](FS-record.md#7-declared-scope), [§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name).

### 7.2 The mail scope offered at activation

A mail account's activation offers two choices, the filtered one first, and
nothing takes effect until the person confirms one:

- from a start date, mail whose `From` is someone the owner has written to,
  plus mail To or Cc the owner that carries none of the list or bulk headers
  `List-Id`, `List-Unsubscribe` and `Precedence: bulk`;
- all delivered mail, from the beginning.

The filtered choice's start date is filled in 30 days before the activation and
shown as a real date. A thread with a message on or after that date that the
filter admits, or that one of the owner's identities sent, is selected, and
reported whole ([§FS-record.7](FS-record.md#7-declared-scope)).

A thread once selected stays selected. It is reported until a person retires
it ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)), until the person changes the account's declared scope, which
judges selection again under the new choices, or until every one of its
messages is gone from the folders the scope reads. A later change at the server
to the messages that selected it never deselects it: neither a Sent copy
deleted or moved away, which may take its recipients out of "written to", nor
the deletion of the message that was the thread's only one on or after the
start date. "Written to" is worked out at each read, to select threads not yet
selected. "Written to" means a recipient of a message the
owner was observed to send, in Sent or as an operation Akoe recorded
`accepted`, whenever it was sent: the start date selects threads, never whom
the owner has written to, so every message in Sent counts, from before the date
too, with its To, Cc and Bcc recipients. A failed or refused attempt adds no
one. Writing to a list's address brings in the mail that list sends, recognised
by the address in its `List-Post` header, since a list's mail comes `From` its
poster rather than from the list. Each choice spells out what it leaves out. For the filtered one that is a first Bcc-only invoice from
someone the owner never wrote to, list and bulk mail from strangers, and
threads with nothing on or after the date. The synthetic proof uses all
delivered mail plus Sent.

**Example.** An activation on 2026-12-05 offers "from 2026-11-05: mail from
people you have written to, plus mail to you that is not list or bulk mail",
beside "all delivered mail, from the beginning", each saying what it leaves
out. Once the person confirms the first, a newsletter carrying `List-Id` is
left out, and a thread begun in October that got a reply on 2026-11-10 is
reported with every message.

**Example.** Offered the same two choices, another owner picks "all delivered
mail, from the beginning". A supplier invoice sent through a list then appears,
and `akoe config show` reports the scope as "all delivered mail, from the
beginning".

Source: V-A16, matters V-A04 (claude-r2-15 and codex-r2-03: a list address the owner wrote to brings that list back in; codex-r2-03 and codex-r3-09: every selected unretired thread is reported thereafter, the durable-selection rule), matters V-A17; settled 2026-10-13, amended 2026-12-05 because "To or Cc without a List-Id" kept most bulk mail and dropped list mail from people the owner writes to; reading where matters is silent: a list is recognised by its `List-Post` address, and a change the person makes to the declared scope judges selection again.

### 7.3 How a scope is written, and how activation writes it

- A mail scope declares `folders`, required and not empty; `sent` and
  `archive`, neither among `folders` and each a folder of its own; `selection`,
  `filtered` or `all-delivered`, which has no default, since nothing is chosen
  for the person; `start_date`, which `filtered` requires; and
  `excluded_senders`.
- On an account split into several mail scopes, Akoe files its own mail into
  the first `sent` a scope declares, and every scope reads that folder as
  well as its own `sent`, whether it declares another or none. So the
  owner's reply stays in the row of the scope holding its thread after
  another scope's refresh, rather than vanish from it once that refresh has
  read it (reading 2026-12-07).
- A chat scope declares `selection`, `direct`, `rooms`, `both` or `named`, with
  `direct` and `rooms` lists for `named`, and `excluded` for the direct chats
  it leaves out.
- An account file with no `[[scope]]` is declared but not activated: it reads
  nothing, and `akoe config sources` prints no block for it. `akoe pair` writes
  the scope the person confirmed into the account's file, keeping an existing
  scope's provider, since a provider name is permanent ([§FS-interfaces.1.2](FS-interfaces.md#12-each-source-has-its-own-block)). It
  rewrites the whole file in a fixed layout, so comments in it are lost.
- The all-delivered choice says it leaves out nothing delivered to the folders
  it reads.
- A stream's message is dated for the start date by the UTC day of its sent
  time. One dated before it, delivered late, joins no unit, and an owner's
  answer never brings it in.

Source: reading 2026-12-05 and 2026-12-07; [§FS-record.7](FS-record.md#7-declared-scope), [§FS-record.7.2](FS-record.md#72-the-mail-scope-offered-at-activation), [§FS-interfaces.1.2](FS-interfaces.md#12-each-source-has-its-own-block), [§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes).
