# FS-interfaces: ephor reads Akoe through the forge protocol, and programs through a small command line

The two ways in. ephor, the intake that [§GRUND-akoe](../grund.md#grund-akoe-no-person-carries-a-conversation-into-the-work-loop-or-an-answer-back) serves, reaches Akoe through
the forge protocol it already ships. Other programs reach it through a small
structured command line. ephor also runs one of those commands, `akoe
attention`, as a `custom-status` source that carries Akoe's own troubles
([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)). There is nothing else. How the two fit into ephor's
loop, end to end, is [§FS-loop](FS-loop.md#fs-loop-a-conversation-goes-round-ephors-loop-and-its-answer-comes-back-through-akoe).

## 1. One executable for ephor

### 1.1 `akoe-forge` takes ephor's subcommands

ephor runs one executable, `akoe-forge`, for every Akoe source. Each source's
`command` is that executable's path, and ephor appends the protocol subcommand
as one argument. ephor does not split a `command` string, so the executable
takes the subcommands directly. Akoe declares and answers four: `capabilities`,
`messages`, `reply` and `settle` ([§FS-interfaces.3.3](FS-interfaces.md#33-settle)). Any other exits 64.

**Example.** `{"provider": "mail-me", "command": "/usr/bin/akoe-forge", …}`
and `{"provider": "wa-me", "command": "/usr/bin/akoe-forge", …}` work side by
side. `"command": "akoe forge"` fails as a missing executable.

Source: V-A10, V-C13; matters V-A13, matters V-C12; ephor's DF-004-settle-at-the-source (2026-10-08); amended 2026-12-05 because ephor's forge contract has since gained settle, so the reader's `s` can put a mail thread away at its server.

#### 1.1.1 How `akoe-forge` is named and how it fails

- Every block's `command` is the `forge` path `akoe.toml` names, an absolute
  path, `/usr/bin/akoe-forge` unless it names another. It is never worked out
  from where the executable is installed, so the blocks depend on the
  configuration alone ([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources)).
- `akoe-forge` exits 64 for a subcommand it does not take, and for any number
  of arguments but one.
- A request it cannot read exits 1 with `<account>: failed: <why>`, or
  `akoe-forge: failed: <why>` when it names no account `akoe-forge` can read.
- `akoed` unreachable, a socket whose permissions refuse the caller, or a
  connection that breaks, exits 69. A socket that refuses by its permissions
  says `<account>: cannot connect to akoed at <path>: permission denied`, never
  `connection refused`, so ephor does not take a missing group membership for
  Akoe being down. A request on the wrong socket, a defect in `akoed`, or an
  answer `akoe-forge` cannot read exits 70, and every other failure exits 1.
- `akoed` unreachable says `<account>: akoed connection refused at <path>`,
  whatever the system's reason, since `connection refused` is what ephor reads
  as Akoe being down. A connection that `akoed` closes before it answers, as
  when it dies under the request, is one that breaks: it exits 69 with
  `<account>: the connection to akoed failed: connection closed before akoed
  answered`, never 70. An answer cut off part way through stays one
  `akoe-forge` cannot read, 70, and so do an answer that is not UTF-8 and one
  longer than 64 MiB, the most `akoe-forge` reads of one line. Each says
  `<account>: akoed's answer cannot be read: <why>`, the last with the limit:
  `akoed's answer runs past 67108864 bytes`.
- Every failure line carries a word ephor looks for in it: `failed`, `refused`,
  `cannot` or `unable to`. A diagnosis that holds none is given one in front,
  `cannot vouch: ` when the source cannot vouch, `refused: ` for a refusal, and
  `failed: ` otherwise. So the read of [§FS-record.1.2](FS-record.md#12-the-read-is-the-observation) reaches ephor as
  `mail-me: cannot vouch: read of Sent did not finish`, and the quota of
  [§FS-record.4.3](FS-record.md#43-a-full-quota-fails-the-source) as
  `wa-me: cannot vouch: record quota 2147483648 bytes reached`. `akoe` and
  `akoe status` give the diagnosis without it.

Source: reading 2026-12-05 and 2026-12-06; [§FS-interfaces.1.1](FS-interfaces.md#11-akoe-forge-takes-ephors-subcommands), [§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources), [§FS-record.1.2](FS-record.md#12-the-read-is-the-observation), [§FS-record.4.3](FS-record.md#43-a-full-quota-fails-the-source); ephor's FS-001-forge-interface at 2a23f22a3a.

### 1.2 Each source has its own block

ephor hands each source's configuration block to `akoe-forge` verbatim, as the
request's `config`. Every block names the Akoe account with the key `account`
and one of its scopes with the key `scope`, which names a scope declared in
that account's configuration. An account that is not split
([§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation)) declares its one scope under a name too, `all` unless the
configuration names it otherwise, so a scope carved out of the account later
leaves the existing block byte-identical. Akoe never derives an account or a
scope from the provider name. `provider` is
ephor's name for the source's rows, and `akoe-forge` never reads it from the
request. Each source has a `provider` name of its own, because ephor keys a
source's results and replies by that name: two sources both named `akoe` would
overwrite each other.

A source's `provider` name is a permanent key. ephor keys every row
`<provider>:<id>` and hangs on that key each draft, read and done mark, saved
send, fallback claim and `work.private.sources` entry. Renaming a provider
re-keys every row, strands all of those, and silently drops the source from the
private list. So Akoe's configuration fixes each source's provider name: the
printer prints it unchanged ([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources)), and `akoe retire` reads a
row key by it ([§FS-interfaces.7](FS-interfaces.md#7-commands-for-a-person)).

**Example.** The blocks `{"provider": "wa-me-direct", "command": "/usr/bin/akoe-forge",
"account": "wa-me", "scope": "direct"}` and `{"provider": "wa-me-rooms", …,
"account": "wa-me", "scope": "rooms"}` name the same account and different
scopes. `akoe-forge messages` answers each for its own scope. Renaming
`wa-me-rooms` to `chat-me` would report the same groups as `chat-me:<id>`, new
rows rather than aliases of the old ones: their drafts and saved sends would
stay under `wa-me-rooms:<id>`, and `chat-me` would be private only once listed
again.

Source: V-A10, V-C13, matters V-A16 (claude-r1-33 and codex-r1-18: explicit `account` and `scope` keys), matters V-A17; settled 2026-10-13 and 2026-12-05; reading where matters is silent: an unsplit account's one scope is named `all` unless configured otherwise.

#### 1.2.1 Names, and a block without a scope

- An account, provider, scope or project name is a letter or digit followed by
  letters, digits, `.`, `_` and `-`, at most 64 bytes. A caller key, and a
  native, stream or person id, is any text that is not empty and holds no
  whitespace or control character.
- Every `[[scope]]` names its `provider` itself; it is never derived from the
  account's name, and no two scopes of any accounts share one. A scope's `name`
  is `all` unless given.
- `akoe-forge` refuses a `messages` or `settle` request whose block names no
  `scope` as a request it cannot read, and never takes `all` in its place.
  `reply` reads only `account`, since the descriptor names the conversation.

Source: reading 2026-12-05; [§FS-interfaces.1.2](FS-interfaces.md#12-each-source-has-its-own-block), [§FS-names.1.1](FS-names.md#11-network-native-where-that-is-enough).

### 1.3 Capabilities do not depend on configuration

ephor probes capabilities with an empty configuration, before every fetch,
reply and dry run, so `akoe-forge capabilities` declares the same surface for
every source and answers without reaching any network: `messages`, `replies`,
`reply_reconciliation` and `settle`. `reply_reconciliation` promises what the
ledger already does: the lookup of an earlier operation comes before any
freshness test, the same descriptor and words recover that operation, and a
changed payload on a used generation is refused ([§FS-sending.5](FS-sending.md#5-admission)). With it,
ephor replays a send whose answer it never received instead of holding it for a
person. `settle` is declared for every source because the probe names none. The
declaration is honest because a settled mail thread moves to a folder Akoe keeps
reading, so a later message in it still reaches `messages`
([§FS-interfaces.3.3](FS-interfaces.md#33-settle)).

What one account cannot do, it refuses when asked, with a diagnosis. An account
that cannot send, or whose `replies` setting is off ([§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes)), puts no
reply descriptor on its threads, and no unit of a stream but the newest carries
one ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)); ephor then offers those drafts as text to copy. A
reply that reaches such an account anyway answers `refused` with exit 0
([§FS-interfaces.3.2](FS-interfaces.md#32-reply)). An account with no act at the network for settle refuses
it when the reader presses `s`, with a non-zero exit, as ephor's settle contract
asks ([§FS-interfaces.3.3](FS-interfaces.md#33-settle)).

**Example.** `akoe-forge capabilities` given `{"config": {}}` answers
`{"messages": true, "replies": true, "reply_reconciliation": true, "settle":
true}`. A `reply` to a thread of `slack-ag-rooms`, whose account `slack-ag` is
read-only, answers `{"status": "refused", "note": "slack-ag: this account cannot
send; nothing sent"}` and exits 0.
The mail accounts `mail-me` and `mail-small` declare settle alike; on
`mail-small`, whose scope reads no archive folder, `s` is refused: `akoe-forge
settle` exits non-zero with `mail-small: refused: settle: no archive folder in
this account's scope` on stderr.

Source: V-A10, matters V-A01, matters V-A12, matters V-A13, matters V-A17, matters V-C04, matters V-C12; ephor's FS-001-forge-interface (reply reconciliation and settle, 2026-10-08; refused, 2026-10-17); settled 2026-10-13, amended 2026-12-05 because ephor's reply contract gained a typed refused and holds a non-zero exit as possibly sent, and because `settle` joins the declared surface.

## 2. Sources

### 2.1 One source per account

Each account is its own ephor source. A source is ephor's unit of failure,
staleness and routing, so one network failing leaves the other accounts'
sources answering.

**Example.** The WhatsApp keeper loses its lease. `wa-me` fails and its rows
show stale; `mail-me` still answers, and its rows stay current.

Source: V-A09.

### 2.2 A split for ownership or for a selector, never for isolation

An account is split into more than one source only where ownership, or a
recipe's selector, must tell its scopes apart; never to isolate failures alone.
An organization account that carries both direct messages and rooms is split
into those two scopes, because they have different owners ([§FS-privacy.5.1](FS-privacy.md#51-ownership-follows-the-source)).
Akoe's configuration says whether each account is the owner's own or an
organization's, and which scope of an organization's account holds the direct
conversations no other scope names; `akoe config sources` proposes the private
list from that alone ([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources)). An account that several projects send through may be split by ownership too:
each scope names its chats, groups or direct chats as [§FS-record.7](FS-record.md#7-declared-scope) allows, the
configuration says which project owns it, and each project's registry row
claims its scope's source as a fallback home, with no change to ephor. A scope
that names a direct chat holds a direct conversation, so it is proposed private
like the account's direct scope ([§FS-privacy.5.1](FS-privacy.md#51-ownership-follows-the-source)), and the person decides. A chat
moved from one such scope to another changes key ([§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key)). Sources
split from one account share its connection and its credentials, and fail
together when those fail.

**Example.** `slack-ag-direct` and `slack-ag-rooms` share one Slack token;
`slack-ag-direct` is private and `slack-ag-rooms` is not. When Slack's API
cannot be reached, both fail. When one channel's history cannot be read, only
`slack-ag-rooms` fails. A recipe with `"when": {"sources":
["slack-ag-direct"]}` answers direct conversations and not channels.

**Example.** The organization's WhatsApp account, +1 555 0199, is split into
`wa-org-crop` and `wa-org-rhei`, each scope naming its groups. Neither holds a
direct chat, so neither is private; a direct chat on the account belongs to a
third, direct scope, which is, and falls under `me`. crop-warden's registry row
has `"fallback_sources": ["wa-org-crop"]` and rhei's has `["wa-org-rhei"]`. Had
`wa-org-crop` also named the direct chat with a supplier crop-warden writes to,
the supplier's reply would be placed under crop-warden by that claim, and
`wa-org-crop` would be proposed private, since it then holds a direct
conversation.

Source: V-A09, matters V-A15, matters V-A16, matters V-C06; settled 2026-12-05; reading where matters is silent: a scope split by ownership may name direct chats, and any scope that holds a direct conversation is proposed private, as codex-r1-16 leaves ownership and direct-message scope to the site.

#### 2.2.1 How ownership and a split are declared

- `ownership` is `own` or `organization`, and `own` when the account's file
  does not say: the cautious choice, under which every source of the account is
  proposed private and claimed by `me`.
- An organization account's direct scope has no key of its own. It is the scope
  that catches every direct conversation no other scope names: a chat scope
  selecting `direct` or `both`, or a mail scope with `labels = "none"` or no
  labels. So an unsplit organization account selecting `both` is wholly private
  and falls under `me`.
- A scope's `project` names the project that owns it. It is refused on any
  scope of an own account and on an organization account's direct scope, which
  both fall under `me` ([§FS-privacy.5.4](FS-privacy.md#54-personal-sources-reach-site-wide-placement-last)).

Source: reading 2026-12-05; [§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation), [§FS-privacy.5.1](FS-privacy.md#51-ownership-follows-the-source), [§FS-privacy.5.4](FS-privacy.md#54-personal-sources-reach-site-wide-placement-last).

### 2.3 A budget of about ten sources

One owner has roughly six to ten sources; ten is a budget for configuration,
not a measurement. Akoe prints what ephor needs with `akoe config sources`, as
proposals for the person to paste and never as claims. It prints one JSON
object:

- `sources`: one block per source, each with `provider`, `command`, `account`,
  `scope`, and a `timeout_seconds` fit for the network;
- `private_sources`: a proposed `work.private.sources` list, with every source
  of a personal account and every source of an organization's account whose
  scope holds direct conversations, its direct source among them
  ([§FS-privacy.5.1](FS-privacy.md#51-ownership-follows-the-source));
- `fallback_sources`: proposed fallback claims, such as the `me` row's claim on
  each personal source and on each organization account's direct source, so a
  direct conversation that names no project lands under `me`
  ([§FS-names.3.2](FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason));
- `providers`: the one `custom-status` block for `me` that runs `akoe attention`
  ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)), kept apart from the site `sources` because it belongs under
  the `me` project;
- `rooms_seen`: every room Akoe has seen, with the accounts that saw it, for a
  registry row to claim ([§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)).

The blocks depend on Akoe's configuration alone, so printing them again after an
unrelated change gives the same bytes for every source that did not change;
ephor will not recover a saved send through a block that changed. Splitting an
account keeps its existing source's block byte-identical, because that block
already named its scope; only the new scope's source is a new block. Akoe never
writes ephor's configuration, and whether a source is private, and where its
rows go, stay ephor's ([§FS-privacy.5](FS-privacy.md#5-what-akoe-expects-of-ephor)). Akoe's acceptance includes a
generated ten-source fixture.

**Example.** ephor's `status.json` holds blocks such as `mail-me`,
`wa-me-direct`, `wa-me-rooms`, `signal-me`, `slack-ag-direct`, `slack-ag-rooms`
and `discord-ag-rooms`, each pasted from the `sources` of `akoe config sources`,
each with its own `provider` and the same `command`. The same output proposes
`slack-ag-direct` as private and leaves `slack-ag-rooms` off the list, proposes
`{"me": ["mail-me", "wa-me-direct", "wa-me-rooms", "signal-me",
"slack-ag-direct"]}` as fallback claims, and proposes `{"me": [{"provider": "custom-status", "command": "akoe
attention", "format": "answer"}]}` as `me`'s providers. The owner pastes what
they agree with.

Source: V-A10; matters V-A14, matters V-A16, matters V-A17, matters V-C06, matters ruling V-D03; settled 2026-10-13, amended 2026-12-05 because the person needs the private list, the fallback claims, `me`'s status provider and the rooms seen proposed beside the blocks, so the printer prints one object.

#### 2.3.1 Claims, timeouts and rooms where the printer is silent

- `fallback_sources` always carries `me`, and also a key for each project that
  owns a scope, holding that scope's source, such as
  `{"crop-warden": ["wa-org-crop"]}` ([§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation)). The rooms scope of
  an organization's account that names no project is claimed by no one.
- `timeout_seconds` is 60 for mail, Slack, Discord and Matrix, which read the
  network during each request, and 30, ephor's default, for WhatsApp and
  Signal, whose keepers answer from the record. An account may set its own with
  `timeout_seconds`, which the measurements may yet move.
- `rooms_seen` lists each room's accounts once each, sorted by name.

Source: reading 2026-12-05; [§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation), [§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources), [§FS-loop.1.3](FS-loop.md#13-giving-ephor-the-sources).

## 3. The forge answers

### 3.1 `messages`

`akoe-forge messages` answers the units in the source's declared scope
([§FS-record.7](FS-record.md#7-declared-scope)), except the retired ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)). A unit is a native thread,
or an episode or exchange of a stream ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). Each
is whole over its members: every message recorded into it, and for a thread
merged with another every message of both ([§FS-names.1.4](FS-names.md#14-merged-threads-keep-both-ids)), in order, with none
dropped and nothing from an earlier unit ([§FS-record.4.2](FS-record.md#42-nothing-is-deleted-or-cut-automatically)). Each message
carries its author ([§FS-names.4.4](FS-names.md#44-an-author-is-reported-by-address)), whether it is the owner's
([§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine)), the time it was first sent at the network's full precision,
its words as last revised ([§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones)), and its attachments as metadata,
never their contents ([§FS-interfaces.3.4](FS-interfaces.md#34-titles-links-reactions-and-attachments)). The unit carries its title and
update time ([§FS-interfaces.3.4](FS-interfaces.md#34-titles-links-reactions-and-attachments)); its room, absent for a direct conversation
([§FS-names.3](FS-names.md#3-rooms)); its reasons ([§FS-names.3.2](FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)); and, where the account can send
and the unit is a native thread or the newest unit of its stream, a reply
descriptor that carries the generation of the physical thread or stream
([§FS-sending.4](FS-sending.md#4-the-thread-generation)). An older unit of a stream carries none, so ephor offers its
drafts as text to copy, and a send saved from it is still found through the
descriptor it was made with ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)). A unit carries no `terminal`:
ephor reads `terminal` only from a monitor's matter and from a custom-status
answer, never from a conversation, and Akoe sends none there until ephor
defines one ([§FS-loop.7.2](FS-loop.md#72-e2-finality-on-a-conversation-proposed-only-after-e1)). An observed account answers every such unit,
however long it has been quiet, and answers `[]` only when its scope holds no
unit that is not retired ([§FS-record.7](FS-record.md#7-declared-scope)). When the source cannot vouch for the
account ([§FS-record.1.2](FS-record.md#12-the-read-is-the-observation), [§FS-record.3.2](FS-record.md#32-the-vouching-lease)), it fails rather than answers.

ephor recognises a message by its author, time and words, and a thread by its
first message. So a message keeps its first-sent time across edits, and that
time is never rounded to whole seconds, which would make ties ephor cannot line
up. An episode's or exchange's first message never changes and no member ever
leaves it, because a membership, once recorded, is never revised
([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). A mail thread gains an older first message only when
late evidence joins it ([§FS-names.1.3](FS-names.md#13-an-issued-id-never-changes)), or loses it when it leaves the server
([§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)). No author has two messages at the same instant in one unit.

ephor ignores every key it does not define, on a conversation as on a message,
a `needs_response` sent on a conversation included (ephor's
FS-001-forge-interface.1 and its forge schema). A key of Akoe's own, such as a
message's `revision`, `edited` and `deleted` ([§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones)), is therefore safe
to send and does nothing in ephor: it serves `akoe thread`, or an ephor that
later defines it ([§FS-loop.7](FS-loop.md#7-what-akoe-may-ask-of-ephor-later)). For the same reason a mark of Akoe's own
cannot change how ephor reads a message, so Akoe marks no message as context:
ephor would still count it for placement and waiting ([§FS-loop.7.1](FS-loop.md#71-e1-a-message-shown-as-context)).

**Example.** A supplier thread is answered as
`{"id": "k1", "title": "Order 12", "updated_at": "2026-10-07T09:14:00Z",
"reasons": [], "threads": [{"messages": [{"author": "orders@supplier.example.org",
"mine": false, "text": "Can you confirm order 12?", "when":
"2026-10-07T09:14:00Z"}], "reply": {…}}]}`, where the `reply` object is
Akoe's own and opaque to ephor.

**Example.** Ana's WhatsApp DM is a stream. After `~3` closed, her day-90
message is answered as `{"id": "15550142@s.whatsapp.net~4", "title": "Ana: So,
did you check?", "updated_at": "2026-12-05T09:30:00Z", "reasons": [],
"threads": [{"messages": [{"author": "+15550142", "mine": false, "text": "So,
did you check?", "when": "2026-12-05T09:30:00Z"}], "reply": {…}}]}`.
`15550142@s.whatsapp.net~3` is still answered, whole, with no `reply`.

Source: V-A04, V-A05, V-A06, V-A07, V-C11, V-C15, matters V-A01, matters V-A02, matters V-A04, matters V-A07, matters V-A08, matters V-A10, matters V-A11, matters V-A17, matters V-C03, matters V-C07, matters V-C11, matters ruling V-D01; ephor's FS-001-forge-interface (2026-10-08); settled 2026-10-13, amended 2026-12-05 because a stream is now reported as units rather than as the whole venue, which stable successive matters need.

### 3.2 `reply`

`akoe-forge reply` takes ephor's request as it ships: the target, which is the
descriptor Akoe put on the thread, and the text. The forge request gains no
field. Akoe admits the request as [§FS-sending.5](FS-sending.md#5-admission) says and answers:

| Outcome | Answer |
|---|---|
| `accepted`, now or earlier | `{"status": "accepted"}` |
| `unknown`, now or earlier | `{"status": "unknown", "note": "<account>: operation <n> may have reached the network; resolve it with akoe resolve"}` |
| `unknown`: a new request on a restored account no person has released ([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act)) | `{"status": "unknown", "note": "<account>: restored from a copy of <date>; this reply may have gone out after the copy; check what was sent since and run akoe release-restore <account>"}` |
| `rejected` by the network, or refused before any attempt: blocked by another operation, stale, a used generation, a keeper without its lease, a mail thread whose newest message's headers could not be read from the server while no identical request waits to read them, a full record quota, replies off, an account that cannot send, a descriptor of another account or of an `akoe` version Akoe does not know, or one naming no conversation of the account once no restore holds it | `{"status": "refused", "note": "<account>: <diagnosis naming the operation or what moved>; nothing sent"}` |

Every outcome exits 0. A non-zero exit means only that Akoe could not answer at
all: `akoed` unreachable, an unreadable store, an account whose store did not
open or that is out for its restart (reading 2026-12-07), an account Akoe does
not know, which leaves it no ledger to look in, a malformed request; or that it
cannot answer yet: a mail reply whose header read did not finish while an
identical request waits to read them, which may yet be sent ([§FS-sending.11.1](FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message),
reading 2026-12-07). ephor holds that as uncertain, never as a refusal. An exact replay of an `unknown` operation answers
`unknown`, never `refused`; only a different request that it blocks is refused. Before any
refusal, a keeper's lost lease included ([§FS-sending.5.6](FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new)), Akoe looks up
whether the request is an operation it already admitted ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)).
A refusal uses no generation, so other words may still be posted at the same
descriptor ([§FS-sending.5.4](FS-sending.md#54-a-used-generation-refuses-a-different-payload)).

ephor refuses a stale draft itself before it calls Akoe, from what its last
refresh showed; Akoe's stale refusal ([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)) is the floor beneath
it, for a message Akoe knows of and ephor has not yet fetched. On `refused`,
ephor ends its saved send as not sent and leaves the draft copyable (ephor's
FS-005-dispatch.13.3; [§FS-privacy.5.5](FS-privacy.md#55-a-definite-refusal-releases-the-saved-send)).

**Example.** The supplier's "€1,000" reached Akoe's store after ephor's last
refresh. `p` on the €100 draft passes ephor's own check, and Akoe prints
`{"status": "refused", "note": "mail-me: stale: newer message from
orders@supplier.example.org: \"€1,000\"; nothing sent"}` and exits 0. Nothing
is sent; ephor ends the saved send, and the next refresh offers a draft against
"€1,000".

**Example.** On `wa-me`, operation 7 was accepted, operation 10 is `unknown`,
and the keeper has lost its lease. The exact replay of 7 answers `accepted`, the
exact replay of 10 answers `unknown`, and a new reply that matches neither
answers `{"status": "refused", "note": "wa-me: cannot vouch it has seen the
newest messages; nothing sent"}`. All three exit 0.

Source: V-A08, V-A15, ruling V-D02, matters V-A12, matters V-A17; ephor's FS-001-forge-interface (typed reply outcomes, 2026-10-08) and FS-005-dispatch.13.3 (refused, 2026-10-17); settled 2026-10-13, amended 2026-12-05 because ephor's reply contract has since gained a typed refused, so a definite non-delivery answers it with exit 0; reading where matters is silent: a reply whose newest message's headers cannot be read, and one on a full record quota, are refused only after the lookup; reading 2026-12-07: an account whose store did not open, or one out for its restart, leaves no ledger to look in, so a reply to it exits non-zero rather than refused; and a reply whose header read did not finish while an identical one waits to read them cannot say nothing was sent, so it exits non-zero too.

### 3.3 `settle`

`akoe-forge settle` puts a mail thread away on its server and refuses
everywhere else. It succeeds only by an act at the network the conversation came
from, and it removes nothing from Akoe's answers.

- ephor asks it only when the reader presses `s` or runs `ephor settle`, with
  the conversation's reported `id` as the request's `target`. The request gains
  no field. Settling is the reader's act, never a side effect of receiving
  ([§FS-record.5](FS-record.md#5-receiving-has-no-side-effects)).
- On an ordinary IMAP account whose declared scope reads an archive folder
  ([§FS-record.7](FS-record.md#7-declared-scope)), Akoe moves the thread to that folder and answers `{}` once
  the server accepted the move. A thread already there also answers `{}`, so a
  settle that timed out is simply asked again.
- Akoe keeps reading the archive folder, so a settled thread stays in every
  `messages` answer, whole, under the same id, generation and reply descriptor,
  and a later message in it still arrives and brings the row back. ephor asks
  this of every source that declares settle.
- Everywhere else settle is refused with a diagnosis, and nothing changes at the
  network:
  - a Gmail account, until settle is proved on a Gmail test account;
  - an IMAP account whose scope reads no archive folder;
  - an IMAP server that does not offer `MOVE`, since copying and expunging
    could also remove a message another client marked deleted;
  - a stream, since a chat is its own venue: a WhatsApp or Signal chat is never
    archived;
  - a thread on a network with no archive of the owner's own: Slack and Matrix
    have none, and archiving a Discord thread archives it for every member.
- A change to Akoe's own record is never a settle. Settle closes no episode or
  exchange, cuts no unit, retires nothing ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)) and moves no
  generation, because answering `{}` after a change in Akoe's store alone would
  claim an act the network never saw.
- On the wire Akoe follows ephor's settle answer: acceptance is `{}`, and a
  refusal is a non-zero exit with one line `<account>: refused: settle: <why>`
  on stderr, unlike a reply's typed `refused` ([§FS-interfaces.3.2](FS-interfaces.md#32-reply)). The line names
  the account, as every line Akoe writes for ephor does, so the sources of a
  split account share it.
- What clears a row is ephor's done mark. An accepted settle writes the same mark
  as `m`; on an account that refuses, the reader presses `m`. To stop a sender
  for good, the person excludes the conversation from the declared scope
  ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)).

**Example.** A delivery bot at +1 555 0123 writes to `wa-me` every day. `s` on
row `wa-me-direct:15550123@s.whatsapp.net~1` exits 1 with `wa-me: refused:
settle: a chat is never archived`; closing `~1` in Akoe's store would change nothing at
WhatsApp, so it cannot be answered as accepted. `m` clears today's version, and
excluding the chat from `wa-me`'s scope stops the bot. On the synthetic IMAP
account `mail-test`, `s` on `mail-test:k1` moves the thread from INBOX to
`Archive`, `akoe-forge settle` prints `{}`, and ephor marks the row done. Two
days later the supplier replies, the next refresh reports `mail-test:k1` with
the reply, and the row comes back.

Source: matters V-A13, matters V-A17, matters V-C04, matters V-C12; ephor's DF-004-settle-at-the-source and FS-001-forge-interface.1 (settle, 2026-10-08); settled 2026-12-05.

#### 3.3.1 What a refused settle says

After `<account>: refused: settle: `, a refused settle says why:

- `a chat is never archived`, for a stream;
- `a <network> thread has no archive of the owner's own`, on Slack, Discord or
  Matrix;
- `no archive folder in this account's scope`;
- `this IMAP server does not offer MOVE`;
- `settle on Gmail waits for a Gmail test account to prove the move`;
- `the server refused the move: <the server's reason>`, where nothing moved;
  the reason is the text after the server's `NO` or `BAD`, its response code
  included, such as `[OVERQUOTA] Archive is over quota` (reading 2026-12-06).

The scope whose archive folder settle moves a thread into is the request's own
source: it must be one of the account's sources, or the request is not found,
and its scope must itself declare an archive folder, or settle is refused with
`no archive folder in this account's scope`. That source must also hold the
thread now (reading 2026-12-06): on an account split by label, a thread that a
first label moved to another source after its row was shown ([§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key)) is
not found under the old row, and the line names the row it is reported under
now, such as `mail-biz: failed: no such conversation: mail-biz-direct:k7 (it is
mail-biz-rooms:k7 now)`. Nothing moves, so no thread leaves the folders of the
source that reads it. On mail the Gmail and archive
refusals come before the conversation is looked up. An account with no
adapter, such as one not yet paired, cannot settle at all, and is answered as a
defect of its setup, naming what is missing, so `akoe-forge settle` exits 70
([§FS-interfaces.1.1.1](FS-interfaces.md#111-how-akoe-forge-is-named-and-how-it-fails)), never with a refusal about the server.

Source: reading 2026-12-05 and 2026-12-06; [§FS-interfaces.3.3](FS-interfaces.md#33-settle).

### 3.4 Titles, links, reactions and attachments

The rest of a unit's shape says what the network says, and invents nothing.

- **Title.** A mail thread's title is the subject of its current first
  message, read at each refresh, so it changes when an older message joins the
  thread or the first one leaves the server ([§FS-interfaces.3.1](FS-interfaces.md#31-messages)). A native
  chat thread's is its network name where it has one, otherwise the first line
  of its first message, or `[<attachment name>]` when that message has no
  text. An episode's or exchange's is `<counterpart or room name>: <first line
  of its first message>`, or `<counterpart or room name>: [<attachment name>]`
  when that message has no text. A chat unit's title, an episode's, an
  exchange's or a native chat thread's, is fixed when the unit opens and
  changes only with the message it was taken from: an edit of that message
  gives it the newest revision's words, and a deletion gives it the deletion
  text of [§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones) in place of its words, such as `Ana: (message deleted)`,
  so no title shows words the author replaced or deleted. Sixty characters is a
  display target for ephor's row, not a limit on what Akoe sends, and no
  message's words are cut for it.
- **Link.** `url` is set only where the network issues a link: a Slack
  permalink, a Discord message link, a `matrix.to` link. WhatsApp and Signal
  have none, and mail has none unless the account opts in to `message:` links.
- **Reactions.** Each carries its emoji, the users who reacted, and `mine` when
  one of the owner's identities reacted, from any of the owner's accounts
  ([§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine)). Akoe declares no `reactions` capability and offers no way to
  post one.
- **Update time.** `updated_at` is the time of the unit's newest message,
  revision or tombstone, a late one included ([§FS-record.6.4](FS-record.md#64-a-late-edit-or-deletion-stays-in-its-unit-and-brings-it-back)), and a refresh
  never moves it. For mail, a message's place in its thread and its part in
  `updated_at` are the time its server received it, so a mail that arrives late,
  whatever its `Date` says, comes last and moves the row. Akoe's own mail is
  the exception (reading 2026-12-06): it is placed by the time it was written,
  its `Date`, whether or not its copy in Sent has been read yet, and reads the
  same before and after, its time and its words, so filing that copy moves
  nothing.
- **Attachments.** Each is reported by name always: the name the network gives
  the file, or, where it gives none, as WhatsApp gives a photo, a video, a
  voice note or a sticker none, a fixed name for its kind, such as `photo`,
  `video`, `voice message` or `sticker`. Its media type and size are reported
  only where the network states them, and never its contents. A message on
  which Akoe does not observe files carries no list, and `[]` says the message
  is known to carry none, as ephor reads it. Unknown metadata is never reported
  as known-empty.
- **Mail.** A mail message's time, its `when`, is its `Date` header, or the
  time its server received it where that header is missing or cannot be read.
  A thread's members are ordered by the time their server received them, ties
  in the order of their native ids, and Akoe's own message by its `Date`,
  whether or not a read has shown it yet. Its words are its first plain-text
  part, or, where it has none, its first HTML part as text, whole. Its files are its parts sent as attachments or with a file name, never
  an image its own HTML draws inline, such as a logo in a signature.

**Example.** An episode that opens with Ana's uncaptioned WhatsApp photo is
titled `Ana: [photo]`, because WhatsApp gives a photo no file name, and the
photo is reported as `photo`, with `image/jpeg` and its size. Had she sent the
same picture as a document, which carries its file name, the title would be
`Ana: [IMG_2041.jpg]`. When Ana edits the first message of an episode titled
`Ana: €100 for the lot?` to "€1,000 for the lot?", the title becomes `Ana:
€1,000 for the lot?`. A mail row on an account that has not opted in to
`message:` links carries no `url`.

Source: matters V-A08, matters V-A09, matters V-A11 (claude-r1-21: a title changes only if its message is edited, and a mail title is the first message's subject; codex-r1-12: a plainly descriptive fallback for a file-only opening; "the update time must reflect real movement"); ephor's FS-001-forge-interface.1 (attachments); settled 2026-12-05; reading where matters is silent: a native chat thread whose first message has no text takes the attachment fallback, a mail message's time, words and files are read as stated, and a mail thread is ordered and moved by its server's receipt.

#### 3.4.1 Titles, links and words where the list is silent

- A mail thread's title is its first message's subject with the space around
  it trimmed, and `(no subject)` where that message has none, or one of only
  space. The first message is the first by its place in the thread, so Akoe's
  own mail, placed by its `Date`, titles the thread it opens whether or not its
  copy in Sent has been filed, and a reply its server received before that
  filing does not take the title (reading 2026-12-07).
- An episode's or exchange's counterpart is the venue's name where the network
  gives one; otherwise the first author who is not the owner, by display name
  where the network gives one and by address or id otherwise, looked for first
  among the unit's messages and then among the whole stream's; and otherwise,
  in a stream the owner alone has written in, the stream's id. An opening
  message with no words and no file leaves the title the counterpart alone.
- A unit's `url` is the link the current read supplies. Akoe stores none, so a
  unit answered from the record alone, as a keeper's units are, carries no
  `url`.
- A mail `Date` naming a time Akoe cannot hold, before 1677-09-21 or after
  2262-04-11, is one that cannot be read, so the message's time is its
  server's receipt; a receipt time outside that span is taken as the span's
  nearest end, so one such mail, which any sender can write, leaves no read
  unfinished (reading 2026-12-07).
- A mail message's words are whole: its text part as the message carries it,
  its line ends and the line break that ends it included, such as
  `"Ten crates.\r\n"`. A stale refusal that quotes words trims them
  ([§FS-sending.5.7](FS-sending.md#57-what-a-refusal-says)).

Source: reading 2026-12-06 and 2026-12-07; [§FS-interfaces.3.4](FS-interfaces.md#34-titles-links-reactions-and-attachments), [§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused).

## 4. The command line for programs

A program reaches Akoe by running a command that prints a structured result.
Four commands make the surface: send, read a conversation, operation status,
and wait for new mail. Each prints JSON on stdout. Their exit codes are fixed,
so a program that reads only the exit code never takes an `unknown` for success:

| Exit | Meaning |
|---|---|
| 0 | done; for a send, `accepted` |
| 2 | refused; nothing was admitted |
| 3 | `rejected`; from `akoe operation`, also an `unknown` a person found `not-sent` |
| 4 | the account cannot vouch now |
| 5 | no such account, conversation or operation |
| 6 | `unknown` |
| 69 | Akoe is not running, or cannot be reached from here |
| 75 | `akoe wait`: nothing new |

A refusal also prints its diagnosis on stderr. A consuming project keeps its own
records, approvals and stages; Akoe carries only the transport.

**Example.** crop-warden's program state runs `akoe wait --account
mail-sourcing --after <cursor>`, then `akoe thread` for the lead it is
following, and records lead 12 as sent only once `akoe send` exits 0.

Source: V-A17, V-A18, V-A19; settled 2026-10-13.

### 4.1 `akoe send`

`akoe send --account <account> --as <project> --key <key> --body-file <file>
[--label <label>]` and one destination:

- a new conversation, or on a chat network the contact's or group's stream
  ([§FS-sending.7](FS-sending.md#7-new-outbound-mail-takes-a-caller-key)): `--to <address>`, repeatable; for mail also `--cc
  <address>`, repeatable, and `--subject <text>`, which a chat account refuses;
- a reply within a conversation: `--reply-to <descriptor>`, the descriptor
  `akoe thread` printed, admitted as ephor's reply is
  ([§FS-sending.7](FS-sending.md#7-new-outbound-mail-takes-a-caller-key)).

The recipients, subject, label and body are the operation's payload, frozen
together: the same key with any of them changed is refused. Akoe sets the
sender, the date and the message id itself. The command runs under the caller's
key and the account's sender allowlist ([§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes)), and prints
`{"operation", "key", "outcome", "accepted_at", "attempted_now",
"conversation"}`. `conversation` names the conversation the send went into,
whatever the outcome: for a new mail, the id Akoe issued for it when it admitted
the operation, which `messages` reports once a message of it is observed.
`--as` is recorded with the operation as provenance, which `akoe thread` and
`akoe operation` show; it places nothing, and nothing in the
forge answer names the project ([§FS-names.3.4](FS-names.md#34-origin-does-not-place)).

**Example.** `akoe send --account mail-sourcing --as crop-warden --key
lead-12-outreach-1 --to orders@supplier.example.org --subject "Seed potatoes"
--label suppliers --body-file F` prints `{"operation": 41, "key":
"lead-12-outreach-1", "outcome": "accepted", "accepted_at":
"2026-10-13T14:02:11Z", "attempted_now": true, "conversation": "k9"}` and exits
0. crop-warden stores `k9` against lead 12.

Source: V-A17, V-A20, matters V-A01, matters V-A15; settled 2026-10-13 and 2026-12-05; reading where matters is silent: a new mail's conversation is issued when its operation is admitted.

#### 4.1.1 Recipients, the body, and answers the example leaves out

- The recipients are part of the payload in the order given: `--to a --to b`
  and `--to b --to a` are different payloads, so the same key with the order
  changed is refused.
- The body file must be UTF-8. One that is not, or cannot be read, exits 64,
  and nothing is admitted.
- A body that takes the request past 64 MiB, the most `akoed` reads of one
  line, is never sent: `akoe send` exits 70 with
  `<account>: the request runs past 67108864 bytes`, and nothing is admitted
  (reading 2026-12-06). It never exits 69, which says Akoe cannot be reached,
  so a program does not retry a send that cannot succeed.
- With `--reply-to`, the recipients and subject are the conversation's
  ([§FS-sending.11.1](FS-sending.md#111-filing-and-a-reply-to-the-owners-own-message)), so `--to`, `--cc` and `--subject` are refused beside it,
  as a usage error: `akoe` exits 64 with its argument parser's own message and
  sends nothing, so nothing is admitted ([§FS-interfaces.4.5](FS-interfaces.md#45-what-akoe-prints-when-it-fails)).
  A chat `--reply-to` send names the stream's id as its `conversation`, which
  `akoe thread` prints whole, whichever unit the message joins.
- Under a restore's hold a new mail is answered `unknown` with
  `"operation": null` and `"conversation": null`, since nothing was admitted
  and no id issued ([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act)), and exits 6.
- An operation a person found `sent` is answered `accepted`, with
  `"accepted_at": null`, since the network never acknowledged it, and a `note`
  saying a person found it sent:
  `a person found operation <n> sent; the network never acknowledged it`. It
  exits 0.
- An acceptance answered from the ledger rather than made now carries
  `"attempted_now": false` and, as its `note`, the line for a person of
  [§FS-sending.10.1](FS-sending.md#101-a-reconciled-receipt-says-the-send-was-accepted-earlier), `accepted earlier at <time>; nothing sent now`. The note
  goes on stdout in the answer, since a program command writes stderr only
  when it fails.
- On a chat account `--to` names the contact's or group's stream by its id as
  the network spells it, such as `15550142@s.whatsapp.net`. The first `--to`
  is the stream; every `--to` given stays in the payload.

Source: reading 2026-12-05 and 2026-12-06; [§FS-interfaces.4.1](FS-interfaces.md#41-akoe-send), [§FS-sending.7](FS-sending.md#7-new-outbound-mail-takes-a-caller-key), [§FS-sending.10.1](FS-sending.md#101-a-reconciled-receipt-says-the-send-was-accepted-earlier), [§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act), [§FS-interfaces.4.5](FS-interfaces.md#45-what-akoe-prints-when-it-fails).

### 4.2 `akoe thread`

`akoe thread --account <account> <conversation>` prints a conversation as JSON.
`<conversation>` is a native thread's id, a unit's id `<stream>~<n>`, or a
stream's id; for either of the last two it prints the whole physical stream,
closed and retired units included, which is how a person answering `~4` reads
`~3`. It shows:

- every message, with the replies that came back into it ([§FS-names.2](FS-names.md#2-threading-generic-mail)), the
  unit each message belongs to, and when and why each unit sealed
  ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes));
- each message's revision and whether it was deleted; a deleted message shows
  the same deletion text as the forge answer, never the deleted words
  ([§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones));
- for each message Akoe sent, its operation number and the project it was sent
  `--as`, which is provenance only ([§FS-names.3.4](FS-names.md#34-origin-does-not-place));
- the other issued ids the conversation was found to be one thread with, and
  when that was found ([§FS-names.1.4](FS-names.md#14-merged-threads-keep-both-ids)). This, with Akoe's diagnostics, is where
  a merge shows; `akoe:attention` never lists one ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row));
- the reply descriptor, where the account can send, for a native thread or a
  stream's newest unit only.

On a mail account, whose words Akoe does not keep, `akoe thread` reads them from
the server as `messages` does, and exits 4 when that read cannot finish
([§FS-record.1.1](FS-record.md#11-no-listener-and-no-body-store)).

**Example.** Two days after the first mail to lead 12, `akoe thread --account
mail-sourcing k9` shows the supplier's reply, threaded by its `In-Reply-To`,
and the descriptor crop-warden passes to `--reply-to`. `akoe thread --account
wa-me 15550142@s.whatsapp.net~4` prints Ana's stream: `~3`, whose first message
Akoe sent as operation 12, as `rhei`, sealed after 12 hours' quiet following the
owner's "I will check tomorrow"; and `~4`, the only unit with a descriptor.

Source: V-A17, V-A18, matters V-A01, matters V-A08, matters V-A15, matters V-A17, matters ruling V-D03; settled 2026-12-05.

#### 4.2.1 What `akoe thread` reads first

- On mail, `akoe thread` first observes every scope of the account, as
  `messages` would for each, and exits 4 when any of those reads does not
  finish.
- On a keeper it answers from the record, lease or no lease: it shows what
  Akoe holds and vouches for nothing, which is `messages`' part.
- A conversation is known by its id only once Akoe has observed it, so before
  the first observation `akoe thread` exits 5. A program that holds no id yet
  observes first, as with `akoe wait --after ""` ([§FS-interfaces.4.4.1](FS-interfaces.md#441-what-akoe-wait-prints-and-its-first-cursor)).

Source: reading 2026-12-06; [§FS-interfaces.4.2](FS-interfaces.md#42-akoe-thread), [§FS-record.1.1](FS-record.md#11-no-listener-and-no-body-store), [§FS-record.3.2](FS-record.md#32-the-vouching-lease).

### 4.3 `akoe operation`

`akoe operation --account <account> (--key <key> | <number>)` prints an
operation's recorded outcome, the project it was sent `--as`, its finding if a
person resolved it ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)), and the evidence Akoe holds beside it. For
a key that a definite failure was tried again under ([§FS-sending.7](FS-sending.md#7-new-outbound-mail-takes-a-caller-key)), it
prints the newest operation with that key. It exits by the recorded outcome: 0
for `accepted`, or an `unknown` a person found `sent`; 3 for `rejected`, or an
`unknown` a person found `not-sent`, either of which may be tried again; and 6
for an `unknown` with no finding. On a restored account no person has released,
a key or number the restored ledger lacks exits 6, naming the copy, never 5,
because it may name an operation admitted after the copy ([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act)).

**Example.** After a crash, crop-warden runs `akoe operation --account
mail-sourcing --key lead-12-outreach-1`, reads `"outcome": "unknown"` with exit
6, and records the lead as needing a person rather than sending again.

Source: V-A18, matters V-A15; settled 2026-10-13 and 2026-12-05; reading where matters is silent: the exit follows the recorded outcome and finding, and a restore's hold answers what the copy lacks.

#### 4.3.1 An operation still in flight

An operation still admitted or being attempted has no outcome yet.
`akoe operation` prints it with `"outcome": null` and exits 6, as for an
`unknown`, so a program takes it neither for success nor for a definite
failure.

Source: reading 2026-12-05; [§FS-interfaces.4](FS-interfaces.md#4-the-command-line-for-programs), [§FS-interfaces.4.3](FS-interfaces.md#43-akoe-operation).

#### 4.3.2 The finding, the evidence and a restore's hold

- A finding is printed in the operation's own object, as [§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)'s
  example shows `"finding": "sent"`, beside `found_at`, when it was recorded,
  and `found_by_uid`, the uid of the person who recorded it.
- The evidence is `evidence`, the native ids of the messages a read has
  correlated with the operation, the id Akoe set and the network's, as they
  stand now. It is left out while there is none. The evidence a finding was
  made on is recorded beside it and not printed again.
- A number or key the restored ledger lacks, on an account no person has
  released, is answered `unknown` with the note `restored from a copy of
  <date>; this operation may have been admitted after the copy; check what was
  sent since and run akoe release-restore <account>`.

Source: reading 2026-12-06; [§FS-interfaces.4.3](FS-interfaces.md#43-akoe-operation), [§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread), [§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act).

### 4.4 `akoe wait`

`akoe wait --account <account> --after <cursor>` observes the account once, as
`messages` would, and exits 0 when a message from someone other than the owner
was first observed after the cursor, and 75 when none was. It prints the new
cursor and the units that moved, an episode's or exchange's id where the
conversation is a stream; the caller keeps the cursor, so Akoe keeps nothing per
caller. It does not block. A read that does not complete is never answered 75:
it exits 4. A cursor Akoe can no longer compare, such as one from before the
account was restored from a copy ([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act)), whose numbering the copy may
issue again, is answered 0, so the caller looks. A mailbox whose UIDVALIDITY
changed leaves the cursor comparable, because Akoe knows its messages by their
`Message-ID`s.

**Example.** crop-warden's poll runs `akoe wait --account mail-sourcing --after
c:1841`. It exits 75 on a quiet day, and the program state ends without reading
anything. The next day it exits 0 with `{"cursor": "c:1847", "conversations":
["k9"]}`.

Source: V-A18, matters V-A01; settled 2026-10-13 and 2026-12-05; reading where matters is silent: the cursor counts observations, so a restore, not a UIDVALIDITY change, is what makes it incomparable.

#### 4.4.1 What `akoe wait` prints, and its first cursor

- `akoe wait` prints `{"cursor", "conversations", "inbound", "incomparable"}`:
  `inbound` says whether someone other than the owner wrote after the cursor,
  and `incomparable` whether the cursor was one Akoe can no longer compare. It
  exits 0 when either holds, and 75 otherwise.
- `--after` is required. A caller with no cursor yet passes an empty one,
  `--after ""`, which Akoe cannot compare, so it is answered 0 with a cursor to
  keep.

**Example.** crop-warden's first poll, `--after ""`, exits 0 with
`"cursor": "c:1841"` and `"incomparable": true`; it keeps `c:1841` for the
next.

Source: reading 2026-12-05; [§FS-interfaces.4.4](FS-interfaces.md#44-akoe-wait).

### 4.5 What `akoe` prints when it fails

- The four program commands print their answer as one JSON line on stdout. A
  failure is one line on stderr.
- A failure stays one line whatever it quotes, such as the newer message a
  stale refusal names ([§FS-sending.5.7](FS-sending.md#57-what-a-refusal-says)): a line break in it is written `\n`,
  and any other control character escaped, such as `\t` or `\u{1b}`, so an
  outsider's words neither end the line nor send an escape sequence to the
  terminal. `akoe-forge`'s note quotes them whole, as JSON escapes them
  (reading 2026-12-07).
- A refusal is `<account>: refused: <diagnosis>`, a network's rejection
  `<account>: rejected: <message>`, and a source that cannot vouch, something
  not found, or a defect in `akoed`, `<account>: <message>`. A command that
  names no account writes `akoe` in its place.
- `akoed` unreachable is `akoe: <socket>: <the system's reason>`, such as
  `akoe: /run/akoe/read.sock: connection refused`, and a socket whose
  permissions refuse the caller is
  `akoe: <socket>: permission denied; run it as sudo -u akoe akoe <the same arguments>`;
  both exit 69. A connection `akoed` closes before it answers, as when it dies
  under the request, exits 69 too, with
  `akoe: the connection to akoed failed: connection closed before akoed answered`,
  which names no socket. A request on the wrong socket is `akoe: <message>`,
  and exits 77.
- A usage error exits 64: an option `akoe` does not take, a body file that
  cannot be read or is not UTF-8, or a `--reply-to` that is not JSON. `--help`
  and `--version` exit 0.
- On mail, a label holding a control character, such as a line break, is
  refused with `cannot render the message: the label holds a control
  character`, and nothing is admitted (reading 2026-12-06).
- On mail, an empty label, `--label ""`, names no room, since no part of a
  room is empty ([§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)). It is refused with `cannot render the
  message: the label is empty`, and nothing is admitted or sent (reading
  2026-12-06).

Source: reading 2026-12-05, 2026-12-06 and 2026-12-07; [§FS-interfaces.4](FS-interfaces.md#4-the-command-line-for-programs), [§FS-privacy.2.2](FS-privacy.md#22-akoes-own-unix-user), [§FS-sending.5.7](FS-sending.md#57-what-a-refusal-says).

## 5. Labels are the sender's act

A label is applied only as the sender's explicit act, with `akoe send --label`,
on the message being sent; its thread then joins the label's room
([§FS-names.3.3](FS-names.md#33-a-label-the-owner-applies-can-be-a-room)). Akoe never labels, flags or marks anything on reception. The
room comes from Akoe's own record of the send, so on an ordinary IMAP server,
which has no labels, the label is applied nowhere else. Where the server has
labels, as Gmail does, Akoe also applies it there after acceptance; a label
that fails there is applied again, and the message is never sent again to carry
it. A label is the sender's one way to place a conversation: how it started
never places it, and Akoe invents no room or
reference from `--as` ([§FS-names.3.4](FS-names.md#34-origin-does-not-place)).

**Example.** On a Gmail account, lead 12's mail is accepted, and applying
`suppliers` to it fails.
Akoe applies the label again on the sent message; it does not send lead 12's
mail a second time.

Source: V-A17, matters V-A15; settled 2026-12-05; reading where matters is silent: an ordinary IMAP server gets no label act, because the room is read from Akoe's record.

## 6. No library crate and no MCP server

Akoe publishes no library crate and serves no MCP server. A library would
publish pre-1.0 internals and the network libraries' types as an API, and would
invite callers around the authority boundary. An MCP send tool would hand a
model the capability to send, where answers are proposals. Akoe's trait over the
networks stays internal.

**Example.** An agent's tool list offers no Akoe tool. A Rust program cannot
link Akoe; it runs `akoe send` as crop-warden's program states do.

Source: V-A18.

## 7. Commands for a person

A person's commands run at a terminal as Akoe's own user, `sudo -u akoe akoe
<command>`, behind the owner's password ([§FS-privacy.2.2](FS-privacy.md#22-akoes-own-unix-user)):

| Command | Does |
|---|---|
| `akoe pair <account>` | pairs an account ([§FS-privacy.1](FS-privacy.md#1-pairing-is-a-persons-act)) |
| `akoe retire <account> <conversation>`, or `akoe retire <row key>` | retires one unit: a thread, an episode or an exchange ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)) |
| `akoe purge <account> <conversation>`, or `akoe purge <row key>` | deletes a retired unit's words ([§FS-record.4.2](FS-record.md#42-nothing-is-deleted-or-cut-automatically)) |
| `akoe resolve <account> <operation> sent\|not-sent` | records a finding on an `unknown` ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)) |
| `akoe ack-gap <account> <gap> [--receipt <days>]` | records a gap's interval as acknowledged, for good; the source answers again once it observes the account now ([§FS-record.3.4](FS-record.md#34-gaps)). With `--receipt`, `akoe:attention` lists the interval for that many days without asking for the person ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)) |
| `akoe reset-identity <account>` | gives the account's conversations new ids ([§FS-names.4.3](FS-names.md#43-an-identity-reset)) |
| `akoe backup <dir>`, `akoe restore <dir>`, `akoe release-restore <account>` | [§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act) |
| `akoe reload` | applies a changed configuration |

A row key is ephor's `<provider>:<id>` as one argument, as ephor shows it. Akoe
resolves its provider through its own source configuration
([§FS-interfaces.1.2](FS-interfaces.md#12-each-source-has-its-own-block)), because a provider can name a split scope rather than an
account.

The configuration is edited with `sudoedit -u akoe`. Four commands read and
need no password:

- `akoe config show` reports each account's scope, senders and what its network
  cannot report, every room seen with its attention mode, every exclusion, a
  direct conversation or, on mail, a sender's address, every native thread
  whose parent room could not be established, and every gap a person
  acknowledged, with its interval ([§FS-record.7](FS-record.md#7-declared-scope), [§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name), [§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it),
  [§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated), [§FS-record.3.4](FS-record.md#34-gaps));
- `akoe config sources` prints what Akoe proposes for ephor's configuration,
  the blocks, the private sources, the fallback claims, `me`'s status provider
  and the rooms seen, and never edits ephor's files ([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources));
- `akoe status` reports whether each account vouches, and why not;
- `akoe attention` writes the `akoe:attention` answer
  ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)), which ephor's `custom-status` binding runs as the owner.

**Example.** The owner runs `sudo -u akoe akoe retire mail-me k1` once the
supplier thread is finished. `sudo -u akoe akoe retire
wa-me-direct:15550142@s.whatsapp.net~3`, the row key as ephor shows it, retires
that one episode and leaves `~4` reported. `akoe config show` confirms that
`mail-me` reads all delivered mail from the beginning, its archive folder
Archive, and Sent, and lists the `wa-me` gap acknowledged from
2026-12-01T08:00Z.

Source: V-A07, V-A16, V-A21, matters V-A03, matters V-A05, matters V-A14, matters V-A16, matters V-C05, matters V-C10, matters ruling V-D03; the owner's choice of 2026-10-13; settled 2026-10-13, amended 2026-12-05 because `akoe ack-gap` now records the interval for good, and the source answers again only once it observes the account now.

### 7.1 What a person's command prints

- A person's commands, `akoe status`, `akoe config show` and
  `akoe config sources` print `akoed`'s answer as indented JSON, `{}` for a
  command that is done, so a person can read it or paste it.
- `akoe backup <dir>` and `akoe restore <dir>` make `<dir>` absolute before
  sending it, since `akoed` does not run in the person's working directory.
- `akoe backup <dir>` writes each account's copy to
  `<dir>/<account>/store.sqlite`. When any of those files already exists it is
  refused, naming the file, before anything is written.
- `akoe restore <dir>` restores each configured account that has a copy in
  `<dir>`, and leaves every other account running untouched; a `<dir>` with no
  copy of a configured account is refused. A copy that cannot be put in place
  leaves that account's store as it was.
- `akoe release-restore` on an account already released is done and records
  nothing more; on an account never restored it is refused.
- `akoe ack-gap` on a gap the account does not have is refused,
  `no gap <n> on this account; nothing acknowledged`, since exit 5 names no
  gap, and on a gap already acknowledged is refused, naming when it was. A
  `--receipt` longer than 3650 days is refused, `a receipt is listed for at
  most 3650 days; nothing acknowledged` (reading 2026-12-06).
- `akoe retire` and `akoe purge` name a unit: a stream's own id is refused, and
  the person is asked to name one of its units, such as `<id>~1`. A row key
  whose source does not hold the unit is not found. Retiring a retired unit is
  done, and records nothing more.
- `akoe reset-identity` asks for the account's name to be typed again; any
  other answer exits 2 with `<account>: reset-identity not confirmed; nothing
  changed`, and nothing reaches `akoed`.
- `akoe reload` refuses a configuration that does not load, and changes
  nothing. It starts an account added, stops one removed, and restarts one
  whose file now says something else, waiting for what its actor holds to
  finish; every other account runs on, told the owner's identities anew. An
  account that does not open is answered last, as a defect naming it, once the
  rest is applied. It stays declared until a later `akoe reload` opens it
  (reading 2026-12-06): a request for it is answered as an account that
  cannot vouch now, exit 4, naming why, never `no such account`, and a reply
  to it through `akoe-forge` exits non-zero, never `refused`, since Akoe had
  no ledger to look in ([§FS-interfaces.3.2](FS-interfaces.md#32-reply),
  reading 2026-12-07); `akoe status` and `akoe config show` still
  report it, `akoe:attention` lists it, and `akoe backup` is refused, nothing
  written, rather than leave it out of the copy. An account that does not open
  after `akoe restore` stays declared the same way.
- The wait for what an account's actor holds is bounded (reading 2026-12-06):
  an account still busy after 60 seconds, such as one whose attempt has not
  ended, runs on as it was, and `akoe reload` or `akoe restore` answers it last
  as a defect, `<account>: its actor was still busy after 60 seconds; it runs
  on as it was, not restarted` (or `not restored`), so the command can be run
  again; a restore leaves that account's store untouched. While an account is
  out for its restart, a request for it is answered `cannot vouch: the
  account is restarting; ask again`, exit 4, never `no such account`, and a
  reply to it through `akoe-forge` exits non-zero, never `refused`
  ([§FS-interfaces.3.2](FS-interfaces.md#32-reply), reading 2026-12-07), and
  `akoe backup` waits for the restart to end rather than leave the account
  out of the copy. Meanwhile `akoe status` and `akoe config show` still
  report it, `akoe status` saying it does not vouch, `the account is
  restarting; ask again`, and `akoe attention` fails, naming it, rather than
  leave its items out ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row), reading 2026-12-07). A person answering `akoe pair`'s questions holds up no
  `reload`, `restore` or `backup`.
- `akoe status` says a keeper vouches while it holds its lease and no gap is
  unacknowledged. A reader vouches only by a read that completes during a
  request ([§FS-record.1.2](FS-record.md#12-the-read-is-the-observation)), which `akoe status` does not make, so it says a
  reader vouches where it has its adapter, and why not where it has none, such
  as `not paired: no secret`; a read that failed earlier does not change it.
- What `akoe config show` reports in [§FS-loop.1.2](FS-loop.md#12-pairing-an-account-and-choosing-its-scope)'s example is said in its
  JSON: the account's identity, its selection, archive folder and Sent, its
  start date where it has one, and what its network cannot report.

Source: reading 2026-12-05, 2026-12-06 and 2026-12-07; [§FS-interfaces.7](FS-interfaces.md#7-commands-for-a-person), [§FS-interfaces.3.2](FS-interfaces.md#32-reply), [§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act), [§FS-record.3.4](FS-record.md#34-gaps), [§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act), [§FS-names.4.3](FS-names.md#43-an-identity-reset), [§FS-loop.1.2](FS-loop.md#12-pairing-an-account-and-choosing-its-scope).

## 8. Akoe's own troubles reach the feed as one status row

What needs a person about Akoe itself, rather than about a conversation,
reaches ephor as one matter, `akoe:attention`, under the owner's `me` project.
The site binds `akoe attention` as a `custom-status` source of `me` with
`"format": "answer"`. The command asks `akoed` over the read socket, so it needs
no password, and writes ephor's answer envelope to the file `$EPHOR_ANSWER`
names. It is `akoe`, not `akoe-forge`, which keeps its four subcommands
([§FS-interfaces.1.1](FS-interfaces.md#11-akoe-forge-takes-ephors-subcommands)).

- **What it lists**, each item with the command that clears it:
  - every `unknown` operation with no finding, whoever started it, a reply that
    came through `akoe-forge reply` included: the account, the operation
    number, `sudo -u akoe akoe resolve <account> <n> sent|not-sent`, and, for an
    ephor reply, the ephor row whose saved send it is, when Akoe knows it,
    which it does not for a reply made on a merged thread after the merge,
    since both rows carry one descriptor ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread), [§FS-names.1.4](FS-names.md#14-merged-threads-keep-both-ids));
  - every gap no person has acknowledged, with `akoe ack-gap` ([§FS-record.3.4](FS-record.md#34-gaps));
  - pairing trouble: a session or grant already lost, or one the network or the
    grant says will expire, never one guessed from an account's age
    ([§FS-privacy.1](FS-privacy.md#1-pairing-is-a-persons-act));
  - quota trouble: a record quota full or about to fill ([§FS-record.4.3](FS-record.md#43-a-full-quota-fails-the-source));
  - a restored account no person has released: the account, the date of the
    copy and `sudo -u akoe akoe release-restore <account>`, because until then
    every new send on it is held `unknown`, a program's included, with no
    operation to list ([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act));
  - an account whose store did not open again at `akoe reload` or `akoe
    restore`: the account and `sudo -u akoe akoe reload`, because until then
    its record, with any operation or restore it would list, cannot be read
    ([§FS-interfaces.7.1](FS-interfaces.md#71-what-a-persons-command-prints), reading 2026-12-06);
  - an acknowledged gap's receipt, only for the period the person chose
    ([§FS-interfaces.7](FS-interfaces.md#7-commands-for-a-person)).
- **The flag.** The envelope's `needs_response` is true while anything but a
  receipt is listed. A receipt alone keeps the row present and never asks for
  the person. ephor applies the envelope's `needs_response` to the answer's
  first matter only, so `akoe:attention` is always the answer's first and only
  matter.
- **Every unresolved operation asks**, an ephor reply's included, though ephor
  already holds that send. ephor tells Akoe nothing when the person resolves
  there, so after a resolution in ephor alone this row is the only thing still
  asking while Akoe keeps the thread blocked ([§FS-loop.4](FS-loop.md#4-when-a-send-is-unknown)).
- **No merge.** A merge of two issued ids ([§FS-names.1.4](FS-names.md#14-merged-threads-keep-both-ids)) asks nothing of the
  person: it neither creates nor keeps the row, and the row says nothing of it.
  Merges show only in `akoe thread` ([§FS-interfaces.4.2](FS-interfaces.md#42-akoe-thread)) and Akoe's
  diagnostics.
- **Nothing listed, no row.** The answer then carries no matter, and ephor shows
  none. A later trouble brings the same key back, first seen anew.
- **An account out for its restart.** While `akoe reload` or `akoe restore`
  restarts an account, or `akoed` stops, its items cannot be read, so `akoe
  attention` fails, naming it, rather than answer a list without them, which
  would end the row (reading 2026-12-07). ephor keeps the row through a failed refresh as it last
  read it (its FS-006-project-interface.4), so the row neither leaves nor comes
  back first seen anew.
- **Time, title and state.** The matter's `time` changes only when an item joins
  or leaves the list, so a refresh with nothing new does not read as moved. Its
  title gives the count of what needs the person and the first such item's
  diagnosis. Its state is `attention`, and it carries no `terminal`: a
  custom-status matter that still asked and reported `terminal: true` would stay
  in Recent with "answer missing" for ephor's recency window, never marked `!`,
  so an emptied list removes the matter instead ([§FS-loop.7.2](FS-loop.md#72-e2-finality-on-a-conversation-proposed-only-after-e1)).
- **No content.** The row carries no message's words or subject. It names only
  accounts, operation numbers, intervals, commands and the ephor rows ephor
  already holds; a row key is the only network id it carries, such as a chat's
  JID in `wa-me-direct:15550142@s.whatsapp.net~3`, which ephor shows on that row
  anyway ([§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content)). It runs on ephor's shared `custom-status`
  provider, so binding it under `me` gives it no private-source classification
  of its own ([§FS-privacy.5.1](FS-privacy.md#51-ownership-follows-the-source)).
- **Beside a failure.** The row comes beside a source's failure, never in place
  of it: an account that cannot vouch still fails its source
  ([§FS-interfaces.3.1](FS-interfaces.md#31-messages)), and the row says what the person can do about it.

The row is a `custom-status` answer because nothing else can both ask for the
owner and land under `me`. `akoe-forge` declares no `notices`: ephor treats a
notice as needing the owner only for one of five reasons it knows, a mention or a
review request among them, and Akoe borrows none of them; and ephor's fallback
claim places conversations only. A `custom-status` answer is placed by the
project it is bound to, and its `needs_response` asks for the owner. ephor's
DF-003 refused `custom-status` as the home of conversations, not of a project's
operational state, so conversations still come only through `messages`.

The answer is `{"v": 1, "needs_response": true, "matters": [{"key": "akoe:attention",
"kind": "status", "title": "…", "state": "attention", "time": "…", "data":
{"items": […]}}]}`.

**Example.** Operation 10 on `mail-me` came through `akoe-forge reply` and is
`unknown`, and Akoe has just found that `k3` and `k4` are one thread. The `me`
row reads "Akoe: 1 needs you: mail-me operation 10 may have reached the
network" and asks for the owner. It lists operation 10 with `sudo -u akoe akoe
resolve mail-me 10 sent|not-sent` and the ephor row `mail-me:k1`, and says
nothing of `k3` and `k4`. The owner resolves in ephor only, and the row still
asks. The owner then runs `sudo -u akoe akoe resolve mail-me 10 sent`; nothing
else is listed, so the next refresh shows no row, and the merge is still in
`akoe thread --account mail-me k3`. Sent as a notice with reason
`unknown-operation`, the same fact would have landed as unread news that never
asks for the owner, and the `me` row's `fallback_sources` would not have placed
it.

Source: matters V-C05, matters V-C10, matters V-C11, matters V-C13, matters V-A17, matters ruling V-D03; ephor's FS-006-project-interface.4 and FS-008-attribution.3 (2026-12-05); settled 2026-12-05; reading where matters is silent: a restore's hold is an active incident that blocks every send, so the row lists it, as V-C13 requires something to ask while a send is held; reading 2026-12-07: an account out for its restart fails the answer rather than drop its items, since ephor keeps a row through a failed refresh.

### 8.1 The title's words, and a run at a terminal

- The title is `Akoe: 1 needs you: <the first asking item>`, or
  `Akoe: <n> need you: …` for more than one; with only receipts listed it is
  `Akoe: nothing needs you: <the first item>`.
- After its account, an item reads
  `operation <n> may have reached the network`,
  `messages <interval> cannot be recovered`, `pairing: <trouble>`,
  `record quota <bytes> bytes reached`, `restored from a copy of <date>` or
  `store did not open` (reading 2026-12-06), and a receipt reads `messages
  <interval> acknowledged as lost`.
- Each item also carries `item`, naming which of these it is.
- An item's command is `sudo -u akoe akoe resolve <account> <n> sent|not-sent`
  for an operation, `sudo -u akoe akoe ack-gap <account> <gap>` for a gap,
  `sudo -u akoe akoe pair <account>` for pairing trouble,
  `sudo -u akoe akoe purge <account> <conversation>, or raise quota in
  <account>.toml and run sudo -u akoe akoe reload` for a full quota, the
  same with `quota_warning` in place of `quota` for one past its warning
  level, `sudo -u akoe akoe release-restore <account>` for a restore,
  `sudo -u akoe akoe reload` for a store that did not open, and
  `akoe config show` for a receipt, which asks nothing.
- Pairing trouble reads `pairing: the session or grant is lost` or
  `pairing: the session or grant expires soon`.
- A quota item names the account's quota, `bytes`, whether the record has
  passed the warning level or reached the quota, as `full`, false for the
  first and true for the second (reading 2026-12-06), and reads
  `record quota <bytes> bytes reached` either way. Its command names raising
  the level beside the purge because the quota counts a mail account's index,
  which no purge shrinks, so a level set near what the index alone takes is
  cleared only by raising it ([§FS-record.4.3.1](FS-record.md#431-how-a-quota-is-written-and-when-it-is-full)).
- With no `$EPHOR_ANSWER`, as when a person runs it at a terminal,
  `akoe attention` prints the envelope on stdout. A file it cannot write exits
  70 with `akoe: cannot write the answer to <path>: <why>`.

Source: reading 2026-12-05 and 2026-12-06; decided 2026-12-06 (owner-delegated): a quota item's command names raising the quota, or its warning level, beside the purge, because the quota counts the mail index and a purge leaves it; [§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row), [§FS-record.3.4](FS-record.md#34-gaps), [§FS-record.4.3](FS-record.md#43-a-full-quota-fails-the-source), [§FS-privacy.1](FS-privacy.md#1-pairing-is-a-persons-act).
