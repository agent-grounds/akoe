# AR-overview: one daemon, running as Akoe's own user, owns every account; thin clients carry requests to it

How Akoe is put together. One long-running daemon, `akoed`, holds every
session, store and ledger as Akoe's own Unix user ([§FS-privacy.2.2](../functional-spec/FS-privacy.md#22-akoes-own-unix-user)). ephor and
programs, which run as the owner, reach it through two thin clients that hold
nothing: `akoe-forge` for ephor's sources ([§FS-interfaces.1](../functional-spec/FS-interfaces.md#1-one-executable-for-ephor)), and `akoe` for
programs and people ([§FS-interfaces.4](../functional-spec/FS-interfaces.md#4-the-command-line-for-programs), [§FS-interfaces.7](../functional-spec/FS-interfaces.md#7-commands-for-a-person)) and for Akoe's own
status row in ephor's feed ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)). The decision and its
alternatives are [§DA-local-daemon](../decisions/architectural/DA-local-daemon.md#da-local-daemon-the-owners-processes-reach-akoe-through-a-daemon-and-unix-sockets-not-through-sudo).

## 1. The parts

```text
 owner's uid                         │  akoe's uid
                                     │
 ephor ──argv/stdin──▶ akoe-forge ───┼──▶ /run/akoe/read.sock ─┐
 ephor (custom-status) ▶ akoe ───────┼──▶ /run/akoe/read.sock ─┤
                                     │                         │
 programs ───────────▶ akoe ─────────┼──▶ /run/akoe/send.sock ─┼──▶ akoed ──▶ account actors ──▶ adapters ──▶ networks
                                     │                         │                 │
 person (sudo -u akoe) ▶ akoe ───────┼──▶ /run/akoe/admin.sock ┘                 └──▶ one SQLite store per account
```

| Part | Runs as | Holds | Lives |
|---|---|---|---|
| `akoed` | `akoe` | sessions, credentials, stores, configuration | a system service, always |
| `akoe-forge` | ephor's uid | nothing | one call |
| `akoe` | the caller's uid | nothing | one call |
| `signal-cli` | `akoe` | one Signal account's linked device | a child of `akoed`, one per Signal account |

The clients never open a store, read a credential or speak to a network. Every
fact they print comes from `akoed` over a socket ([§AR-rpc](AR-rpc.md#ar-rpc-clients-speak-one-json-request-per-connection-over-three-sockets-whose-paths-are-the-permissions)).

ephor reaches Akoe one other way. Akoe's own troubles reach the feed as one
status row, `akoe:attention`, under `me` ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)): a `custom-status`
source bound under `me` runs `akoe attention`, as the owner like every command
ephor runs, and the client asks `akoed` for `attention` over `read.sock`. The
answer is that one matter, or none while nothing is listed.

**Example.** ephor's refresh runs `/usr/bin/akoe-forge messages` as the owner.
`akoe-forge` reads ephor's request on stdin, sends `messages` for account
`mail-me` over `read.sock`, and prints `akoed`'s answer. It never sees the
IMAP password, which only `akoed` can read. The same refresh runs `akoe
attention` in `me`'s root; while operation 10 on `mail-me` is `unknown`, the
answer lists it, and the `akoe:attention` row asks for the person.

## 2. Users, groups and sockets

`akoed` runs as the system user `akoe`, whose home is `/var/lib/akoe`; that
home is the `~` of [§FS-privacy.2.1](../functional-spec/FS-privacy.md#21-configuration-secrets-and-record). Its sockets live in `/run/akoe/`, which
systemd creates for it:

| Socket | Mode and group | Carries |
|---|---|---|
| `read.sock` | `0660 akoe-read` | `messages`, `thread`, `operation`, `wait`, `status`, `attention`, `config show`, `config sources` |
| `send.sock` | `0660 akoe-send` | `reply`, `send`, `settle` |
| `admin.sock` | `0600 akoe` | the person's commands: `pair`, `retire`, `purge`, `resolve`, `ack-gap`, `reset-identity`, `backup`, `restore`, `release-restore`, `reload` |

The owner is in `akoe-read` and `akoe-send`. A confined worker's sandbox
denies `/run/akoe` ([§FS-privacy.4.2](../functional-spec/FS-privacy.md#42-what-confinement-means)); the split lets a deployment grant reading
without sending. `settle` is on `send.sock` because, like a send, it acts at
the network ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)). A person's command runs as `akoe` through
`sudo -u akoe`, at a terminal and behind the owner's password, which is what
makes it a person's act ([§FS-privacy.1](../functional-spec/FS-privacy.md#1-pairing-is-a-persons-act), [§FS-record.4.1](../functional-spec/FS-record.md#41-retirement-is-a-persons-act)). A site that offers
retirement on ephor's `x` menu writes the action the same way, `sudo -u akoe
akoe retire "$EPHOR_ITEM_ID"`: ephor runs it in the foreground, and `sudo` asks
for the password at the owner's terminal.

`akoed` reads each connection's peer credentials (`SO_PEERCRED`) and records the
caller's uid on every operation it admits. The uid is evidence for a person
reading the ledger, never an authorization: the socket's permissions are the
authorization.

**Example.** An agent in a sandbox that hides `/run/akoe` runs `akoe send …`;
the client cannot connect and exits 69 with `akoe: /run/akoe/send.sock: no such
file or directory`. The owner at a terminal runs `akoe retire mail-me:k1` and is
told to run it as `sudo -u akoe akoe retire mail-me:k1`; a menu action that left
out `sudo -u akoe` would be refused the same way.

### 2.1 How the sockets and the service are installed

- `akoed` gives each socket its mode as it opens it, and its group where
  `/etc/group` names that group: it is a member of `akoe-read` and `akoe-send`,
  which lets it. Where the host has no such group, as on a test's host, the
  socket keeps `akoed`'s own group, and nothing fails.
- Each socket is bound under a hidden name, given its mode and group, and
  only then renamed into place, so no client meets it with looser permissions
  and a path that appears while `akoed` runs means it answers there (reading
  2026-12-06). Only a graceful stop removes the sockets: an `akoed` that was
  killed or crashed leaves them, and the next one replaces each as it binds
  it, last ([§AR-overview.5](AR-overview.md#5-startup-and-recovery)), so until then a path can be there with nothing
  answering on it (reading 2026-12-07). A script that starts `akoed` in the
  background therefore waits for a client call to succeed, not for the path,
  as `README.md`'s Run block asks `akoe status` until it answers
  ([§AR-testing.9.4](AR-testing.md#94-the-readmes-run-block-runs-as-written)).
- tmpfiles.d cannot create a socket, so it makes `/run/akoe` `0755 akoe:akoe`
  and Akoe's home `0700`; the sockets' own modes and groups are what decide.
  sysusers.d makes the user `akoe`, the two groups, and `akoe` a member of
  both. The owner is put in the groups by hand, with `usermod`.
- The unit runs `akoed` with `UMask=0077`, `NoNewPrivileges=yes` and
  `ProtectSystem=full`. It leaves out `PrivateTmp` and `ProtectSystem=strict`,
  because `akoe backup <dir>` has `akoed` write to a directory the person
  names.

Source: reading 2026-12-06 and 2026-12-07; [§AR-overview.2](AR-overview.md#2-users-groups-and-sockets), [§FS-loop.1.1](../functional-spec/FS-loop.md#11-installing-akoe), [§FS-privacy.2.2](../functional-spec/FS-privacy.md#22-akoes-own-unix-user), [§FS-record.2.3](../functional-spec/FS-record.md#23-backup-is-a-persons-act).

## 3. Account actors

Each configured account is one actor inside `akoed`: a task that owns the
account's store connection, its adapter and, for a keeper, its lease
([§AR-networks.3](AR-networks.md#3-the-lease)). Every read and write of that account goes through the
actor's inbox, so one account's store has exactly one writer and admission
([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)) needs no lock beyond the actor itself. Accounts share nothing
but the process: one account's adapter failing, or its store filling its quota,
leaves the other actors answering ([§FS-interfaces.2.1](../functional-spec/FS-interfaces.md#21-one-source-per-account)).

A source ([§FS-interfaces.2](../functional-spec/FS-interfaces.md#2-sources)) is one account, or one named scope of a split account.
A request names the account and the scope; `akoed` routes it to the account's
actor, which answers for that scope.

**Example.** `wa-me-direct` and `wa-me-rooms` both route to the `wa-me` actor.
When the WhatsApp socket drops, the actor loses its lease and both sources fail;
the `mail-me` actor goes on answering.

## 4. What one request does

### 4.1 `messages`

1. `akoe-forge` sends `messages {source}` on `read.sock`.
2. The account's actor establishes that it can vouch: for a reader, by a read
   of the network that completes now ([§AR-networks.4](AR-networks.md#4-mail), [§AR-networks.5](AR-networks.md#5-slack-discord-and-matrix)); for a
   keeper, by its current lease and the absence of an unacknowledged gap.
3. The actor writes what the read observed (issued ids, aliases, generations,
   revisions, the owner's messages, the unit each new message joins) in one
   transaction, then builds the answer from the store and, for mail, from the
   bodies just read, which are never written down ([§FS-record.1.1](../functional-spec/FS-record.md#11-no-listener-and-no-body-store)).
4. `akoe-forge` prints the answer in ephor's shape ([§AR-forge.2](AR-forge.md#2-messages)).

If step 2 fails, the actor answers an error naming the account and the cause,
and `akoe-forge` exits non-zero with it ([§FS-record.1.2](../functional-spec/FS-record.md#12-the-read-is-the-observation)).

Each new message of a stream is given its unit, an episode or an exchange, in
the transaction that records it; a message that a room read `addressed` leaves
out is given none, until a later answer of the owner's in the open exchange
brings it in; a message recorded before that exchange opened never joins it. A membership, once given, is never revised ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes),
[§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). A keeper records its events as they arrive, between requests,
so its `commit` ([§AR-networks.2](AR-networks.md#2-the-adapter-traits)) gives the unit in that transaction too. The
actor judges whether a unit has closed only as far as the account vouches: up
to a keeper's committed `Frontier` while it holds its lease, or up to a
reader's completed read. When the close rule holds there, the actor closes the
unit, and the next message that needs a unit opens the next one: any message of
the stream for an episode, and in a room read `addressed` only one that
addresses the owner natively ([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). The close rule lives in
`akoe-units` ([§AR-crates.1](AR-crates.md#1-the-crates)), which is given the records, the time, that frontier
and the scope's start date. A stream message dated before the start date is
given no unit, so a stream's `~1` opens on its first message on or after the
date ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope)); such a message is still recorded and still advances the
generation, like room traffic an exchange leaves out. On Slack and Discord a
channel message that is a native thread's root, or a thread reply the network
also shows in the channel, is given no unit of the channel's stream: it is a
member of its thread's unit alone ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes), [§AR-networks.5](AR-networks.md#5-slack-discord-and-matrix)).

**Example.** The owner's last word to Ana in
`wa-me-direct:15550142@s.whatsapp.net~3` is at 20:00, and `akoed` is down
from 21:00 to 10:00. On restart the keeper catches up and commits Ana's queued
23:00 message before it holds a lease, so nothing can close `~3`, and the
message joins it; `~3` waits on her. Judged by the wall
clock at 10:00, fourteen quiet hours would have closed `~3` and opened `~4` on
a subject that had not changed.

### 4.2 `reply` and `send`

1. The client sends the request on `send.sock`.
2. The actor admits it, or refuses it, in one transaction ([§AR-ledger.2](AR-ledger.md#2-admission-is-one-transaction-in-the-accounts-actor)).
3. The actor marks the operation `attempting`, commits, and hands the frozen
   bytes to the adapter for one attempt ([§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol)).
4. The adapter returns `accepted`, `rejected` or `unknown`; the actor records it,
   with the generation it advances, in one transaction.
5. The client prints the outcome.

The attempt belongs to `akoed`, not to the client. ephor killing a slow
`akoe-forge` at its timeout ends the client only; the attempt finishes and its
outcome is recorded, and ephor's replay later reads it ([§FS-sending.5.1](../functional-spec/FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)).

**Example.** An SMTP submission takes 40 seconds and ephor's timeout is 30.
ephor kills `akoe-forge`; `akoed` records operation 7 `accepted` at second 40.
The owner presses `p` again; ephor replays the saved request, and the actor
answers operation 7's acceptance without opening a session.

### 4.3 `settle`

1. `akoe-forge` sends `settle` with the account, the scope and the unit's id
   on `send.sock` ([§AR-rpc.2.3](AR-rpc.md#23-settle-acts-at-the-network-and-is-not-an-operation)).
2. The actor checks that the account can settle: an ordinary IMAP account whose
   scope reads an archive folder can, and a Gmail account only once a Gmail
   test account has proven the move. Any other account refuses with a diagnosis
   naming why: a stream, a network with no archive per thread, mail with no
   archive folder in scope, or an IMAP server that does not offer `MOVE`
   ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)).
3. The mail adapter moves the thread into the account's archive folder, one its
   declared scope reads ([§FS-record.7](../functional-spec/FS-record.md#7-declared-scope)), on a connection of its own, as it makes a
   follow-up ([§AR-networks.4](AR-networks.md#4-mail)).
4. The actor answers done once the server has taken the move, or the refusal,
   or `failed` when the move did not finish; `akoe-forge` prints `{}` for the
   first and exits non-zero with the others ([§AR-forge.6](AR-forge.md#6-settle)).

Settle sends no message, so it is no operation: the actor writes nothing to the
ledger, advances no generation and closes no unit, and nothing Akoe reports
changes. A thread already in the archive folder is answered done, so a settle
that failed or timed out is simply asked again. Because the archive folder
stays in scope, a later reply still reaches the next read and brings the row
back.

**Example.** The reader presses `s` on `mail-me`'s supplier thread `k1`. The
mail adapter moves its two messages to `Archive`, and `akoe-forge` prints `{}`;
the next refresh still reports `k1`, read from `Archive`, and ephor's done mark
is what clears the row. On `wa-me`, `s` on the chat with a delivery bot exits
non-zero with `wa-me: refused: settle: a chat is never archived`.

## 5. Startup and recovery

On start, `akoed` loads the configuration, opens each account's store, and runs
the ledger's recovery before it accepts any request: an operation still marked
`attempting` becomes `unknown`, and one still `admitted` becomes `rejected` with
"not attempted: Akoe stopped before the attempt" ([§AR-ledger.4](AR-ledger.md#4-recovery-after-a-crash)). Each
keeper then starts without a lease and earns one ([§FS-record.3.2](../functional-spec/FS-record.md#32-the-vouching-lease)). Sockets
open last, so no client is answered from a state recovery has not settled.

`akoed` never resubmits anything on start or at any other time
([§FS-sending.9](../functional-spec/FS-sending.md#9-what-akoe-never-does-when-sending)). An adapter that loses its connection reconnects with a backoff;
that is a receiving session reconnecting, never an operation retried.

**Example.** The host loses power while operation 12 is mid-submission. On
boot, recovery records operation 12 `unknown`, the WhatsApp actor starts without
a lease, and `wa-me` fails as unable to vouch until its first completed sync.

### 5.1 What a start does where this is silent

- Before it reads the configuration or opens any store, a start takes an
  exclusive lock on `akoed.lock` in the home, held until `akoed` exits
  (reading 2026-12-06). One that finds it held exits 71 with `akoed: <path>:
  another akoed is running on this home`, having opened, migrated and
  recovered nothing: one account's store has exactly one writer
  ([§AR-overview.3](AR-overview.md#3-account-actors)), and recovery settles a daemon that stopped, never the
  in-flight operations of one that runs. The lock is the kernel's, so a daemon
  that died, even by `SIGKILL`, leaves it free.
- A store that cannot be opened or recovered stops the whole start: `akoed`
  exits 71 with `akoed: <account>: the store at <path> cannot be used: <why>`,
  and no account starts. `reload` and `restore` open an account the same way,
  and answer one that does not open as a defect naming it. Such an account
  stays in the configuration as not open, with no actor, until a later
  `reload`, which starts it again, opens it (reading 2026-12-06): a request
  for it is answered `unavailable`, `cannot vouch: the store at <path> cannot
  be used: <why>; akoe reload opens it again`, never `no such account`, and
  never a refusal, since with no ledger to look in it can refuse nothing
  ([§AR-rpc.3](AR-rpc.md#3-error-codes), reading 2026-12-07);
  `status` says it does not vouch and why; `config-show` answers what its file
  declares; `attention` lists it, since its own items cannot be read; and
  `backup` refuses, writing nothing, rather than leave it out of the copy.
- A restart by `reload` or `restore` waits for the account's actor at most 60
  seconds (reading 2026-12-06). An actor still held after that, as by an
  attempt that has not ended, is put back running with the configuration
  entry it was started with, so the next `reload` finds its file changed
  again, and a restore puts no copy under its open store. Until the
  configuration is put back in place, an account taken out is answered
  `unavailable`, restarting (reading 2026-12-07); `akoed`'s stop takes every
  account out the same way, so a request taken in before the sockets closed
  is answered so too, never as though the account were not configured
  (reading 2026-12-07); and `backup` takes the
  same lock as `reload` and `restore`, so it never copies while an account is
  out. Nothing puts an account back once the stop has begun, so no store is
  opened, and no recovery run, under an actor still running (reading
  2026-12-07): a `reload`, `restore`, `backup` or pairing that reaches its
  turn after the stop took the accounts out changes and copies nothing, and
  is answered `unavailable`, `akoed is stopping; nothing changed`; one already
  under way finishes with the stores whose actors it stopped itself, puts no
  actor in place, and is answered `unavailable`, naming what its next start
  takes up; and each actor it opened is told of the stop like every other
  ([§AR-ledger.3.1](AR-ledger.md#31-what-the-attempt-records-where-the-protocol-is-silent)). Every view that lists the accounts still lists it (reading
  2026-12-07): `status` says it does not vouch, `the account is restarting;
  ask again`; `config-show` answers what its file declares; and `attention`
  fails `unavailable`, naming it, since its items cannot be read and a list
  without them would end the row ([§AR-rpc.2.4](AR-rpc.md#24-attention-lists-what-akoes-status-row-shows)). Nothing
  holds an account's actor while it waits on a person or on another account:
  `pair` reaches the account by name for each visit, and takes it again under
  that lock once the person confirms, and is answered `akoed is stopping;
  nothing changed` at either visit once the stop has begun (reading
  2026-12-07); a follow-up pass holds its account only for its visits, never
  while a follow-up waits on the network, and the timer passes over each
  account on its own ([§AR-ledger.3.1](AR-ledger.md#31-what-the-attempt-records-where-the-protocol-is-silent)); and `status`, `attention`, `config-show`,
  `config-sources` and `reload`'s word to each account it keeps reach each
  account by name at its own visit (reading 2026-12-07), so a view waiting
  behind one account's read never keeps another from its restart.
- An account with no adapter, such as a mail account whose secret is missing,
  starts all the same, and its sources fail naming why ([§FS-privacy.1.1](../functional-spec/FS-privacy.md#11-expiry-the-mail-connection-and-secrets-in-the-configuration)).
- A keeper's session that ends reconnects after 100 ms, doubled after each
  session that did not catch up, up to 2 s, and back to 100 ms after one that
  did. An idle session looks every 500 ms whether its actor still runs, and
  stops once the actor is gone, as after `reload` or `restore`.

Source: reading 2026-12-06 and 2026-12-07; [§AR-rpc.3](AR-rpc.md#3-error-codes), [§AR-overview.5](AR-overview.md#5-startup-and-recovery), [§AR-overview.3](AR-overview.md#3-account-actors), [§AR-networks.3](AR-networks.md#3-the-lease).

## 6. Logs carry no content

`akoed` logs to the journal. A log line names an account, a source, an internal
conversation key (an integer), an operation number, a count, a duration or an
outcome. It never carries a message's words, a subject, an address, a number, a
network id, a pairing code or a token ([§FS-privacy.2.3](../functional-spec/FS-privacy.md#23-logs-carry-no-content)). A diagnosis returned to
the caller may quote content, because the caller could read it anyway; it is
not written to the log.

**Example.** A stale refusal prints `mail-me: stale: newer message from
orders@supplier.example.org: "€1,000"` to the caller, and the journal records
`mail-me conv=17 op=- refused=stale`.

### 6.1 What a line names beside the list

- A request's line also names the protocol method, `method=status`, beside its
  outcome: the method is a word of Akoe's protocol, not content.
- No level carries content, `AKOE_LOG=trace` included, so a library's own
  lines never reach the journal at any level: only Akoe's own lines are
  written ([§FS-privacy.2.3.2](../functional-spec/FS-privacy.md#232-every-level-of-the-log)).

Source: reading 2026-12-06; [§AR-overview.6](AR-overview.md#6-logs-carry-no-content), [§FS-privacy.2.3](../functional-spec/FS-privacy.md#23-logs-carry-no-content).
