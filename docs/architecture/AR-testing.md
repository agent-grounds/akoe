# AR-testing: every spec example is a test, the networks are faked where they can be and proven by hand where they cannot

What proves Akoe, and the shared harness every implementer builds on, so that
no two of them invent their own. A change is done when the functional-spec
points it touches are each cited by a passing test, and `grund check` and the
gates below pass.

## 1. The layers

| Layer | Where | Cites | Runs |
|---|---|---|---|
| unit | each crate's `src` and `tests` | the AR point it realizes | every push |
| integration | `tests/integration/` | AR | every push |
| end-to-end | `tests/e2e/` | FS, never AR | every push, with the fakes |
| network | `tests/network/` | FS | nightly, against test servers and test accounts |
| keeper proof | `tests/keeper-proof/` | [§GRUND-akoe.3](../grund.md#3-when-it-shrinks) | by hand, before a release and after a library bump |
| addressed-room proof | `tests/room-proof/` | [§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange) | by hand, before a release and after a WhatsApp library bump; three test numbers ([§AR-testing.10](AR-testing.md#10-the-addressed-room-proof)) |

The workspace's root package `akoe-acceptance` owns the `tests/` targets.
`tests/keeper-proof/` and `tests/room-proof/` land with the keepers they prove
([§AR-crates.2](AR-crates.md#2-what-lands-first)), so the first slice, mail, has neither. Nothing in `tests/`
holds a real name, address, number, message or session
([§FS-privacy.3](../functional-spec/FS-privacy.md#3-the-repository-holds-nothing-personal)).

## 2. Unit tests hold the rules

`akoe-ledger` takes the store and the adapter through traits, so admission,
the attempt protocol, recovery and the generation are tested with in-memory
fakes. Every row of [§FS-sending.6](../functional-spec/FS-sending.md#6-the-five-cases) and every bullet of [§FS-sending.9](../functional-spec/FS-sending.md#9-what-akoe-never-does-when-sending) has a
unit test here, and again end to end. So does the lookup that comes before any
refusal: with the lease lost, an admitted request still finds its recorded
outcome, and only a new one is refused ([§FS-sending.5.6](../functional-spec/FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new)).

**Example.** A unit test admits "Thanks, confirmed." at generation 3, has the
fake adapter answer `accepted`, then submits the same request at generation 3
after the conversation reached 5, and asserts the fake adapter saw one
`attempt`.

**Example.** Operation 7 is `accepted`, operation 10 is `unknown`, and the fake
keeper's lease is lost. A replay of 7 is answered `accepted`, a replay of 10
`unknown`, and a new request is refused as unable to vouch. The fake adapter
sees no `attempt`.

The cutter, `akoe-units` ([§AR-crates.1](AR-crates.md#1-the-crates)), keeps no clock, so it is tested with a
fake clock over normalized records: each message's author and time, the ids it
natively mentions, replies to or quotes, and how far the account vouches. Its
fixtures land with the cutter, before any live proof. For episodes
([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes)) they cover:

- an owner message, and an owner reaction on the last message, each permitting
  a close, and an open native task preventing one;
- quiet counted only up to the vouched frontier, so a message delivered late
  after downtime joins the open episode;
- membership never revised, and numbering continuing from the last unit;
- a closed unit still reported, and only the newest unit carrying a reply
  descriptor;
- left-out traffic advancing the generation.

`akoe-ledger` holds the rest of the cut: a saved descriptor of an older unit is
answered by the lookup first, and an `unknown` sent from `~3` blocks a reply
from `~4` ([§FS-sending.3](../functional-spec/FS-sending.md#3-unknown-blocks-the-thread)).

For exchanges in a room read `addressed` ([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)), the fixtures cover:

- the trace of that point's example: Bo's mention, Cy's message before the
  owner's answer, the owner's answer, the football after it, and the seal;
- members never removed, and past the owner's latest answer only native
  addressing joining;
- a second answer of the owner's bringing in the room messages recorded since
  the first answer in that exchange;
- room traffic between one exchange's seal and the next exchange's opening
  never joining the next exchange, even after the owner answers in it;
- one open exchange per room;
- the seal on quiet within the exchange while the room keeps talking;
- an exchange answered only by the owner's late reaction, which seals a quiet
  period after the reaction, not after its last member;
- the seal on a change of attention mode between `all` and `addressed`, with
  numbering continued and the pending exchange still reported, and a change to
  `none` taking the room's units out of the answer;
- every case that must select nothing: a mention of another member, a reply to
  a non-owner's message, and two non-owner authors interleaving;
- left-out traffic advancing the generation.

These fixtures prove what the cutter selects from the target ids it is given.
They do not prove that a live adapter supplies those ids; that is
[§AR-testing.10](AR-testing.md#10-the-addressed-room-proof)'s job.

**Example.** The owner answers Ana at 21:00. A fixture hands the cutter Ana's
next message at 08:59 the next morning and asserts it joins `~3`; at 09:01 it
opens `~4`. A second fixture stops the vouched frontier at 22:00 and delivers
Ana's 10:30 message at 11:00, when the keeper catches up, and asserts it joins
`~3`, not `~4`, because Akoe never vouched for the quiet past 22:00.

## 3. Adapter conformance

`akoe-net` ships a conformance kit: one suite of tests, parameterized by an
adapter and a scripted peer, that every adapter crate runs. It asserts:

- an `attempt` is one submission, under every scripted fault;
- the classification of [§AR-networks.2](AR-networks.md#2-the-adapter-traits) at each point of the exchange;
- nothing a contact or another client could see is sent on reception
  ([§FS-record.5](../functional-spec/FS-record.md#5-receiving-has-no-side-effects));
- `commit` precedes the network's acknowledgement;
- a lease is never granted from anything but the receiving session;
- a native mention of a member other than the owner is decoded as that
  member's id, and, handed to the cutter, selects nothing
  ([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange));
- an edit keeps the message's first time and carries no marker in its words, a
  deletion carries none of the deleted words, and every time keeps the
  network's full precision ([§FS-record.6.2](../functional-spec/FS-record.md#62-edits-are-revisions-deletions-are-tombstones));
- rooms ([§FS-names.3.1](../functional-spec/FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it), [§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)): one venue observed by two accounts
  gives byte-identical room strings, a Slack channel shared between two
  workspaces and read from an account in each included; a native thread reports its parent's room,
  so a Discord thread under channel 42 of guild 7 is in `discord:7/42`; a thread
  whose parent the peer withholds is reported, with no room string and
  `"reasons": []`, only from a scope that reads every room with `all`, fails the
  source in any other scope, and is listed as an unsupported mapping either way;
  a group DM has a room, and a one-to-one DM and a thread in one have none;
- `settle` ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)): the mail adapter selects the folder and moves
  the thread to the archive folder on a connection of its own, with no `STORE`;
  a repeat answers `{}`; the next observe reports the thread under the same id
  and generation, and a reply delivered after the move still arrives in it. An
  account with no archive folder in scope refuses, and so do the WhatsApp,
  Signal, Slack, Discord and Matrix adapters.

The scripted peers are:

| Network | Peer for unit and conformance tests | Peer for the network layer |
|---|---|---|
| Mail | `akoe-testkit`'s scripted IMAP and SMTP servers, which log every command | a GreenMail container |
| Matrix | recorded `/sync` and `/messages` exchanges | a local homeserver container |
| Slack, Discord | a scripted WebSocket and HTTP peer from the platforms' published schemas | a test workspace and a test guild |
| WhatsApp, Signal | a fake of the library's client trait | the keeper proof's test pairs, and for WhatsApp a third test number for the addressed-room proof ([§AR-testing.10](AR-testing.md#10-the-addressed-room-proof)) |

GreenMail and the synthetic IMAP account prove ordinary IMAP only. Gmail's own
behavior, its thread id, its labels and its archive, waits for a Gmail test
account. On the network layer, `s` on a GreenMail thread moves it to Archive
and a later reply still arrives in it; `akoe send --label suppliers` puts its
thread, and the supplier's later reply in it, in
`mail:<address>/label/suppliers` with no label act at the server
([§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)); and a thread opened in the test guild is
reported in its parent channel's room. The example of [§FS-record.7](../functional-spec/FS-record.md#7-declared-scope) is played
in the test workspace: with the start date after a channel thread's root, a
reply after the date brings the thread in whole, its root and earlier replies
included ([§AR-networks.5](AR-networks.md#5-slack-discord-and-matrix)).

**Example.** The scripted IMAP server logs `EXAMINE INBOX`, `UID SEARCH SINCE
1-Oct-2026` and `UID FETCH … BODY.PEEK[]` on the observe connection. The
conformance test fails if that connection's log holds any `SELECT`, `STORE` or a
fetch without `PEEK`. A settle logs `SELECT INBOX` and `UID MOVE … Archive` on a
connection of its own, and the test fails if that log holds a `STORE`.

### 3.1 How the kit reads its checks

- **One submission** is counted whenever any byte of the message's content
  reaches the peer: for SMTP, a `DATA` whose content began. A fault before that
  point leaves 0, and every later fault, and acceptance, exactly 1, counted
  again after a quiet period and after each follow-up.
- **Classification** knows seven points of failure: `unreachable`, `handshake`
  and `destination` are `rejected` with nothing submitted; `content`, the
  network refusing the message itself as with a 550 to its data, is `rejected`
  though submitted; `transfer`, `reset` and `silence` are `unknown`. A peer may
  say a point does not exist in its exchange, but scripts acceptance and at
  least one `rejected` and one `unknown` point.
- **Commit before acknowledgement** is the only keeper path the kit accepts, as
  this section asks; an adapter that relies on redelivery, which [§AR-networks.2](AR-networks.md#2-the-adapter-traits)
  allows with the kill-and-replay proof, fails it. A refused commit ends the
  session, and the message stays unacknowledged.
- **A reader** skips the commit and lease checks, since it acknowledges nothing
  and holds no lease; a reader that offers a keeper fails.
- **A mention of another member.** `akoe-net` may not depend on `akoe-units`,
  so the kit asserts what the cutter reads: the mention decodes as the member's
  id and does not address the owner. A network with no native mentions, mail,
  skips it.
- **Edits.** The first time is kept when no later report of the edited message
  has another sent time, and no marker when the revision's words are the peer's
  new words exactly. A placed time sits exactly on the network's step, and for
  a sub-second precision has a sub-second part that is not zero. A tombstone's
  text, and any later report of the message, hold none of the words the earlier
  reception saw.
- **Rooms.** A mail room is each account's own label room, read from the
  ledger, so for mail the two-account comparison is skipped; every other
  network needs a second account. The fake reports a mail thread as direct.
  That a thread with no parent is reported only from a scope that reads every
  room with `all` is shown at the daemon.
- **Settle.** The kit cannot see connections, so a settle's own `SELECT` and
  move are not among the peer's visible acts, and a flag it set would be. The
  id and the generation belong to the store; at the adapter the kit finds the
  thread whole in one conversation, with the later reply. A network that cannot
  settle passes as the actor's refusal, and an account without an archive
  refuses, or states it cannot settle.
- **Connections.** A session's receiving connection is the one it committed its
  `Frontier` on ([§AR-networks.3.1](AR-networks.md#31-which-connection-is-the-receiving-one)).

Source: reading 2026-12-05; [§AR-testing.3](AR-testing.md#3-adapter-conformance), [§AR-networks.2](AR-networks.md#2-the-adapter-traits), [§AR-networks.3](AR-networks.md#3-the-lease), [§AR-crates.1](AR-crates.md#1-the-crates).

## 4. End-to-end tests prove the functional spec

An end-to-end test starts the built `akoed` with a temporary home and socket
directory as the test's own user, configured with fake accounts
(`akoe-net-fake`, scripted per test), and drives it only through `akoe-forge`
with ephor's requests and through `akoe`, as ephor and programs do. The test's
user owns every socket, the admin socket included, so a person's commands run
without `sudo`. Each test cites the FS point whose example it plays. The user
split itself is tested by an install test in a container that creates the
users, groups and unit and checks each socket's permissions.

The synthetic mail account reads "all delivered mail" plus Sent, so the five
cases and the loop ([§AR-testing.6](AR-testing.md#6-the-ephor-contract)) see every message. The filtered scope the
activation offers first ([§FS-record.7.2](../functional-spec/FS-record.md#72-the-mail-scope-offered-at-activation)) is proved by fixtures of its own,
playing that point's example: a newsletter carrying `List-Id` is left out; a
thread begun in October with a reply on 2026-11-10 is reported with every
message; a list mail from a correspondent the owner has written to is kept,
even one the owner last wrote to, To, Cc or Bcc, before the start date; a
list's mail from strangers is kept once the owner has written to the list's
`List-Post` address; a thread already reported stays in the answer after
the Sent message that put its correspondent among those written to is
deleted, and after its only message on or after the start date is deleted; the
start date is unchanged after a reload; and nothing is filtered before the
person confirms.

A fake adapter reports only what the test tells it, so a test that injects a
gap through it is labelled a state proof of [§FS-record.3.4](../functional-spec/FS-record.md#34-gaps): it shows what an
acknowledgement does to the declared coverage and to the record. It does not
show that a keeper detects a gap, which only a test pair's live session shows
([§AR-testing.8](AR-testing.md#8-the-keeper-proof)).

Beside the tests that play each example, these hold rules a single example
does not show whole:

- `tests/e2e/mail/settle.rs`, citing [§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle): on the synthetic IMAP
  account, `settle k1` answers `{}`, the scripted server logs the move on a
  connection no read used, the next `messages` reports `k1` unchanged, and a
  later reply filed in Archive still arrives. On a fake WhatsApp account settle
  exits non-zero with a diagnosis, and the store and the next answer are
  unchanged; `tests/e2e/loop_settle.rs` plays that through the pinned ephor
  ([§AR-testing.6](AR-testing.md#6-the-ephor-contract)), so it runs where the loop runs.
- [§AR-testing.2](AR-testing.md#2-unit-tests-hold-the-rules)'s second example through `akoe-forge reply`, citing
  [§FS-sending.5.6](../functional-spec/FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new), on a fake WhatsApp keeper that has lost its lease, with no
  new submission. In `tests/e2e/kill/keeper.rs` a replay of an `unknown` reply
  is answered `unknown` and a new reply is refused, each a typed answer with
  exit 0; in `tests/e2e/loop_lease.rs`, through the pinned ephor, a replay of
  an `accepted` reply is answered `accepted` and a new one is refused.
- `tests/e2e/mail/rooms.rs`, citing [§FS-names.3.4](../functional-spec/FS-names.md#34-origin-does-not-place): after `akoe send --as
  crop-warden --label suppliers`, the next `messages` answer places the thread
  by its label alone and nothing in it names crop-warden, `akoe thread` shows
  `as: crop-warden`, and a later send with another label does not move it.
- `tests/e2e/streams/attention.rs`, citing [§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row), on a fake
  WhatsApp account: an `unknown` operation and a gap each ask for the person,
  with the command that clears it, until cleared, a merge neither makes nor
  keeps the row, and nothing listed is no row. The example's resolution in
  ephor alone is `tests/e2e/loop_unknown.rs`'s, through the pinned ephor.
- `tests/e2e/printer.rs`, citing [§FS-interfaces.2.3](../functional-spec/FS-interfaces.md#23-a-budget-of-about-ten-sources), on the generated ten-source
  fixture: the proposed private sources are the personal sources plus each
  organization account's direct scope ([§FS-privacy.5.1](../functional-spec/FS-privacy.md#51-ownership-follows-the-source)), the proposed `me`
  fallback and the rooms seen are the ones the fixture expects, and printing
  again after an unrelated configuration change gives the same bytes.

**Example.** `tests/e2e/sending_five_cases.rs` cites [§FS-sending.6](../functional-spec/FS-sending.md#6-the-five-cases) and plays
cases (a) to (e) with the exact JSON ephor sends, counting the fake network's
submissions. `tests/e2e/mail/five_cases.rs` plays them again on the real mail
adapter against the test kit's IMAP and SMTP servers, counting each `MAIL FROM`
in the SMTP server's log, and `tests/e2e/mail/generation.rs` refuses a draft
older than a reply the owner sent from the phone, naming it ([§FS-sending.4](../functional-spec/FS-sending.md#4-the-thread-generation)).

**Example.** `tests/e2e/streams/gaps.rs`, a state proof, cites
[§FS-record.3.4](../functional-spec/FS-record.md#34-gaps). The fake keeper reports a gap from 2026-12-01T08:00Z, and
`messages` fails. `akoe ack-gap` while the fake session produces no network
evidence leaves `messages` failing as unable to vouch. Once the fake session
renews its lease, `messages` answers, and `akoe config show` lists the interval.

### 4.1 How a test's `akoed` is set up

- `AKOE_HOME` names the home in place of `/var/lib/akoe`, and `AKOE_SOCKET_DIR`
  the socket directory in place of `/run/akoe`, for `akoed` and the clients
  alike. Neither falls back to `$HOME`, which would be the owner's
  ([§FS-privacy.2.1](../functional-spec/FS-privacy.md#21-configuration-secrets-and-record)).
- A fake account is scripted through a directory of its own: `commands.jsonl`,
  which the fake applies before every call, and `records.jsonl`, which it
  appends to. `akoed` decides where the directory lives. With the real clock
  the fake reads its monotonic time from a function `akoed` supplies, so its
  evidence shares the actor's clock.
- The fake's own choices: a hang whose release is dropped answers `unknown`, as
  an adapter's timeout would; silence answers `unknown` at once; and steps a
  session left unplayed wait for the next session, until a new scene is
  scripted.
- A release goes to the calls its kind of hang holds in the order they come,
  such as `release-headers` to the first held header read, and one scripted
  before its call comes is kept for that call. A test that waits while the
  fake holds a call releases every hold it scripted before it asserts,
  waiting with a check that returns rather than panics: the clients it runs
  have no timeout and a thread scope joins every thread before a panic leaves
  it, so a failed wait would hang the test, not fail it.
- An account runs on the fake only in an `akoed` built with the
  `fake-network` feature, and only while its directory,
  `$AKOE_HOME/fake/<account>/`, exists. No configuration key chooses the fake,
  so a release build's configuration cannot name it.
- The fake follows `commands.jsonl` from its first line each time the account
  starts, at `akoed`'s start, a `reload` that restarts it, or a `restore`, so
  every command a test appended applies again. A test that restarts `akoed`
  and means the network to have moved on replaces the file with the new
  scene, as `tests/e2e/kill.rs`'s `scene` does, or truncates it, as a queue the
  network drained.
- The fake mail account has no mail index, so its sender reads a reply's
  headers, and a stale refusal's words, from its scripted mailbox.

Source: reading 2026-12-05, 2026-12-06 and 2026-12-07; [§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec), [§AR-overview.2](AR-overview.md#2-users-groups-and-sockets), [§FS-privacy.2.1](../functional-spec/FS-privacy.md#21-configuration-secrets-and-record), [§AR-crates.1.1](AR-crates.md#11-what-the-frame-placed-where-the-table-is-silent), [§AR-networks.4](AR-networks.md#4-mail).

## 5. Kill points

Built with the `fault-injection` feature, `akoed` reads `AKOE_KILL_AT=<point>`
and aborts itself, as a `SIGKILL` would, when it reaches that point:
`after-admit`, `after-mark`, `after-submit`, `before-outcome-commit`,
`after-receive-before-commit`, `mid-observe`. A test restarts it and asserts the
recovered state ([§AR-ledger.4](AR-ledger.md#4-recovery-after-a-crash), [§FS-record.3.5](../functional-spec/FS-record.md#35-a-kill-loses-no-received-message)). Release builds do not
contain the feature.

**Example.** With `AKOE_KILL_AT=after-submit`, the fake SMTP peer receives the
message and `akoed` dies before recording the outcome. After the restart,
`akoe operation` shows the operation `unknown`, and a second identical request
makes no submission.

### 5.1 How the switch fires, the follow-up timer and the visit notes

- The workspace forbids `unsafe`, so `akoed` cannot raise a signal itself: it
  runs `kill -KILL <its own pid>`, and aborts where that cannot run. Either way
  no destructor runs and nothing uncommitted is written.
- An `AKOE_KILL_AT` that names no point is refused at start, exit 64, so a
  test's typo never passes as a run with no kill.
- The same build reads `AKOE_FOLLOW_UP_EVERY_MS`, the period of the follow-up
  timer ([§AR-ledger.3.1](AR-ledger.md#31-what-the-attempt-records-where-the-protocol-is-silent)) in milliseconds, so a test does not wait a minute for
  a follow-up's next pass.
- Run with `AKOE_NOTE_VISITS=1`, the same build logs `visit queued
  account=<account> method=<method>` once a visit is in its account's inbox,
  behind whatever the actor is running ([§AR-overview.3](AR-overview.md#3-account-actors)), naming the method of
  the request it serves, and with no method for a visit no request makes, such
  as the follow-up timer's (reading 2026-12-07). A test waits for that line
  to know a request waits behind a visit it holds, such as a read the fake
  holds, rather than sleep and hope. Without the variable no such line is
  written.

Source: reading 2026-12-06 and 2026-12-07; [§AR-testing.5](AR-testing.md#5-kill-points), [§AR-ledger.3](AR-ledger.md#3-the-attempt-protocol), [§AR-crates.3](AR-crates.md#3-the-toolchain).

## 6. The ephor contract

Akoe pins one ephor commit, in `tests/ephor.pin`, no older than 2a23f22a3a
(2026-12-05), the ephor the `akoe-matters` verdict read. It carries the typed
`refused` reply outcome (00f25c3b26, 2026-10-17) that [§FS-interfaces.3.2](../functional-spec/FS-interfaces.md#32-reply) answers,
settle (ephor's DF-004, 2026-10-08), and `ephor work retire` (its
FS-005-dispatch.36, 4a24858b92, 2026-11-12), whose refusal of an Akoe row the
loop test asserts: at the pinned commit ephor cannot ask an out-of-process forge
whether a matter is over, so the refusal is its `forge` guard's. Two suites hold Akoe to it:

- **Schema.** Every answer `akoe-forge` prints in the end-to-end tests is
  validated against ephor's `assets/ephor-forge.schema.json`, vendored from the
  pinned commit: each `reply` answer, `{"status": "refused", "note": …}`
  included, against `reply_response`, and each `settle` answer against
  `settle_response`. The envelope `akoe attention` writes is validated against
  `assets/ephor-answer.schema.json` from the same commit.
- **The loop.** A test builds ephor at the pinned commit and writes a
  `status.json`: its `sources` are the blocks `akoe config sources` prints
  ([§AR-forge.5](AR-forge.md#5-source-blocks)), and a `custom-status` source running `akoe attention` is bound
  under `me`, a project with no checkout. It runs `ephor refresh`, reads `ephor
  feed --json`, and posts with `ephor reply`, against `akoed` started as in
  [§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec). It plays [§FS-loop](../functional-spec/FS-loop.md#fs-loop-a-conversation-goes-round-ephors-loop-and-its-answer-comes-back-through-akoe) from the first refresh to the reply read back
  as the owner's, and on to retirement.

Once the reply is read back, the loop test asserts that the row no longer
waits and is still listed in `ephor feed --json`. It refreshes again with
nothing new, and the row is still listed: no age or quiet removes it. It then
lays a plan on the row through ephor and runs `akoe retire`. After the next
refresh the row is gone from `ephor feed --json`, and the plan, neither gated
nor running, shows only on ephor's work board. With a runner bound, so that the
`runtime` guard does not refuse first, `ephor work retire --item mail-me:k1
--json` exits 1 with `refused.guard` equal to `"forge"`; the test does not
assert the sentence ephor gives for a matter that is neither issue nor pull
request, which an Akoe row never reaches
([§FS-loop.3.4](../functional-spec/FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)).

The loop test also plays:

- Akoe's own keys: the fake account reports one message carrying `"revision":
  2`, `"edited": true` and `"deleted": false`, and `ephor feed --json` shows it
  exactly as it shows the same message without them ([§FS-record.6.2](../functional-spec/FS-record.md#62-edits-are-revisions-deletions-are-tombstones),
  [§FS-loop.7](../functional-spec/FS-loop.md#7-what-akoe-may-ask-of-ephor-later)). Ephor's schemas admit keys they do not name, so only the loop
  shows that these change nothing.
- An `unknown` resolved in ephor only ([§FS-loop.4](../functional-spec/FS-loop.md#4-when-a-send-is-unknown)): `akoe:attention` is placed
  under `me` and needs a response. After `ephor reply <row> --resolve sent`
  alone, the next reply on that thread is refused, naming the operation, and
  `akoe:attention` still lists the operation, flagged. After `akoe resolve`, the
  operation leaves the list and the row is omitted.
- The rest of `akoe:attention` ([§FS-interfaces.8](../functional-spec/FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)): a merge of two issued ids
  alone ([§FS-names.1.4](../functional-spec/FS-names.md#14-merged-threads-keep-both-ids)) produces no row, and an acknowledged gap's receipt
  alone gives a row that does not need a response. The test checks that no
  other `custom-status` source under `me` uses the key `akoe:attention`,
  because ephor makes the matter key the row's id.
- Every turn of [§FS-loop.5](../functional-spec/FS-loop.md#5-other-turns-the-loop-can-take), including a stale refusal only Akoe saw: Akoe
  answers `refused`, and ephor ends its saved send as not sent and keeps the
  draft ([§FS-privacy.5.5](../functional-spec/FS-privacy.md#55-a-definite-refusal-releases-the-saved-send)).
- Settle ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)): `s` on a mail row writes ephor's done mark,
  and the row comes back with the next reply; `s` on a chat row is refused.
- Placement of mail rows ([§FS-names.3.2](../functional-spec/FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason), [§FS-names.3.3](../functional-spec/FS-names.md#33-a-label-the-owner-applies-can-be-a-room)): a mail from a
  correspondent no registry row claims lands under `me` by the fallback claim
  on `mail-me`, and in ephor's unattributed bucket once that claim is taken
  away. A claim on the label room `akoe config sources` printed in
  `rooms_seen` puts the labelled thread under the claiming project, past the
  supplier's address claim, and a later lead with the label too, while the
  unlabelled threads, the claiming project's own unlabelled send among them,
  stay where they were.
- The loop on GreenMail, the network layer's mail server ([§AR-testing.3](AR-testing.md#3-adapter-conformance)):
  every other loop test runs on the test kit's scripted servers, and
  `tests/e2e/loop_greenmail.rs` pairs `mail-me` to the container instead. The
  supplier's mail, delivered over SMTP, is read at the next refresh
  ([§FS-loop.2](../functional-spec/FS-loop.md#2-a-conversation-reaches-the-feed)). A reply typed in `ephor reply` is accepted, reaches the
  supplier's mailbox, is filed in Sent ([§FS-sending.11](../functional-spec/FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would)) and is read back as
  operation 1's ([§FS-loop.3.3](../functional-spec/FS-loop.md#33-the-answer-comes-back-as-the-owners)). A reply a second IMAP client of the owner's
  `APPEND`s to Sent is the owner's and stops the row waiting, with no
  operation and no mail to the supplier ([§FS-record.6.1](../functional-spec/FS-record.md#61-the-owners-own-messages-from-other-clients)). `s` moves the
  supplier's messages to Archive and leaves Sent as it was, and the
  supplier's next mail lands in INBOX and brings the row back
  ([§FS-interfaces.3.3](../functional-spec/FS-interfaces.md#33-settle)). The test includes the network layer's harness,
  `tests/network/greenmail.rs` and `tests/network/plain.rs`, rather than a
  copy of it (reading 2026-12-07).

**Example.** `p` on "See you Monday" times out after the final `.` at the fake
SMTP peer, and operation 10 is `unknown`. The next refresh shows
`akoe:attention` under `me`, needing a response. `ephor reply mail-me:k1
--resolve sent` alone leaves it there, and the next draft on `k1` is answered
`{"status": "refused", "note": "mail-me: blocked: operation 10 may have been
accepted; nothing sent"}`. After `akoe resolve mail-me 10 sent`, the next refresh shows no
`akoe:attention` row, and a new draft on `k1` posts.

Moving the pin is a change of its own, made when ephor's contract changes, and
it carries the forge change the new contract calls for: the move to 00f25c3b26
carried the typed `refused`, and the move to 2a23f22a3a carries what the
2026-12-05 verdict read there.

### 6.1 What the ephor request builders send

The builders send a block's `timeout_seconds` when it is positive, and
otherwise 30, ephor's default `provider_timeout_seconds` at 2a23f22a3a; the
capabilities probe sends 15. They always send `"tickets": []`, as ephor
serializes it, and `user` only where a test asks for it.

The loop runs where `AKOE_EPHOR_SRC` names a clone of ephor holding the pin;
the pinned tree is built from it, never the `ephor` on `PATH`. Without one each
loop test plays nothing and says so on stderr, beside its `ok`
([§AR-testing.9.2.2](AR-testing.md#922-a-skipped-test-says-so-beside-its-ok)),
so the ordinary `cargo test --workspace` passes without the loop.
`AKOE_EPHOR_REQUIRED=1` makes a loop that cannot run fail, and a job that runs the loop
([§AR-testing.9](AR-testing.md#9-continuous-integration)) sets both.

The loop on GreenMail needs the network layer's switch too ([§AR-testing.9.2](AR-testing.md#92-the-nightly-run)).
It asks for `AKOE_NETWORK_TESTS=1` first and, without it, says it skipped,
naming that switch, before it looks for ephor, so `AKOE_EPHOR_REQUIRED=1`
alone never fails it; with the switch and no ephor it skips, or fails, as
every loop test does. GreenMail stamps each message's `INTERNALDATE` to the
second, and a mail thread is ordered by it while Akoe's own mail goes by its
`Date` ([§AR-forge.2.1](AR-forge.md#21-order-and-when-where-the-table-is-silent)), so the test waits for the wall clock's next second
after each message reaches the server, and no order rests on how fast a step
ran (reading 2026-12-07).

The pinned tree is exported into a cache beside the tests' target directory,
which in a plain checkout is inside Akoe's own workspace, and its manifest is
made a workspace of its own, a `[workspace]` table with no members, which
changes nothing a `--locked` build resolves. So the loop runs from a fresh
clone with no `CARGO_TARGET_DIR` or `AKOE_EPHOR_CACHE` set (reading
2026-12-06).

How the loop plays what a fake cannot do as the example says:

- The `unknown` after the final `.` is the SMTP peer dropping the connection
  at the message step. A hang would wait out the mail adapter's 20 s step
  timeout ([§AR-networks.4.1](AR-networks.md#41-what-the-mail-adapter-decides-where-the-steps-are-silent)), and the scripted SMTP peer cannot accept late.
- The first turn of [§FS-loop.5](../functional-spec/FS-loop.md#5-other-turns-the-loop-can-take), ephor's timeout ending `akoe-forge` while Akoe
  records the outcome later, is played on a chat account whose block sets
  `timeout_seconds = 1`, with the fake's hang released as accepted afterwards;
  the lease and restore turns use the same fake.
- ephor probes the bound runner with `rhei run --help` and `rhei gate schema`,
  so the check that the runner ran nothing for a plan neither gated nor
  running leaves those probes out.

Source: reading 2026-12-05 and 2026-12-06; [§AR-testing.6](AR-testing.md#6-the-ephor-contract), [§FS-loop.4](../functional-spec/FS-loop.md#4-when-a-send-is-unknown), [§FS-loop.5](../functional-spec/FS-loop.md#5-other-turns-the-loop-can-take); ephor's FS-001-forge-interface at 2a23f22a3a.

## 7. Measurements

Some promises are numbers nobody had measured. Each is measured and written
into the FS point that names it, the mail refresh by the test below and the
others by the network layer or the keeper proof:

- the cost of a mail refresh against conversation count, which bounds the
  timeout `akoe config sources` writes into each block ([§FS-record.1.1.1](../functional-spec/FS-record.md#111-what-a-read-costs));
- each keeper's offline window ([§FS-record.3.6](../functional-spec/FS-record.md#36-downtime));
- ten sources refreshed by one ephor refresh ([§FS-interfaces.2.3](../functional-spec/FS-interfaces.md#23-a-budget-of-about-ten-sources)), on the
  generated ten-source fixture.

`tests/e2e/mail/cost.rs` measures the mail refresh on the scripted IMAP server,
in the test's own process, before any real account is read. Its seconds depend
on the machine, so the test that times a read is ignored: a person runs it by
hand, in a release build, with the command the file gives,
`cargo test --workspace --release --locked -- --ignored --nocapture cost`,
which builds the release `akoed`, `akoe` and `akoe-forge` beside the release
test executable, where the harness finds them ([§AR-testing.9.6](AR-testing.md#96-every-test-command-the-repository-gives-is-a-workspace-run)), and writes
the figures and the commit they were measured at into [§FS-record.1.1.1](../functional-spec/FS-record.md#111-what-a-read-costs). How many IMAP commands a read issues does
not depend on the machine, and a real server adds a round trip to each, so the
same file checks on every push that a read issues at most one more command for
every sixteen more messages, between mailboxes of one and two thousand.

Source: reading 2026-12-07; [§FS-record.1.1.1](../functional-spec/FS-record.md#111-what-a-read-costs), [§AR-testing.1](AR-testing.md#1-the-layers), [§AR-testing.9.6](AR-testing.md#96-every-test-command-the-repository-gives-is-a-workspace-run).

## 8. The keeper proof

`tests/keeper-proof/` is a runbook and a script for [§GRUND-akoe.3](../grund.md#3-when-it-shrinks)'s four
checks on a test pair: two test numbers per network, neither the owner's, held
by a person. The script drives the Akoe side and asks the person to act on the
test phone where a check needs a human. Its report is committed under
`docs/proofs/` with the library versions it ran against. On WhatsApp the same
pair also runs the basic group trace of the addressed-room proof, which adds a
third number for the rest ([§AR-testing.10](AR-testing.md#10-the-addressed-room-proof)).

**Example.** Check 3: the script stops `akoed`, asks the person to send "Are you
free Sunday?" from the test phone, restarts `akoed`, and passes when the next
`messages` answer holds the message and the source vouches.

## 9. Continuous integration

Every pull request runs `cargo fmt --check`, `cargo clippy`, the unit,
integration and end-to-end tests, the ephor schema suite, `grund check` and
`fissile check`, on Linux. The network layer and the ephor loop run nightly and
before a release; the keeper proof and the addressed-room proof run by hand.
Akoe runs on Linux only: it depends on Unix users, peer credentials and systemd.

### 9.1 The gates are pinned

CI installs pinned releases of `grund` and of `fissile`, `fissile` at 0.11.3
with its built-in defaults, so a release of either never moves a gate under a
pull request.

A file `fissile` finds over a soft budget is split along a seam it already
has. A split that has to wait, such as one that would move citable sections,
is recorded instead in `fissile`'s default soft registry,
`docs/file-size-agent-exceptions.toml`, as a `deferred` exception naming the
split and what it waits for. That registry is one of the built-in defaults, so
no configuration of `fissile`'s own is added (reading 2026-12-06).

Source: reading 2026-12-05 and 2026-12-06; [§AR-testing.9](AR-testing.md#9-continuous-integration), [§AR-crates.3](AR-crates.md#3-the-toolchain).

### 9.2 The nightly run

`.github/workflows/nightly.yml` runs the layers a pull request skips. It runs
every night on main's head, by hand (`workflow_dispatch`) on the commit a
release is cut from, and from a release workflow that calls it
(`workflow_call`); never on a push or a pull request. Each of its jobs sets the
switch that makes its layer run:

- `loop` fetches ephor at the commit `tests/ephor.pin` names, read from the
  file so that moving the pin moves the job, into the runner's temporary
  directory rather than the checkout, so the repository scan
  ([§FS-privacy.3](../functional-spec/FS-privacy.md#3-the-repository-holds-nothing-personal)) never reads ephor's files. It sets `AKOE_EPHOR_SRC` to
  that clone and `AKOE_EPHOR_REQUIRED=1` ([§AR-testing.6.1](AR-testing.md#61-what-the-ephor-request-builders-send)), so a loop that
  cannot run fails instead of passing as skipped. It also sets
  `AKOE_NETWORK_TESTS=1`, on a runner with podman and openssl, for the loop
  on GreenMail ([§AR-testing.6](AR-testing.md#6-the-ephor-contract)), which would otherwise skip in every job: the
  `network` job has no ephor. Its filter, `loop_`, selects that test and no
  test of the network layer's own (reading 2026-12-07).
- `network` sets `AKOE_NETWORK_TESTS=1` on a runner with podman and openssl.
- `install` runs the install test of [§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec) with `AKOE_INSTALL_TESTS=1`,
  on a runner whose C library is no newer than the image's, since the binaries
  it installs are the runner's build.

Every job runs `cargo test --workspace --locked`, narrowed by a test-name
filter after `--` and never by `--test`: `--test` builds none of the binaries
the harness starts, which belong to other crates of the workspace.

Source: reading 2026-12-06 and 2026-12-07; [§AR-testing.9](AR-testing.md#9-continuous-integration), [§AR-testing.6.1](AR-testing.md#61-what-the-ephor-request-builders-send).

#### 9.2.1 A test server is ready when its users can log in

The network layer uses a GreenMail container once each of the users it was
started with has logged in on its plain IMAP port, never once the port only
greets: GreenMail greets before it has created its users, and refuses a login
in between with `NO`. A refused login is tried again every 250 ms for up to 60
seconds from the start; past that, or on any other answer, the test fails,
naming the user and the answer. A login after that wait must succeed, so a
night's failure is the code under test's and not the container's start.

Source: reading 2026-12-06; [§AR-testing.9.2](AR-testing.md#92-the-nightly-run), [§AR-testing.1](AR-testing.md#1-the-layers).

#### 9.2.2 A skipped test says so beside its `ok`

A test that returns without playing what it cites, because its layer's switch
is unset (the loop, the network layer, the install test) or because the user
running it is root, writes one line starting `skipped` that names what did not
run and, for a layer, the switch that runs it. The line goes straight to the
process's stderr through the test kit, never through `eprintln!`: the test
harness captures what `eprintln!` writes and throws it away for a test that
passes, so a plain `cargo test --workspace` would show only the `ok`. Written
past the capture, the line shows beside the `ok` with or without
`--nocapture`. A skip still passes; only `AKOE_EPHOR_REQUIRED=1` turns a loop
that cannot run into a failure ([§AR-testing.6.1](AR-testing.md#61-what-the-ephor-request-builders-send)).

Each layer holds its own skip to this: a test reruns one of the layer's tests
alone, with the switch removed from its environment, and asserts that it
passes and that its stderr carries the line.

Source: reading 2026-12-07; [§AR-testing.9.2](AR-testing.md#92-the-nightly-run), [§AR-testing.6.1](AR-testing.md#61-what-the-ephor-request-builders-send).

### 9.3 The docs name the gates CI runs

`README.md` and `AGENTS.md` name each command `ci.yml` runs on a pull request,
as the workflow writes it, and the grund and fissile versions it pins, and no
other version of either. An integration test holds them to the workflow, so a
gate or a pin that moves takes the docs with it, and a contributor who follows
them runs what CI runs, with the grund that reads the managed block.

Source: reading 2026-12-06; [§AR-testing.9](AR-testing.md#9-continuous-integration), [§AR-testing.9.1](AR-testing.md#91-the-gates-are-pinned).

### 9.4 The README's Run block runs as written

`README.md`'s Run block, which starts `akoed` in the background as the
person's own user and asks it for `status`, is run by an integration test as
the person pastes it, in a temporary directory in place of `/tmp/akoe` and
with the built binaries in place of `target/debug/`, and `akoe status` must
answer. `akoed &` returns before the sockets open, and they open last
([§AR-overview.5](AR-overview.md#5-startup-and-recovery)), so the test holds `akoed` back a moment before it starts, as
a daemon with stores to recover is held, and a block that asks before
`akoed` answers fails every time rather than on a slow start
([§AR-overview.2.1](AR-overview.md#21-how-the-sockets-and-the-service-are-installed)). The block runs twice: once in a fresh directory, and once
after an `akoed` on the same home and socket directory was killed with
`SIGKILL`, which leaves its three sockets with nothing answering on them, so a
block that waits for `read.sock`'s path rather than for an answer fails every
time too (reading 2026-12-07).

Source: reading 2026-12-06 and 2026-12-07; [§AR-testing.9](AR-testing.md#9-continuous-integration), [§AR-overview.2.1](AR-overview.md#21-how-the-sockets-and-the-service-are-installed), [§AR-overview.5](AR-overview.md#5-startup-and-recovery).

### 9.5 The docs name test files that exist

Every test file `README.md`, `AGENTS.md` or a Markdown file under `docs/`
names by its path, a `.rs` file under a `tests/` directory such as
`tests/e2e/mail/settle.rs`, is a file of the repository. An integration test
reads them all and fails naming each path that is not, so a test moved or
renamed takes the docs with it, and a rule [§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec) says a file holds is
never sent to a file nobody wrote.

Source: reading 2026-12-06; [§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec), [§AR-testing.9](AR-testing.md#9-continuous-integration).

### 9.6 Every test command the repository gives is a workspace run

Every test command `README.md`, `AGENTS.md`, a Markdown file under `docs/` or
a workflow names, and every one a `.rs` file under `tests/` or `crates/` gives
in a code span, is `cargo test --workspace`, narrowed by a test-name filter
after `--` and never by `--test`. `--test` builds none of the binaries the
tests start, which belong to other crates of the workspace, so a run with it
fails on a fresh target and otherwise tests whatever binaries an earlier run
left. A run in a release build adds `--release`, which builds the release
binaries beside the release test executable, where the harness finds them
([§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec)); `--test` with `--release` builds none. An integration test
reads every such command and fails naming each that is not a workspace run,
and holds the command `tests/e2e/mail/cost.rs` gives to the release run
[§AR-testing.7](AR-testing.md#7-measurements) names.

Source: reading 2026-12-07; [§AR-testing.4](AR-testing.md#4-end-to-end-tests-prove-the-functional-spec), [§AR-testing.7](AR-testing.md#7-measurements), [§AR-testing.9.2](AR-testing.md#92-the-nightly-run).

## 10. The addressed-room proof

A WhatsApp room read with `addressed` ([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)) is proved live in a
native group of three test numbers, none of them the owner's, each held by a
person: the number Akoe is paired to, which stands for the owner, Bo's, and
Cy's. The cutter's fake-clock fixtures ([§AR-testing.2](AR-testing.md#2-unit-tests-hold-the-rules)) pass first and keep
every case that must select nothing. The live proof shows what only the network
can: that the adapter maps a native mention, reply or quote to the identity
WhatsApp actually sends, a phone JID or a LID, across the owner's identities
([§FS-names.4.2](../functional-spec/FS-names.md#42-the-owners-identities-and-mine)), both when it names the owner and when it names someone else.

`tests/room-proof/` is a runbook and a script, like the keeper proof's. The
script asks the people to act, and passes when the next `messages` answers show:

- (a) Bo mentions the owner and the owner answers: one exchange holds both;
- (b) Bo quotes the owner's message, which joins the exchange, and the owner
  answers Bo's quote, which joins it too;
- (c) Bo quotes his own message: nothing is selected;
- (d) Bo mentions Cy: nothing is selected;
- (e) Cy replies to Bo's message: nothing is selected;
- (f) Bo and Cy keep talking, interleaved, without addressing the owner: none
  of it joins, and once no message has joined for the quiet period the exchange
  seals while the room goes on.

(c) to (f) all come after the owner's last answer, and the owner answers
nothing more before the seal, so no later answer brings them in
([§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)): the proof passes only if the sealed exchange holds none of them.

The pair alone, the paired number and Bo, is enough for the keeper checks
([§AR-testing.8](AR-testing.md#8-the-keeper-proof)) and for the basic group trace: (a), (b), (c), unaddressed
chatter after the owner's last answer left out, and the seal. Only (d), (e)
and (f) need Cy. Mail goes first: it is proved on
GreenMail and the synthetic IMAP account, and Gmail waits for a Gmail test
account ([§AR-testing.3](AR-testing.md#3-adapter-conformance)). Mail never waits for this proof, which binds only a
WhatsApp room read with `addressed`. A fixture built from a WhatsApp-shaped message proves only what the network
is believed to send, so it never stands in for Cy; the runbook cites matters
ruling V-D02 for that. The report is committed under `docs/proofs/` with the
library versions it ran against, as the keeper proof's is.

**Example.** In the test group, Bo (+1 555 0151) writes "@Cy, are you coming?"
and Cy (+1 555 0152) answers "On my way". The next `messages` answer holds no
exchange for either message. Ten minutes later Bo writes "@owner, can you bring
the projector?", and the next answer holds an exchange opened by that message.
