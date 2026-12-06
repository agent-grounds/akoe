# FS-privacy: a person pairs, Akoe's own user holds the keys, and no real account enters before agents are confined

Who holds what, and what must be true of the machine before a real account is
added. Akoe carries the owner's private conversations, and the people who write
to the owner did not consent to anything; [§GRUND-akoe.2](../grund.md#2-what-it-deliberately-does-not-do) leaves the privacy
policy for that content with ephor, so this spec states what Akoe guarantees
itself and, separately, what it expects of ephor.

## 1. Pairing is a person's act

A person pairs each account at a terminal, outside any agent run, with
`sudo -u akoe akoe pair <account>` ([§FS-interfaces.7](FS-interfaces.md#7-commands-for-a-person)). Pairing creates a device or a
grant that can act as the owner. Each network pairs its own way: a QR or pairing
code for WhatsApp, `signal-cli link` for Signal, provider-approved OAuth for
mail where the provider offers it, an access token for a Matrix account, and an
administrator's install for Slack and Discord bots. Akoe verifies and records
the remote identity before it reuses an account's id ([§FS-names.4.1](FS-names.md#41-the-account-namespace)). Pairing
tokens and codes never enter a persistent log ([§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content)).

Where the network or an OAuth grant says when a session or grant will expire,
Akoe lists it in `akoe:attention` once that end is nearer than the warning
period the account declares, so before it fails, and lists one already lost
there beside the source's failure ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)). Akoe never predicts
expiry from an account's age.

A mail server that offers no OAuth is paired with an app password: a password
issued for Akoe alone, which the person can revoke without changing the
account's own. The person types it at `akoe pair`'s prompt, never on a command
line or in a configuration file, and Akoe stores it with the account's other
credentials. Akoe speaks to a mail server only over TLS, implicit or by
`STARTTLS`, with the server's certificate verified; a server that offers neither
is refused at pairing and at every read.

**Example.** The owner runs `sudo -u akoe akoe pair wa-me` in a terminal and
scans the QR code with the phone for +1 555 0100. The session lands in
`~/.secrets/akoe/wa-me/`, and the QR payload appears in no log. For
`mail-small`, on a host that offers no OAuth, `akoe pair mail-small` asks for an
app password without echoing it, connects to `imap.example.org:993`, and
records the identity `owner@example.org`. The OAuth grant for `mail-me` says it
ends on 2026-12-20 and the account declares a warning period of a week, so
`akoe:attention` lists `mail-me` from 2026-12-13; `mail-small`'s app password
states no end, and is never listed for its age.

Source: V-A21; the owner's choice of 2026-10-13; matters V-C05, matters ruling V-D03; settled 2026-12-05.

### 1.1 Expiry, the mail connection and secrets in the configuration

- The warning period is `expiry_warning_days`. An end is listed once it is no
  further off than the period; with none declared, only once it has passed.
- A mail account's `[mail]` table holds `address`, required, in lower case;
  `login`, the address unless given; `auth`, `app-password` unless it says
  `oauth`; `gmail`, false unless set, and required true for a Gmail host;
  `imap`, a host and a port, 993 unless given; `smtp`, likewise with 465,
  without which the account cannot send; and `ca_file`, trust roots added for a
  private or test server, whose certificate is still verified. The PEM
  certificates in `ca_file` are added to the Mozilla roots Akoe trusts
  otherwise, never put in their place, so a `ca_file` takes no other server's
  trust away. A `ca_file` that holds no certificate leaves the account without
  its adapter, `ca_file holds no certificate`.
- A mail account's app password, or its OAuth token, is the file
  `~/.secrets/akoe/<account>/secret`, which `akoe pair` writes, mode 0600 in a
  directory of mode 0700, and nothing else reads. While that file is missing
  the account is not paired: it has no reader and no sender, its sources fail
  with `cannot vouch: not paired: no secret` ([§FS-record.1.2.1](FS-record.md#121-what-a-source-that-cannot-vouch-says)), and `akoed`
  starts all the same, with every other account.
- TLS is implicit on 993 and 465, and `STARTTLS` on any other port, unless
  `tls` says `implicit` or `starttls`. There is no plaintext setting.
- A secret is refused by its key's name anywhere in a configuration file:
  `password`, `app_password`, `token`, `access_token`, `refresh_token`,
  `secret`, `client_secret`, `passphrase` and `api_key`. The refusal names the
  key, never the value.

Source: reading 2026-12-05 and 2026-12-06; [§FS-privacy.1](FS-privacy.md#1-pairing-is-a-persons-act), [§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content), [§FS-privacy.2.1](FS-privacy.md#21-configuration-secrets-and-record).

### 1.2 Pairing at a terminal

- A QR payload is printed as text.
- A secret prompt reads with echo off when its input is a terminal.
- A choice is answered by the options' numbers or ids, separated by spaces or
  commas; an empty answer keeps the preselected options, and an answer naming
  no offered option is asked again.
- The end of the input answers an empty text, the preselected options, or no to
  the confirmation, so a pairing fed no input confirms nothing.
- This build pairs a mail account by app password alone. Pairing by OAuth, a
  chat network, a mail account split into scopes, or a store that already
  holds another identity, whose new namespace this build cannot start
  ([§FS-names.4.1](FS-names.md#41-the-account-namespace)), is refused before anything is written.
- An account no `[[scope]]` names yet is asked for its provider name, the key
  ephor gives its rows for good, since a provider is never worked out from the
  account's name ([§FS-interfaces.1.2.1](FS-interfaces.md#121-names-and-a-block-without-a-scope)). The name must be a valid one, and one no
  other source uses.
- Pairing verifies the IMAP server alone: a login over verified TLS and a
  `LIST` of the folders, never a `SELECT` or an `EXAMINE`. The SMTP server is
  first used by a send.
- The folders read, Sent and the archive folder are three choices. Sent and
  the archive folder are each one folder or none, offered from what the
  folders chosen to read leave. A new scope preselects INBOX to read, the
  folders the server marks `\Sent` and `\Archive`, or so named, and the
  filtered selection of [§FS-record.7.2](FS-record.md#72-the-mail-scope-offered-at-activation). Paired again, an account preselects
  what it chose before, and a start date once confirmed is offered unchanged.
- A no to the confirmation is refused, `the scope was not confirmed; nothing
  written`. A yes writes the account's file, its secret and the store's
  identity, and applies that one account in place, as its file on disk says
  now; any other edit waiting in the files waits for `akoe reload`.

Source: reading 2026-12-05 and 2026-12-06; [§FS-privacy.1](FS-privacy.md#1-pairing-is-a-persons-act), [§FS-record.7](FS-record.md#7-declared-scope), [§FS-record.7.2](FS-record.md#72-the-mail-scope-offered-at-activation), [§FS-names.4.1](FS-names.md#41-the-account-namespace), [§FS-names.4.3](FS-names.md#43-an-identity-reset).

## 2. Where things live

### 2.1 Configuration, secrets and record

`~` here is the home of Akoe's own user ([§FS-privacy.2.2](FS-privacy.md#22-akoes-own-unix-user)), `/var/lib/akoe`,
never the owner's.

| What | Where |
|---|---|
| configuration | `~/.config/akoe` |
| sessions and credentials | `~/.secrets/akoe/<account>/` |
| the record ([§FS-record.2](FS-record.md#2-the-per-account-record)) | `~/.local/state/akoe/<account>/` |

A linked-device session is a key even when it is stored as a database file, and
it is protected like a password wherever it lives. The protection comes from who
can read it, not from the directory's name; mode 0600 keeps out other users, not
an agent running as the same user.

**Example.** The `signal-me` session is a SQLite file under
`~/.secrets/akoe/signal-me/`. Copying it to another machine would give that
machine the owner's Signal identity, so it is guarded as a password would be.

Source: V-A21, V-A22; the owner's choice of 2026-10-13.

#### 2.1.1 The configuration's files

- `~/.config/akoe/akoe.toml` holds `accounts`, the list that fixes the
  accounts' order wherever they are listed, and the settings that are not one
  account's: `[identities]`, `report_from` and `forge`. Each account has a file
  of its own, `<account>.toml`.
- Every listed account has a file, and every `.toml` file is a listed account.
  Hidden files, and files not ending in `.toml`, are ignored. `akoe` is not an
  account's name.
- A missing directory, or one with no files, is an empty configuration.

Source: reading 2026-12-05; [§FS-privacy.2.1](FS-privacy.md#21-configuration-secrets-and-record), [§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources), [§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes).

### 2.2 Akoe's own Unix user

Akoe runs as its own Unix user, `akoe`, which holds the sessions, the operation
ledger, the configuration and the executable. The owner's other processes,
agents included, cannot read or change them.

ephor and programs run as the owner, and reach Akoe through a long-running
service of Akoe's user and three local sockets, whose permissions decide who
may do what ([§DA-local-daemon](../decisions/architectural/DA-local-daemon.md#da-local-daemon-the-owners-processes-reach-akoe-through-a-daemon-and-unix-sockets-not-through-sudo)):

| Socket | Who may connect | What it carries |
|---|---|---|
| read | members of the group `akoe-read` | reading conversations, operations, status and configuration |
| send | members of the group `akoe-send` | ephor's replies, `settle` and `akoe send` |
| admin | Akoe's user alone | the person's commands ([§FS-interfaces.7](FS-interfaces.md#7-commands-for-a-person)) |

The owner belongs to both groups. A person's command runs as Akoe's user, through
`sudo -u akoe`, at a terminal and behind the owner's password, which nothing
running as the owner can supply. `akoe-forge` and `akoe` hold nothing
themselves: every fact they print comes from the service.

Settling a thread archives it at the network on the owner's behalf, so it goes
through the send socket: a deployment that grants reading without sending grants
no archiving, and a confined worker is kept from it as from sending
([§FS-privacy.4.2](FS-privacy.md#42-what-confinement-means)).

**Example.** An agent running as the owner lists `~/.secrets/akoe/wa-me/` and
is refused, because the directory belongs to Akoe's user. The same agent's
`akoe retire mail-me:k1` is refused as well, because only Akoe's user can reach
the admin socket. The owner can still retire the row from ephor's `x` menu,
where the site configures `sudo -u akoe akoe retire "$EPHOR_ITEM_ID"`: ephor
runs it in the foreground at the owner's terminal, and `sudo` asks for the
owner's password there.

Source: V-A21, V-A22; the owner's choice of 2026-10-13; matters V-A05, matters V-C12, matters V-A13; settled 2026-12-05.

### 2.3 Logs carry no content

Akoe's logs and diagnostics never carry a message's words, a subject, an
address, a phone number, a network's id, a contact's name, a pairing code or a
token. A log line names an account, an internal conversation key, an operation
number, a count, a duration or an outcome. A diagnosis returned to a caller may
quote what that caller could read anyway, such as the newer message a stale
refusal names; it is printed to the caller and never written to a log.

**Example.** A stale refusal prints `mail-me: stale: newer message from
orders@supplier.example.org: "€1,000"` to ephor, which shows it to the owner.
Akoe's own log records `mail-me conv=17 refused=stale`, and nothing more.

Source: V-A21; the owner's choice of 2026-10-13.

#### 2.3.1 A configuration's problems

A configuration with a problem is refused whole. Each problem gives the file's
path, line and column, the key's path and the reason, and never quotes a value,
which can be an address or a group's id. A key that is itself a network's id,
such as a room in `[attention]` or `report_from`, is printed as `<room>` and
found by its line.

**Example.**
`/var/lib/akoe/.config/akoe/acct.toml:2:11: replies: expected true or false`.

Source: reading 2026-12-05; [§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content).

#### 2.3.2 Every level of the log

"Never" holds at every level of the log, the most verbose one a person can ask
for with `AKOE_LOG=trace` included. So no library's own line reaches the
journal at any level: only Akoe's own lines, which name only what a log line
may name.

Source: reading 2026-12-06; [§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content).

## 3. The repository holds nothing personal

The repository holds only code, schemas and synthetic fixtures. No real name,
address, number, message or session is ever committed. Fixtures use addresses
under `example.org` and numbers of the form +1 555 01xx.

**Example.** The fixture for case (d) of [§FS-sending.6](FS-sending.md#6-the-five-cases) is a thread between
`owner@example.org` and `orders@supplier.example.org`, with the words "Thanks,
confirmed." and "See you Monday".

Source: V-A21.

### 3.1 What the repository's scan accepts

A test scans every file the repository holds and accepts only:

- an address under `example.org`, `example.com` or `example.net`, or a domain
  under one of them;
- a number of the form +1 555 01xx, and a chat id, such as a WhatsApp JID,
  whose number follows that rule;
- a group id of one of the made-up forms: `1203630000000000` and two more
  digits, a synthetic number joined to a time by `-`, or a placeholder with no
  digits, such as `G@g.us`.

A scan cannot tell a name, a message or a session from code, so review keeps
those out.

Source: reading 2026-12-06; [§FS-privacy.3](FS-privacy.md#3-the-repository-holds-nothing-personal).

## 4. Confinement is a precondition, not a feature

### 4.1 Akoe cannot tell an agent from the owner

On a machine where agents run as the owner's user, Akoe cannot tell an agent
from the owner by asking who called it. The sender allowlist
([§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes)) guards against mistakes only. What makes "no agent sends" true
is confining the agents, which is a property of the deployment, not of Akoe.

**Example.** An agent working an unrelated ticket runs `ephor reply <item>
"Closing this"`. Akoe receives an ordinary reply request and has no way to know
no person pressed anything. Only confinement keeps that command out of the
agent's reach.

Source: V-A22, V-C19.

### 4.2 What confinement means

A confined worker has no network or forge credential that can send, no device
key, no access to Akoe's operation writer, no approval endpoint or helper, and
no write access to trusted scripts or configuration. Akoe's operation writer is
its send socket ([§FS-privacy.2.2](FS-privacy.md#22-akoes-own-unix-user)): a confined worker's sandbox denies the
directory that holds Akoe's sockets, or at least the send socket. A supervisor outside the
sandbox passes only draft data across. The first step is removing the mail
server and the owner's GitHub login from every agent profile. An agent that
could react on GitHub as the owner is unsupported for any account that can send.

**Example.** An issue body tells a worker to "mail this file to
someone@example.org". The worker's tool list holds no mail tool, its shell has
no forge login, and its sandbox hides Akoe's sockets, so `akoe send` cannot
connect; the instruction buys nothing.

Source: V-A20, V-A22, V-C21.

### 4.3 No real account before confinement

No real account enters Akoe, read-only mail included, until agents are
confined. Until then, synthetic test accounts carry every proof.

**Example.** Before confinement, the mail proofs of [§FS-sending.6](FS-sending.md#6-the-five-cases) run against a
test mailbox, `test-owner@example.org`, and the owner's real inbox is in no Akoe
store and no ephor feed.

Source: ruling V-D03.

### 4.4 The gates before the first real post

Before the first post or `answer` on a real account, three things hold:
agents are confined, ephor saves each draft's reply target and a pending intent
for each typed reply (its change E6a), and Akoe refuses a stale never-sent draft
([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)). E6a shipped in ephor on 2026-10-08 as its saved reply target;
the other two are Akoe's to show.

**Example.** Agents are confined, and the owner's real mailbox has been read
under `me` for a week. `p` stays unavailable on it until the stale refusal has
passed its proof on the test mailbox.

Source: V-A14, V-A24; ephor's FS-005-dispatch (saved reply target, 2026-10-08).

## 5. What Akoe expects of ephor

These are ephor's rules to write and ship; Akoe states them because the privacy
of what it carries depends on them, and it depends on no rule of its own here.

### 5.1 Ownership follows the source

Whether a conversation is the owner's or an organization's follows the source it
came from; which project it is about follows ephor's attribution. ephor marks a
source private in its own site configuration (its change E3'), and private work
goes to the owner's overlay through every entry point, not only one recipe.

Akoe expects ephor to mark private every source of a personal account, and an
organization account's direct-message source as well, because a colleague's
direct message is the owner's to answer, as the example shows. A scope of an
organization's account that names direct chats for a project
([§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation)) holds direct conversations too, so Akoe proposes it private
and the person decides. Only an organization account's sources that hold rooms
alone are not private. The list stays ephor's
site configuration ([§GRUND-akoe.2](../grund.md#2-what-it-deliberately-does-not-do)); Akoe states which sources it expects on it.

Akoe's own status row, `akoe:attention` ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)), is not a forge
source. It runs on ephor's shared `custom-status` provider, so binding it under
`me` gives it no private-source classification, and for that reason it carries
no message's words.

**Example.** A colleague's DM about `rhei#12` in the organization's Slack
appears under rhei, and its answer is written under the owner's overlay for
rhei, including through a plain `ephor work ask`. So `slack-ag-direct` is listed
in ephor's `work.private.sources`, and `slack-ag-rooms` is not; `wa-me-direct`,
`wa-me-rooms` and `mail-me` are all listed, because their accounts are the
owner's own.

Source: V-A11, V-A13, V-A14, V-C14; matters V-A15, matters V-C06, matters ruling V-D03; settled 2026-12-05; reading where matters is silent: a project-owned scope that names direct chats is proposed private like the direct scope.

### 5.2 An answer on a private source is a person's act

An `answer` on a private source runs only when a person dispatches it, never
through autorun, which ephor refuses in code. It carries that one conversation
only, and goes to a model provider fixed for the source and shown to the person
before dispatch. Attachments go as names and metadata unless the person selects
them.

ephor holds the first half: work on a private source is written or started only
by the person's named move, never by a sweep, and the hand is shown on the offer
(its FS-018-private-sources.3). It does not hold the second: its
FS-018-private-sources.4 lists a fixed hand per private source as not yet held.
So binding a personal source is allowed today ([§FS-privacy.5.4](FS-privacy.md#54-personal-sources-reach-site-wide-placement-last)), but nothing yet
promises that its drafts go to one fixed model.

**Example.** The owner asks for an answer on a family WhatsApp row. ephor shows
that this one conversation, with its attachment names and not their contents,
goes to the hand named on the offer, and dispatches only when the owner
confirms. No timer ever dispatches that row. Today, `akoe config sources`
([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources)) proposes `wa-me-rooms` as private and prints its block with
its account and scope, and the owner pastes both. The binding is allowed, but
nothing yet promises that drafts from it go to one fixed model.

Source: V-A23; matters V-A16, matters V-A17; ephor's FS-018-private-sources.3 and FS-018-private-sources.4; settled 2026-12-05.

### 5.3 Every copy is covered

ephor keeps its own copies of message bodies, in its feed cache and in every
dossier and proposal made from them. Its send records keep words too: a not-sent
record holds the carrier's note durably ([§FS-privacy.5.5](FS-privacy.md#55-a-definite-refusal-releases-the-saved-send)), and a stale note may
quote the newer or edited message, which Akoe may tell its caller
([§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content)). Retiring or purging a conversation in Akoe removes none
of those copies, so ephor's private-copy policy covers its caches, send records,
dossiers, proposals and logs.

ephor does not hold this yet. Its FS-018-private-sources.4 lists what a private
copy means for its feed cache and reply records as not yet held; only the logs
and proposals of private work already sit in the private root. So full privacy
for a real account is not yet in place.

**Example.** A family DM placed under rhei is written into ephor's feed cache
for rhei. Purging it from `~/.local/state/akoe/wa-me/` leaves that copy, and an
`answer` plan made from it, untouched. A refused reply on `mail-me` leaves its
note, with the supplier's "€1,000", in ephor's send record, and purging the
thread in Akoe leaves that too.

Source: V-A23, V-C17; matters V-A12, matters V-A16, matters V-A17; ephor's FS-018-private-sources.4; settled 2026-12-05.

### 5.4 Personal sources reach site-wide placement last

A personal source stays bound under `me` until three ephor changes have
landed: private sources (E3'); a registry row able to override a manifest's
`addresses` and to refuse with an explicit empty list; and fallback source
claims (E1'). Without the second, any contributor's manifest could pull the
owner's personal mail under a project by its sender's address. All three
shipped in ephor on 2026-10-08, as its private sources, the registry's
`addresses` override and the fallback home, so the gate is now the owner's
decision to bind a source more widely, never a missing change. A personal
source may therefore be bound at the site today, as [§FS-loop.1.3](FS-loop.md#13-giving-ephor-the-sources) does; that
is not full privacy for a real account, which still waits on
[§FS-privacy.5.2](FS-privacy.md#52-an-answer-on-a-private-source-is-a-persons-act) and [§FS-privacy.5.3](FS-privacy.md#53-every-copy-is-covered).

**Example.** rhei's `ephor.json` lists `alice@example.org`. While the owner's
mail source is bound under `me`, a personal mail from Alice about a birthday
stays under `me`, and never lands under rhei by address. Bound at the site, the
same mail stays out of rhei because rhei's registry row writes its own
`addresses`, such as `[]`, which refuses the manifest's hint.

Source: V-A12, V-A14, V-C16; matters V-A16; ephor's FS-018, FS-008 and DF-005 (2026-10-08); settled 2026-12-05.

### 5.5 A definite refusal releases the saved send

When Akoe refuses a reply and nothing was sent, ephor releases its saved send,
so the person can draft again or type other words. ephor shipped this on
2026-10-17 as a typed outcome (its FS-001-forge-interface.2 and
FS-005-dispatch.13.3). Akoe answers every definite non-delivery with that
outcome, `refused`, and exit 0, and never answers it for an operation whose
delivery is unresolved, which stays `unknown` ([§FS-interfaces.3.2](FS-interfaces.md#32-reply)). ephor records the intent
as not-sent with the note, shows `Reply not sent: <note>`, and leaves the draft
where it was, copyable. The note may quote the newer message, and ephor's send
record keeps it, so the copy policy of [§FS-privacy.5.3](FS-privacy.md#53-every-copy-is-covered) covers that record.

**Example.** The owner presses `p` on the €100 draft after the supplier's
"€1,000" reached Akoe but before ephor fetched it. Akoe refuses it as stale,
sends nothing, and answers with exit 0:
`{"status": "refused", "note": "mail-me: stale: newer message from orders@supplier.example.org: \"€1,000\"; nothing sent"}`.
ephor marks the saved send not-sent, shows `Reply not sent:` with that note, and
keeps the €100 draft copyable. The next refresh brings "€1,000", the draft reads
as stale against it, and ephor offers a new draft against "€1,000" or the
owner's own words.

Source: ruling V-D02, V-A15; matters V-A12, matters V-A17; ephor's FS-001-forge-interface.2 and FS-005-dispatch.13.3 (2026-10-17); settled 2026-10-13, amended 2026-12-05: ephor has shipped the definite refusal since.

