# FS-loop: a conversation goes round ephor's loop and its answer comes back through akoe

One conversation, followed from the network into ephor's feed and its answer
back out, naming which side does each step. This is the whole of
[§GRUND-akoe.1](../grund.md#1-what-it-removes) told as one story, so that the parts built separately are judged
against it, and an end-to-end test plays it against the ephor Akoe pins. Every
ephor behavior named here has shipped, so the loop needs no ephor change; the
three changes [§FS-loop.7](FS-loop.md#7-what-akoe-may-ask-of-ephor-later) names would help later, and no step relies on them.

## 1. Setting up

### 1.1 Installing Akoe

Installing Akoe creates its user `akoe`, the groups `akoe-read` and
`akoe-send`, and the service that holds every account ([§FS-privacy.2.2](FS-privacy.md#22-akoes-own-unix-user)). The
package cannot know who the owner is, so the install's last step puts the
owner in both groups by hand, and the owner has them from their next login
(reading 2026-12-07). Nothing is paired yet, and no real account is paired
before agents are confined ([§FS-privacy.4.3](FS-privacy.md#43-no-real-account-before-confinement)).

**Example.** After the install and `usermod -aG akoe-read,akoe-send owner`,
`id` in the owner's next login lists `akoe-read` and `akoe-send`, and
`akoe status` run there prints an empty account list, as indented JSON
([§FS-interfaces.7.1](FS-interfaces.md#71-what-a-persons-command-prints)):

```json
{
  "accounts": []
}
```

Source: V-A21, V-A22; settled 2026-10-13; reading 2026-12-07.

### 1.2 Pairing an account and choosing its scope

The person pairs each account at a terminal ([§FS-privacy.1](FS-privacy.md#1-pairing-is-a-persons-act)), choosing its scope
from choices that say what they leave out ([§FS-record.7](FS-record.md#7-declared-scope)), and lists the owner's
identities ([§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine)). For a chat account the person also chooses each
room's attention, offered `addressed` first with what it leaves out, and may
exclude a direct chat by name ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)). Nothing is left out until the
person chooses it. `akoe config show` then says what the account reads, with
every room seen and its attention, and what its network cannot report
([§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)).

**Example.** The owner runs `sudo -u akoe akoe pair mail-me` on 2026-10-05 for
the test mailbox `owner@example.org`. Pairing offers "from 2026-09-05: mail from
people you have written to, plus mail to you that is not list or bulk mail"
first ([§FS-record.7.2](FS-record.md#72-the-mail-scope-offered-at-activation)), and "all delivered mail, from the beginning" beside it,
each saying what it leaves out. For the test mailbox the owner confirms all
delivered mail, the synthetic proof's scope, and `akoe config show` reports
`mail-me: owner@example.org, all delivered mail from the beginning, archive
folder Archive, and Sent; no edits, deletions not reported`. Pairing `wa-me` then shows that with
`addressed` a family group's unaddressed "Are you coming Sunday?" would be left
out. The owner sets that group to `all`, and excludes a delivery bot's chat by
name.

Source: V-A16, V-A21; matters V-A03, matters V-A04; settled 2026-10-13 and 2026-12-05.

### 1.3 Giving ephor the sources

`akoe config sources` prints one block per source ([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources)). The owner
adds them, unchanged, to the site `sources` of ephor's `status.json`, so ephor
asks each one once per refresh and its own attribution places the rows. Beside
the blocks it proposes the rest: the private list, the `me` row's fallback,
Akoe's own status block, and the rooms each account has seen, spelled as a
registry row claims them. The owner pastes what they accept into `status.json`
and the registry, and it stays ephor's configuration, which Akoe never writes:

- the sources whose work stays the owner's are listed in ephor's
  `work.private.sources`, with the root that work goes to: every personal
  account's source, and an organization account's direct-message source such
  as `slack-ag-direct`, but never an organization's room source
  ([§FS-privacy.5.1](FS-privacy.md#51-ownership-follows-the-source));
- a registry row claims a venue by its exact room ([§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)), a
  correspondent by the author's address ([§FS-names.4.4](FS-names.md#44-an-author-is-reported-by-address)), or a whole source as
  its fallback home;
- a personal source is the fallback of the owner's own `me` row and of nothing
  else until the owner decides otherwise ([§FS-privacy.5.4](FS-privacy.md#54-personal-sources-reach-site-wide-placement-last));
- an organization account's direct source is proposed as a fallback of `me`
  too, so a colleague's direct message that names no project lands under `me`
  ([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources));
- the `me` project binds one `custom-status` source that runs `akoe attention`
  with `format: "answer"`, under `me` and never in the site `sources`, so Akoe's
  own troubles land under `me` and can ask for the owner ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row));
- a site may add an action to the menu `x` opens on ephor's overview that
  retires a row in Akoe
  ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act), [§FS-loop.3.4](FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)), such as `{"icon": "r", "description": "retire in Akoe",
  "command": "sudo -u akoe akoe retire \"$EPHOR_ITEM_ID\"", "cwd": "root",
  "confirm": true, "when": {"kinds": ["msg"], "sources": ["mail-me",
  "wa-me-direct"]}}`. It runs `akoe retire` through `sudo -u akoe`, behind
  the owner's password as at a terminal, never over the send socket:
  retirement is a person's act, and there an agent running as the owner could
  retire rows too ([§FS-privacy.2.2](FS-privacy.md#22-akoes-own-unix-user)). ephor requires the `icon`: without one it refuses the
  whole `status.json`, and every ephor command fails until it is added
  (reading 2026-12-07). From the command line the same entry runs as
  `ephor actions run "retire in Akoe" --item <row> --yes`, `--yes` being the
  confirmation the menu asks with a second key. It is not ephor's own `ephor
  work retire`, which refuses a conversation, and `m` still only clears the row
  from the overview's unread view.

No row lists the owner's own address: every conversation the owner spoke in
would match it.

**Example.** The owner pastes `{"provider": "mail-me", "command":
"/usr/bin/akoe-forge", "account": "mail-me", "scope": "all",
"timeout_seconds": 60}` into
`sources`. From the printer's proposal they paste `"mail-me"` into
`work.private.sources` with the root `~/me/private/{org}/{project}`, give the
`me` row of the registry `"fallback_sources": ["mail-me"]`, and add
`{"provider": "custom-status", "command": "akoe attention", "format":
"answer"}` to the providers of `me` in `status.json`. A supplier row claims
`orders@supplier.example.org`.

Source: V-A10, V-A11, V-A12, V-A13; matters V-A05, matters V-A14, matters V-A16, matters V-C05, matters V-C06, matters ruling V-D03; ephor's FS-008, FS-018 and DF-005 (2026-10-08), and FS-004-quick-actions.3; settled 2026-10-13 and 2026-12-05; decided 2026-12-06 (owner-delegated): the `x` action retires through `sudo -u akoe`, because retirement is a person's act ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)) and over `send.sock` an agent running as the owner could retire rows; reading 2026-12-07: the `icon` and the command-line spelling, from ephor at the pin, whose `src/feed/config.rs` `RawAction` has no default for `icon` and whose `src/commands.rs` `actions_run` asks a confirmed entry for `--yes`.

## 2. A conversation reaches the feed

`ephor refresh` probes `akoe-forge capabilities`, then runs `akoe-forge
messages` for each source. Akoe vouches for the account, by a read that
completes now or by a keeper's lease ([§FS-record.1.2](FS-record.md#12-the-read-is-the-observation), [§FS-record.3.2](FS-record.md#32-the-vouching-lease)), and
answers every unit in scope (each native thread, and each episode or exchange of
a stream), whole over its members ([§FS-interfaces.3.1](FS-interfaces.md#31-messages), [§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes),
[§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). ephor keys each row `<provider>:<id>`, places it by room,
author or fallback, and shows it waiting while its last message is someone
else's and the owner has not reacted to it, or while a task on it is open.

**Example.** The supplier writes "Can you confirm order 12?". The next refresh
reads it from the server, Akoe answers it as conversation `k1` with a reply
descriptor at generation 1, and ephor shows `mail-me:k1`, "Order 12", under the
supplier's project, waiting on the owner.

Source: V-A04, V-A05, V-A06, V-A10; matters V-A01, matters V-C08; ephor's FS-001-forge-interface (2026-10-08); amended 2026-12-05, because a stream is now reported as successive units.

### 2.1 When a source cannot vouch

A source that cannot vouch fails as a whole, with one line naming the account and
the cause. ephor keeps its last rows, marked stale, so a failure never reads as
"nothing new". When Akoe's service is not running at all, the line says so in
the words ephor reads as unreachable.

**Example.** The mail server refuses logins for an hour. Every refresh in that
hour shows `mail-me` failed with `mail-me: read failed: authentication refused`,
and `mail-me:k1` stays in the feed marked stale.

Source: V-A05; ephor's FS-001-forge-interface (2026-10-08).

## 3. An answer goes back

### 3.1 Drafting is ephor's

ephor drafts an answer as work on the row, from what the row showed, and binds
the draft to the thread and its reply descriptor. Akoe takes no part: it sees
neither the draft nor the work, and a private source's answer runs only when a
person starts it ([§FS-privacy.5.2](FS-privacy.md#52-an-answer-on-a-private-source-is-a-persons-act)).

**Example.** The owner starts an answer on `mail-me:k1`. Its plan runs under
`~/me/private/…`, and the draft "Thanks, confirmed." is bound to generation 1.

Source: V-A11, V-A23.

### 3.2 Posting

The owner presses `p` on the draft. ephor checks the draft against what its last
refresh showed and refuses a stale one itself, saves the send it is about to
make, and runs `akoe-forge reply` with the draft's descriptor and words. Akoe
admits it ([§FS-sending.5](FS-sending.md#5-admission)), attempts it once ([§FS-sending.2](FS-sending.md#2-one-attempt-three-outcomes)), and answers the
outcome ([§FS-interfaces.3.2](FS-interfaces.md#32-reply)). On `accepted`, ephor confirms the saved send and
retires the draft. On `refused`, ephor ends the saved send as not sent and keeps
the draft ([§FS-privacy.5.5](FS-privacy.md#55-a-definite-refusal-releases-the-saved-send)); on `unknown`, it holds the send ([§FS-loop.4](FS-loop.md#4-when-a-send-is-unknown)).

**Example.** `p` on "Thanks, confirmed." becomes operation 7 on `mail-me`,
addressed as Reply All ([§FS-sending.11](FS-sending.md#11-a-mail-reply-is-addressed-and-filed-as-a-mail-client-would)). The SMTP server accepts it, the thread
moves to generation 2, `akoe-forge` prints `{"status": "accepted"}`, and ephor
prints that the reply was posted.

Source: V-A08, V-A15, ruling V-D02; matters V-A12; ephor's FS-005-dispatch (2026-10-08) and FS-005-dispatch.13.3 (2026-10-17); settled 2026-12-05.

### 3.3 The answer comes back as the owner's

The next refresh reads the sent copy and reports it as the owner's, so the row
stops waiting. Akoe knows the copy as operation 7's message, by the id it set,
and does not move the generation again ([§FS-sending.4](FS-sending.md#4-the-thread-generation)).

**Example.** The refresh after the post reports "Thanks, confirmed." with `mine:
true` as the last message of `mail-me:k1`, and ephor no longer shows the row
waiting. The descriptor still says generation 2.

Source: V-A02, V-A08.

### 3.4 An answered conversation stays until a person retires it

In ephor, a reported conversation that is not waiting never finishes, so no age
limit takes it out of the feed. ephor's overview, the feed itself, opens on
unread rows: there an answered row shows once, marked `*`, until the reader
marks it with `m`, and then stays hidden until the conversation moves again. The
overview's all-items view and `ephor feed` list it for as long as Akoe reports
it. Marking every row done clears a flood, but it also hides the waiting rows
inside it. `ephor tui` opens by default on the Waiting screen instead, whose New
section lists every unfinished matter with no work laid on it and no dismissal
standing, read or not: an answered unit stays there until work is laid on it or
the reader dismisses it with `x` and a reason, and the dismissal lifts when the
unit moves.

ephor retires no conversation work on its own, and `ephor work retire` refuses
an Akoe row. The action takes only issue and pull-request matters whose forge
says they are over, and at the ephor Akoe pins an out-of-process forge such as
`akoe-forge` cannot be asked that, so the refusal comes from its `forge` guard:
`the forge for mail-me cannot say whether mail-me:k1 is over`. A
conversation leaves ephor's views only when it leaves Akoe's answer: when a
person retires it ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)), at a terminal or from the `x` action of
[§FS-loop.1.3](FS-loop.md#13-giving-ephor-the-sources), or narrows the declared scope, a room set to `none` or a
conversation excluded by name ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)); or, for mail, when its thread is
deleted from the server or moved out of the folders the scope reads
([§FS-record.1.1](FS-record.md#11-no-listener-and-no-body-store), [§FS-record.6.3](FS-record.md#63-what-a-network-cannot-report-is-stated)). Its row then leaves the feed and the overview, and the
work rows beneath it go with it. The plans laid on it stay on ephor's work
board, and while a ticket of one is parked at a gate or its run is live, also
under Waiting's "Waiting on you" or "Running", without the matter it was about,
because those sections read every work root whatever the feed holds.

**Example.** After "Thanks, confirmed." comes back as the owner's
([§FS-loop.3.3](FS-loop.md#33-the-answer-comes-back-as-the-owners)), the overview's unread view shows `mail-me:k1` once, marked `*`.
The owner presses `m` and it leaves that view, while the all-items view and
`ephor feed` still list it. An answered WhatsApp episode,
`wa-me-direct:15550142@s.whatsapp.net~3`, goes the same way: its close moves no
row ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)). Answered on the phone, with no work laid on it, it also
stays in Waiting's New until the owner dismisses it with `x`. A week later the
owner runs `sudo -u akoe akoe retire mail-me:k1`. The next refresh lists
`mail-me:k1` nowhere; the answer plan laid on it, neither parked at a gate nor
running, shows only on ephor's work board, and `ephor work retire` on it is
refused by the `forge` guard, because ephor cannot ask `akoe-forge` whether
`mail-me:k1` is over.

Source: matters V-C07, matters V-C01, matters V-A05; ephor's FS-003-feed-categories.2, FS-005-dispatch.36.1 and 36.6, FS-019-waiting.1.1, FS-019-waiting.1.2, FS-019-waiting.1.3, FS-019-waiting.5 and FS-019-waiting.7.4, and its `src/feed/providers/mod.rs` `closure` (2026-12-05); settled 2026-12-05. matters V-C01's "refused because the matter is a conversation" is ephor's specified scope for the action; the sentence ephor prints for an Akoe row is the `forge` guard's, and the work of a row Akoe stopped reporting also shows on the Waiting screen while gated or running, which V-C01's "only on the work board" did not weigh.

## 4. When a send is unknown

When an attempt may have reached the network with no acknowledgement, Akoe
answers `{"status": "unknown"}` with a note naming the operation. ephor holds its
saved send and Akoe blocks the thread ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)); neither sends anything on
that thread until a person looks at the network and records what they found, in
Akoe first and then in ephor, as ephor's own resolution asks:

- `sudo -u akoe akoe resolve <account> <operation> sent|not-sent` settles
  Akoe's operation;
- `ephor reply <row> --resolve sent|not-sent` settles ephor's saved send.

The words are the same in both. The order matters because ephor tells Akoe
nothing when a person resolves there: Akoe cannot see a resolution made only in
ephor, and its ledger blocks the thread until the operation is resolved in Akoe.
While it is not, `akoe:attention` under `me` lists the operation with Akoe's
resolve command and the ephor row, and asks for the owner ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)),
whether or not ephor's saved send was resolved. Once the send is resolved in
ephor alone, that row is the only thing still asking, so the thread is never
left blocked with nothing asking.

**Example.** `p` on "See you Monday" times out after the final `.` of the SMTP
session. Akoe records operation 10, which came through `akoe-forge reply`, as
`unknown`, and ephor shows `mail-me: operation 10 may have reached the network;
resolve it with akoe resolve` and holds its saved send. Under `me`, the
`akoe:attention` row asks for the owner, naming operation 10, `sudo -u akoe akoe
resolve mail-me 10 sent|not-sent` and `mail-me:k1`. Had someone resolved the
send in ephor alone, Akoe would see what it saw before: the next reply on
`mail-me:k1` would be refused naming operation 10, and `akoe:attention` would
still list it. The owner finds the mail in the supplier's reply quote, runs
`sudo -u akoe akoe resolve mail-me 10 sent` and then `ephor reply mail-me:k1
--resolve sent`. The next refresh shows no `akoe:attention` row, and the next
draft on the thread posts normally.

Source: V-A01, V-A08; matters V-C05, matters V-C13, matters ruling V-D03; ephor's FS-005-dispatch (`--resolve`, 2026-10-08) and FS-005-dispatch.13 (resolve at the forge first); settled 2026-10-13, amended 2026-12-05, because Akoe cannot see a resolution made only in ephor.

### 4.1 The next reply after a resolution in ephor alone

At the ephor Akoe is pinned to, ephor itself refuses another reply on a
descriptor whose send it has confirmed: `The confirmed reply descriptor is
unchanged; refresh before an intentional repeat`, with no call to
`akoe-forge`. An `unknown`
operation moves no descriptor, so after a resolution in ephor alone the next
draft on `mail-me:k1` reaches Akoe only once the thread has moved, as with the
supplier's next mail, and Akoe then refuses it with `mail-me: blocked:
operation 10 may have been accepted; nothing sent`. Until then ephor's own
refusal is what the person sees, and `akoe:attention` still asks.

Source: reading 2026-12-06; [§FS-loop.4](FS-loop.md#4-when-a-send-is-unknown), [§FS-sending.5.2](FS-sending.md#52-a-blocked-thread-admits-nothing); ephor at 2a23f22a3a.

## 5. Other turns the loop can take

| What happens | ephor | Akoe | The person |
|---|---|---|---|
| ephor's timeout ends `akoe-forge` during the attempt | keeps the saved send, and offers it again | finishes the attempt and records its outcome | presses `p` again, and gets that outcome; nothing is sent twice ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)) |
| a message arrived that ephor has fetched | refuses the draft as stale, shows what moved, offers a new draft | is not called | drafts again or types other words |
| a message arrived that only Akoe has seen | ends the saved send as not sent, shows `Reply not sent: <note>`, and keeps the draft | answers `refused`, naming the message ([§FS-sending.5.3](FS-sending.md#53-a-stale-never-sent-draft-is-refused)) | drafts again or types other words |
| the network refuses the message | ends the saved send as not sent, and keeps the draft | records `rejected` and answers `refused` | as above |
| the keeper has lost its lease | ends a refused send as not sent, and keeps the draft | answers a replay of an admitted operation with its recorded outcome, and refuses anything new with `cannot vouch it has seen the newest messages; nothing sent` ([§FS-sending.5.6](FS-sending.md#56-a-keeper-without-its-lease-admits-nothing-new)) | posts again once the source vouches |
| Akoe's service is down | shows the source unreachable and keeps the saved send | admits nothing | presses `p` once it is back, and the send goes out then |
| the source's block was changed | refuses to recover the saved send | is not called | puts the block back as `akoe config sources` prints it ([§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources)) |
| the owner renamed a source's provider | keys every row under the new name, so the drafts, done marks and saved sends on the old keys, and the fallback claim and private listing that name the old provider, no longer reach those rows | is not called | puts the name back as `akoe config sources` prints it ([§FS-interfaces.1.2](FS-interfaces.md#12-each-source-has-its-own-block)) |
| Akoe was restored from a copy | holds the saved send | answers a replay of an operation in the restored ledger with its recorded outcome, and anything new `unknown`, naming the copy ([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act)) | checks what was sent since the copy, resolves the held send in ephor, then releases the account |
| the reader presses `s` on a mail row of an ordinary IMAP account whose scope reads its archive folder | sends `settle` with the row's id, and on `{}` writes the done mark `m` writes | moves the thread to the archive folder, answers `{}`, and keeps reporting it ([§FS-interfaces.3.3](FS-interfaces.md#33-settle)) | sees the row cleared; a later reply brings it back |
| the reader presses `s` on a chat row, on a Gmail row until settle is proved on a Gmail test account, or on mail whose scope reads no archive folder or whose server offers no `MOVE` | shows the refusal | refuses with a diagnosis and a non-zero exit, and changes nothing in its store | presses `m` to clear the row, or excludes the chat from scope to stop it |

**Example.** The owner presses `p`, and the SMTP server takes 40 seconds to
accept; ephor's timeout is 30. ephor reports the call failed and keeps the saved
send. Akoe records operation 7 `accepted` at second 40. The owner presses `p`
again, and Akoe answers operation 7's acceptance without opening a session.
Later, `s` on `mail-me:k1` moves the thread to Archive and clears the row, and
the supplier's next reply brings it back. `s` on a delivery bot's chat on
`wa-me-direct` is refused, naming the account, and `m` clears today's row.

Source: V-A01, V-A08, V-A15, ruling V-D02; matters V-A12, matters V-A13, matters V-A16, matters V-A17, matters V-C04, matters V-C12; ephor's FS-001-forge-interface (reply reconciliation, 2026-10-08), DF-004-settle-at-the-source (2026-10-08) and FS-005-dispatch.13.3 (2026-10-17); settled 2026-10-13, amended 2026-12-05, because ephor now ends a send its carrier refused.

### 5.1 Where a renamed provider's rows go

No fallback claim names a renamed provider, so its rows that no room or author
places are placed in no project: `ephor feed --unattributed` lists them, and no
project's feed does, until the name is put back.

Source: reading 2026-12-06; [§FS-loop.5](FS-loop.md#5-other-turns-the-loop-can-take), [§FS-interfaces.2.3](FS-interfaces.md#23-a-budget-of-about-ten-sources); ephor at 2a23f22a3a.

## 6. Programs go round without ephor

A program does not use ephor's feed. It sends with `akoe send` under its own
key, waits with `akoe wait`, reads with `akoe thread`, answers inside the
conversation with `akoe send --reply-to`, and checks an outcome with `akoe
operation` ([§FS-interfaces.4](FS-interfaces.md#4-the-command-line-for-programs)). It keeps its own records and decides by exit code,
so an `unknown` never reads as sent. An `unknown` from a program's `akoe send`
is listed in `akoe:attention` as well, with no ephor row, so the owner is asked
although no ephor send exists ([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)). An `unknown` that a restore's hold
answers records no operation, and the row lists the account's hold instead
([§FS-record.2.3](FS-record.md#23-backup-is-a-persons-act)). If the program's account is
also an ephor source, its conversations appear in the feed like any other, and
its `replies` setting decides whether ephor may answer them ([§FS-sending.8](FS-sending.md#8-the-sender-allowlist-guards-against-mistakes)).

**Example.** crop-warden's program state sends lead 12's first mail with key
`lead-12-outreach-1` and stores the conversation `k9`. Each morning it runs
`akoe wait --account mail-sourcing --after <cursor>`. When it exits 0 naming
`k9`, the program reads the supplier's reply with `akoe thread`, and a person
approves the follow-up, which goes out with `--reply-to` and key
`lead-12-outreach-2`. Had that send exited 6, the program would hold lead 12 for
a person, and `akoe:attention` would list its operation under `me`, with no
ephor row.

Source: V-A17, V-A18, V-A19; matters ruling V-D03; settled 2026-10-13 and 2026-12-05.

## 7. What Akoe may ask of ephor later

Every step above runs on ephor as it ships, for mail and for streams alike.
Three ephor changes would help later. They keep the 2026-12-05 verdict's
names, E1 to E3, and are not the founding verdict's E1' and E3', which have
shipped ([§FS-privacy.5.4](FS-privacy.md#54-personal-sources-reach-site-wide-placement-last)). Akoe proposes E1 and E3 to ephor, and E2 only once E1
exists ([§FS-loop.7.2](FS-loop.md#72-e2-finality-on-a-conversation-proposed-only-after-e1)); it assumes none of them: until ephor defines one, nothing
in the loop depends on it. ephor skips a key it does not know, so a field Akoe
sends early changes nothing in the feed; that shows the field is safe to send,
not that it does anything.

**Example.** A message Akoe sends with `edited: true` shows in ephor exactly as
one sent without it.

Source: matters V-A17, matters V-C03, matters ruling V-D01; settled 2026-12-05.

### 7.1 E1: a message shown as context

ephor could show a message in a unit as context: shown, but read for neither
placement nor waiting, with what a draft does with it defined. It is first
useful on streams. Until ephor ships it, an episode carries only its own
messages, and nothing from the unit before it is copied in ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)),
because a copied message with an open task would make the new unit wait on it.

**Example.** On day 90, Ana's "So, did you check?" opens `~4`, which holds only
that message and what follows it. The owner's "I will check tomorrow" stays in
`~3`, in `akoe thread` and on the phone.

Source: matters V-A10, matters V-A17; settled 2026-12-05.

### 7.2 E2: finality on a conversation, proposed only after E1

E2 would let ephor treat a unit that closed naturally as finished, through a
`terminal` on the conversation. Only the natural close of [§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes) would
earn it: the owner's last word or reaction, no open native task, and quiet Akoe
vouches for. It is proposed to ephor only after E1 exists, and Akoe sends no
conversation `terminal` until ephor defines it. E1 comes first for E2 alone;
episodes and exchanges need neither. Until then a closed unit stays in the
overview's all-items view and in `ephor feed`; the reader clears it from the
overview's unread view with one `m`, and, if no work was laid on it, from
Waiting's New with `x` and a reason ([§FS-loop.3.4](FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)).

- The old unit's words are lost to the next one by the episode cut, not by E2:
  with or without E2, the next unit's dossier lacks the closed unit's words.
- E2's own cost would be taking a closed unit that has no ephor work open on it
  out of the all-items view and `ephor feed`; open work keeps a finished item in
  Recent (ephor's FS-003-feed-categories.2). Without E1, the owner's last words
  would then leave every ephor view, which is why E2 waits for E1.
- E2 would give a closed unit a second way out of ephor's views, beside a
  person's retirement ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act), [§FS-loop.3.4](FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)). Waiting for E1 keeps
  leaving ephor's views the person's act, since ephor retires nothing on its
  own, until the closing turn can be carried forward.
- ephor reads `terminal` today only from a monitor's matter and from a
  custom-status answer, never from a conversation.
- A finished item in ephor never needs a response. One that would have needed
  one keeps only an "answer missing" loose end, which holds it in Recent for
  ephor's recency window, 7 days by default, never marked `!`, and then it
  leaves.

When E2 is proposed, it carries four conditions, the last because of that loose
end:

1. a later edit, deletion, reopened native task or removed answering reaction
   makes the unit not terminal again;
2. a forced freeze, a scope change included, never earns `terminal`;
3. ephor reads the field throughout its finality path;
4. the "answer missing" loose end is recency-bound news, never a response owed.

**Example.** Ana asks the owner to check something, and the owner answers "I
will check tomorrow". No task is open and the quiet passes, so `~3` closes. On
day 90 "So, did you check?" opens `~4`, whose dossier lacks "I will check
tomorrow" with or without E2. Today `~3` stays in the all-items view and
`ephor feed` until the owner retires it, and one `m` clears it from the
overview's unread view. With E2 and no E1, and no work open on it, it would
leave both when it closed, and the promise would remain only in `akoe thread`
and on the phone.

Source: matters V-C01, matters V-C11, matters V-C14, matters V-A05, matters V-A17, matters ruling V-D01; ephor's FS-003-feed-categories.2 and FS-003-feed-categories.3 (2026-12-05); settled 2026-12-05.

### 7.3 E3: edits and deletions as fields

ephor could read structured edit and deletion fields on a message. They are
first useful with the first adapter that sees edits. Until ephor reads them, an
edited message is reported with its newest words at its original time and no
marker in its text, and a deleted one with the network's deletion text or a
neutral placeholder, never its words. Akoe already carries `edited` and
`deleted` beside them ([§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones)), which ephor skips today.

**Example.** Ana edits "€100" to "€1,000". ephor shows "€1,000" at the
message's original time with no "[edited]" prefix, so a drafted answer never
quotes words Ana did not write.

Source: matters V-A08, matters V-A17; settled 2026-12-05.
