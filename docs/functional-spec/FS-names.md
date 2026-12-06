# FS-names: a conversation's id never changes, a room names a venue, and the owner is one person across accounts

How Akoe names conversations, rooms, accounts and the owner. ephor keys a row
as `<provider>:<conversation id>` and hangs its drafts and work on that key, so a
conversation reported under a new id loses its draft from view. Stable
conversations are what [§GRUND-akoe.1](../grund.md#1-what-it-removes) promises.

## 1. Conversation ids

### 1.1 Network-native where that is enough

A conversation's id is built from the network's own identifiers where those are
enough. A venue has one of two shapes. A native thread is one conversation,
however long it runs, and is never cut. A stream, a venue's endless sequence of
messages outside any native thread, keeps the network's id as its stream id and
is reported as a series of units, each a conversation keyed `<stream id>~<n>`:
episodes ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)), or exchanges in a room read with
`addressed` ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)).

| Network | Native thread: one conversation | Stream: reported as units |
|---|---|---|
| WhatsApp | none | each chat or group, by its JID, with its LID and phone forms as aliases |
| Signal | none | each one-to-one chat, by service identity, never a phone number; each group, by group id |
| Slack | each thread, in a channel, a group DM or a one-to-one direct conversation | the top level of a channel, of a group DM, and of a one-to-one direct conversation |
| Discord | each thread | a channel's top level |
| Matrix | each thread in a room (`!room:server/<thread root event id>`) | a one-to-one direct room or a room's main timeline (`!room:server`) |
| Mail | each thread, by an issued id ([§FS-names.1.2](FS-names.md#12-issued-for-generic-mail)) | none |

A stream's aliases, its generation ([§FS-sending.4](FS-sending.md#4-the-thread-generation)) and the blocking by an
`unknown` operation ([§FS-sending.3](FS-sending.md#3-unknown-blocks-the-thread)) belong to the physical stream, never to one
of its units. The account is not part of the id: the source's provider name
already names it. A Matrix room's alias, such as `#suppliers:example.org`, can
be moved to another room, so it is never part of an id.

**Example.** Ana's WhatsApp chat, +1 555 0142, is stream
`15550142@s.whatsapp.net`, reported as rows
`wa-me-direct:15550142@s.whatsapp.net~1`,
`wa-me-direct:15550142@s.whatsapp.net~2`, and so on. When the network later reveals
Ana's LID, it joins the stream as an alias, and every unit keeps its key.

Source: V-A06, V-C10; matters V-A01, matters V-A02, matters V-A14, matters V-A17; settled 2026-10-13, amended 2026-12-05: a stream is reported as issued units, because an endless chat needs a stable key for each successive subject.

### 1.2 Issued for generic mail

For mail without a usable server thread id, Akoe issues an opaque id over the
messages' `Message-ID`, `References` and `In-Reply-To` headers, and keeps it in
the record ([§FS-record.2.2](FS-record.md#22-record-and-cache)).

**Example.** A supplier's first mail to `owner@example.org` arrives with
`Message-ID: <a1@supplier.example.org>` and no references. Akoe issues `k1`,
and ephor shows row `mail-me:k1`.

Source: V-A04, V-A06.

### 1.3 An issued id never changes

An id, once reported, is never taken back or changed, except by a deliberate
decision such as an identity reset ([§FS-names.4.3](FS-names.md#43-an-identity-reset)). When later evidence reveals another
form of the same conversation, such as an older parent message or another form
of a contact's address, that form joins the id as an alias.

A unit's key `<stream id>~<n>` is an issued id like any other: its ordinal is
recorded ([§FS-record.2.2](FS-record.md#22-record-and-cache)), never changes and is never reused, and a newly revealed
form of the stream's contact or venue joins the whole stream as an alias. No key
is migrated silently: moving a key already reported for a whole venue to the
`~<n>` form, or to any other id, is such a decision, and it costs the drafts on
the old row what an identity reset costs.

**Example.** Mail C arrives citing only B, and Akoe issues `k1`. Later B
arrives citing an older A. A and B join `k1`; the row stays `mail-me:k1`, with
its draft.

**Example.** Ana's LID is revealed while `~4` of her chat is open. It joins
stream `15550142@s.whatsapp.net`, and `~1` to `~4` keep their keys.

Source: V-A04, V-A06; matters V-A01, matters V-A17; amended 2026-12-05 because a stream's successive units need keys that stay stable, so a key moves only by a deliberate decision and never silently.

### 1.4 Merged threads keep both ids

When late evidence shows that two conversations with issued ids are one thread,
both ids stay and both rows keep being reported. Akoe retires neither, because
it cannot see which row holds a draft. From the merge on, both rows report the
whole thread, every message of both, with the same reply descriptor and the same
generation, and a new message appears in both. The merge advances that
generation ([§FS-sending.4](FS-sending.md#4-the-thread-generation)), because each row now shows messages a draft on it
never saw, so a draft made on either row before the merge is refused as stale,
naming the merge. A draft on either row is judged against that one generation,
so the two rows cannot send the same thing twice.

A merge asks nothing of the person, so no feed row shows it. `akoe thread` on
either id names the other and when the merge was found
([§FS-interfaces.4.2](FS-interfaces.md#42-akoe-thread)), and the diagnostics record it. The `akoe:attention` row
([§FS-interfaces.8](FS-interfaces.md#8-akoes-own-troubles-reach-the-feed-as-one-status-row)) carries no merge entry, and a merge never creates or keeps
that row.

**Example.** Rows `mail-me:k3` and `mail-me:k4` were issued for two mails that a
later reply shows to be one thread. Both rows stay in ephor, each with all three
mails, and a draft on either is not stranded. "Thanks, confirmed." posted from
`k3` is accepted; the same words posted from `k4` find that operation and send
nothing. `akoe thread --account mail-me k3` names `k4`, and `akoe:attention`
says nothing about it.

Source: V-A27, matters ruling V-D03; settled 2026-10-13 and 2026-12-05; reading where matters is silent: a merge advances the merged thread's generation, and a stale refusal names it.

### 1.5 A stream is cut into episodes

A stream is reported as a series of episodes, each a conversation with its own
issued key `<stream id>~<n>`, unless its room is read with `addressed`
([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)). A native thread is never cut.

- The stream's first message opens `~1`, and the first message after a close
  opens the next episode, whoever writes it.
- An episode closes when three things hold: one of the owner's identities
  ([§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine)) had the last word, by a message or by a reaction on the last
  message; no native task in the episode is open; and a quiet period has passed
  since that last word, 12 hours unless the account sets another, as far as
  Akoe can vouch. So a closed episode carries no open task.
- Akoe vouches for quiet up to a keeper's catch-up frontier under its lease
  ([§FS-record.3.2](FS-record.md#32-the-vouching-lease)), or up to a reader's last completed read ([§FS-record.1.2](FS-record.md#12-the-read-is-the-observation)). A
  message delivered after downtime that Akoe never vouched past joins the open
  episode.
- Settle closes no episode, causes no cut and removes nothing from the answer
  ([§FS-interfaces.3.3](FS-interfaces.md#33-settle)). Only this rule closes an episode; a change of scope or of a
  room's attention mode seals the open unit by force, which is not a natural
  close ([§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key)).
- A message's membership is recorded once and never revised or cleared: for an
  episode when Akoe records the message; for an exchange then, or when a later
  answer of the owner's in the same open exchange brings it in
  ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)).
- On Slack and Discord a top-level message that has a native reply is the root
  of that thread and belongs to it, never to an episode or exchange as well,
  and a thread reply the network also shows at the top level belongs to its
  thread alone.
- **Open:** where a root goes that Akoe recorded into a unit of the stream
  before its first reply arrived. Moving it would revise a membership and could
  take the unit's first message, by which ephor recognises the thread; keeping
  it in the unit would report it twice.
- A close only fixes which messages belong to which unit. It never stops
  reporting a unit, removes a row or retires work: ephor retires no conversation
  work, and a unit Akoe stopped reporting would take its work rows off the feed
  ([§FS-loop.3.4](FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)). A closed episode stays in the answer until a person retires it
  ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)), and closing sends ephor no `terminal` ([§FS-interfaces.3.1](FS-interfaces.md#31-messages)).
- Ordinals are issued, recorded ([§FS-record.2.2](FS-record.md#22-record-and-cache)), and never changed or reused
  ([§FS-names.1.3](FS-names.md#13-an-issued-id-never-changes)).
- Only the newest unit of a stream carries a live reply descriptor; older units
  are copy-only ([§FS-interfaces.3.1](FS-interfaces.md#31-messages)). A saved send is still found through the
  descriptor it was made with, and that lookup comes before any refusal
  ([§FS-sending.5.1](FS-sending.md#51-an-identical-request-returns-the-recorded-outcome)).
- Each unit is its own ephor matter, and ephor's `answer` dossier belongs to one
  matter, so a unit's history and dossier hold only its own messages. Nothing is
  carried in from an earlier episode, so a promise made in a closed episode is
  in neither ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)).
- The cut needs no change to ephor: grouping is the channel's own policy, and
  ephor identifies a matter by the key its source states.

**Example.** In Ana's WhatsApp DM the owner answers at 21:00 and nothing
follows. Once the keeper's catch-up vouches for 12 hours past 21:00, Ana's next
message opens `wa-me-direct:15550142@s.whatsapp.net~4`, and `~3` stays
reported. Had the keeper been down from 22:00 until 11:00 the next day, a
message Ana sent at 10:30 and delivered on reconnection would have joined `~3`,
because Akoe never vouched for the quiet past 22:00.

**Example.** In a Slack DM each native thread is a conversation of its own, and
only the DM's top level is cut. A mail thread that someone keeps replying to for
years stays one thread.

Source: matters V-A01, matters V-A02, matters V-A10, matters V-A13, matters V-A17, matters V-C01, matters V-C11, matters V-C14, matters ruling V-D01; ephor's FS-007-matters.1 and FS-007-matters.4; settled 2026-12-05.

#### 1.5.1 When a close holds, and what it reads

- A close is dated when the rule first held: at the end of the quiet after the
  owner's last word, or when a member's task was resolved, if that came later,
  and never when Akoe noticed. Where a resolution's time is unknown, the
  quiet's end dates it. A forced seal ([§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key)) is dated when Akoe applied
  the change.
- The quiet has passed at its end exactly: after an answer at 21:00, a message
  sent at 09:00 opens the next episode.
- A close counts before a message only if it held by the earliest of the
  message's sent time, the time Akoe vouches to, and now. So a message sent
  within the quiet joins the open unit even when it is delivered late; once a
  seal is recorded, a late message sent before it opens the next unit, since a
  sealed unit takes no member.
- The last word and the last member are taken by sent time, ties going to the
  one recorded later. "Recorded since the owner's previous answer" and
  "recorded before the exchange opened" ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)) are taken by the order
  Akoe recorded the messages.
- The owner's reactions are read as they stand, so a removed reaction no longer
  counts, and tasks in their current state.
- An edit or a deletion changes no membership and closes nothing: a deleted
  message stays a member, and a deleted last word of the owner's is still the
  last word.
- The quiet is `quiet_hours`, a whole number of hours from 1, set on a chat
  account; 12 unless set. A mail account has no stream to cut, and refuses it.

**Example.** The owner answers Ana at 21:00 and nothing follows. Akoe next
looks three days later, vouching for all of it: `~3` is sealed at 09:00 the
next morning, when the quiet ended, and a message Ana sent at 09:00 exactly
opened `~4`.

Source: reading 2026-12-05 and 2026-12-06; [§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange), [§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key), [§FS-record.6.2](FS-record.md#62-edits-are-revisions-deletions-are-tombstones).

### 1.6 In a room read with `addressed`, the unit is the exchange

In a room the person reads with `addressed` ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)), the reported unit
of the room's stream is an exchange, keyed `<stream id>~<n>` in the same
sequence as episodes. For a unit with messages, ephor decides whether its row
waits from its last message, the owner's reaction on it, and open tasks, never
from `mentioned` ([§FS-names.3.2](FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)), so reporting a whole busy-room episode because
one message mentions the owner would make the row wait on whatever the room
said last. A native thread in such a room is not cut into exchanges: it is
reported whole once a message in it addresses the owner natively or one of the
owner's identities writes in it ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)).

- An exchange opens on a message that addresses one of the owner's identities
  natively: a network mention, a native reply to one of the owner's messages, or
  a native quote of one, the facts `mentioned` reports ([§FS-names.3.2](FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)). Words
  that merely contain the owner's name, and a mention of another member,
  address nothing.
- It holds that opening message, every room message from it up to the owner's
  latest answer in the exchange, and later messages that address the owner
  natively. Past the owner's latest answer, only native addressing brings a
  message in until the owner answers again in the open exchange; that answer
  brings in the room messages recorded since the owner's previous answer in
  that exchange. No message recorded before the exchange opened ever joins it,
  so room traffic between one exchange's seal and the next one's opening joins
  no unit. A message, once a member, is never removed.
- One exchange is open per room at a time: a message that addresses the owner
  before the exchange seals joins it, and after it seals, the next one opens a
  new exchange.
- It seals by the close rule of [§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes), applied to its members rather
  than to the room: its last member is the owner's or carries the owner's
  reaction, no native task among its members is open, and the quiet period, 12
  hours unless the account sets another, has passed since the later of its last
  member and the owner's reaction on it, with no message joining it, as far as
  Akoe can vouch. Quiet in the whole room is never needed.
- A change of the room's attention mode seals the open unit, and the numbering
  continues. Between `all` and `addressed`, that forced boundary is not a
  natural close: a sealed unit still waiting on the owner stays reported and
  keeps waiting. A change to `none` instead takes every unit of the room out of
  the answer, as any narrowed scope does ([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act), [§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)).
- Messages that no exchange holds are still recorded and still advance the
  stream's generation, so they count as the room moving when Akoe checks a
  draft ([§FS-sending.4](FS-sending.md#4-the-thread-generation)).

**Example.** In a large group, Bo mentions the owner and the room chatters on.
Reported as one episode, the row would wait on the latest chatter rather than
on Bo, and would go on waiting after the owner answered. Read with `addressed`
instead: at 10:02 Bo writes "@owner, can you bring the projector?", at 10:03 Cy
writes "I have the projector", and at 10:20 the owner answers Bo. The exchange
holds all three, Cy's message because it comes before the owner's answer. From
10:25 the room talks football, and those messages are not members, so the row
no longer waits. A second mention from Bo before 10:20 would have joined the
same exchange. Had Bo replied to the owner's answer at 10:22, and the owner
answered him again at 10:40, the football from 10:25 to 10:40 would have joined
too. As it is, with no message joining it for 12 hours, the exchange seals at
22:20, while the football goes on.

On WhatsApp, fake-clock fixtures first prove every case that must select
nothing. The rule is then proved live in a native group of three test numbers:
the paired number, which stands for the owner, and two others. The pair that
runs the keeper checks is enough for the basic trace, a member quoting their
own message included; a mention of another member, one other member's reply to
another's message, and two other members talking need the third, because only
a live trace shows in which form, phone JID or LID, WhatsApp sends a mention's
target. A fixture built from a WhatsApp-shaped
message never stands in for that third number.

Source: matters V-A01, matters V-A02, matters V-A03, matters V-A17, matters V-C08, matters ruling V-D02; settled 2026-12-05.

#### 1.6.1 Who opens an exchange and who answers it

- No message of the owner's opens an exchange, not even one that mentions,
  replies to or quotes another of the owner's identities.
- While an exchange is open, every message of the owner's in the room answers
  it, whatever it replies to, and brings in the room messages waiting since the
  previous answer.

Source: reading 2026-12-05; [§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange), [§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine).

## 2. Threading generic mail

Generic mail is threaded by `References` and `In-Reply-To`, never by subject.
async-imap 0.11.3 parses Gmail's `X-GM-THRID` but exposes no accessor for it, so
Gmail mail is threaded by its headers too. An account never changes how it
names its threads: once Gmail's thread id can be read, it joins the issued ids
as an alias and as evidence that two messages are one thread, and where it joins
two issued ids, [§FS-names.1.4](FS-names.md#14-merged-threads-keep-both-ids) applies.

**Example.** A supplier's reply carries only `In-Reply-To: <b2@example.org>`.
Gmail files it in its own thread, but Akoe sees only the header and threads it
with the message `<b2@example.org>`. Two unrelated mails both titled "Order"
stay two conversations.

Source: V-A06, V-C09; settled 2026-10-13.

## 3. Rooms

### 3.1 A room is the network's venue, whichever account sees it

A room, such as a group or a channel, is named from the network's own id for the
venue. The name is the same whichever of the owner's accounts observes it, so
one registry claim places the venue for every account that sees it. How a room
is spelled is Akoe's, by the fixed grammar below; ephor matches it exactly.

**Example.** WhatsApp group G is room `whatsapp:G@g.us` in the answers of both
`wa-a` and `wa-b`. One claim on `whatsapp:G@g.us` in a registry row places both
rows.

| Network | Room |
|---|---|
| WhatsApp | `whatsapp:<group id>@g.us` |
| Signal | `signal:group:<group id>` |
| Slack | `slack:<team id>/<channel id>`, such as `slack:T024BE7LD/C0123ABCD`, the team being the one that hosts the conversation, never the reading account's own, so a channel shared between workspaces is one room; a group DM is spelled the same way |
| Discord | `discord:<guild id>/<channel id>`; a thread is in its parent channel's room |
| Matrix | `matrix:<room id>`; a thread is in its room's room |
| mail | `mail:<address>/label/<label>` ([§FS-names.3.3](FS-names.md#33-a-label-the-owner-applies-can-be-a-room)) |

Every part is the network's own id, never a display name, which a member can
change. Each part is written in one canonical form, so that two accounts spell
the same venue identically: the network's canonical form of the id, never an
alias such as a Matrix `#alias`, with a reserved character inside a part escaped
the same way every time, such as a `/` in a mail label written as `%2F`.

- A native thread's room is its parent channel's room on every network, Discord
  included. A native thread in a one-to-one direct conversation, such as a
  thread in a Slack DM, is direct like its parent: it has no room and
  `"reasons": []` ([§FS-names.3.2](FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)).
- Where the adapter cannot establish a thread's parent, Akoe reports the thread,
  whole, with no room, and lists it as an unsupported mapping in `akoe config
  show`; it invents no second room name: no room is ever spelled from a thread's
  own id. Like every conversation reported without a room, it carries
  `"reasons": []` ([§FS-names.3.2](FS-names.md#32-a-direct-conversation-has-no-room-and-no-reason)), and ephor places it by what it names or by its
  source's fallback claim until the mapping is proved. Its room's attention mode
  ([§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name)) cannot be read, so it is reported only from a scope that reads
  every room it admits with `all`. In any other scope the source fails with a
  diagnosis naming the account and the unsupported mapping, rather than report
  what the person may have left out. What Akoe logs about it names only the
  account and an internal key ([§FS-privacy.2.3](FS-privacy.md#23-logs-carry-no-content)).
- A room's spelling, once reported, never changes, like an issued id
  ([§FS-names.1.3](FS-names.md#13-an-issued-id-never-changes)). No later alias, library upgrade or release re-spells a
  venue, because a registry claim on the old spelling would silently match
  nothing. A mail thread that joins a label room ([§FS-names.3.3](FS-names.md#33-a-label-the-owner-applies-can-be-a-room)) changes which
  room it is in, and may move to another scope ([§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key)); neither is a
  re-spelling.

**Example.** A Discord thread under channel 42 in guild 7 is in room
`discord:7/42`. One claim on `discord:7/42` places the channel and its threads.

Source: V-A06, V-A13; matters V-A03, matters V-A06, matters V-A14, matters V-A17; settled 2026-10-13, amended 2026-12-05 because every account must spell a venue identically and never re-spell it, so a room's spelling is a fixed grammar rather than configuration; reading where matters is silent: a Slack channel shared between workspaces is spelled with its host team's id, so that two accounts spell it identically.

### 3.2 A direct conversation has no room and no reason

On a chat network, a direct conversation is the network's own one-to-one
conversation type and nothing else: a group DM, even a group of two, is a room
spelled by [§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it). Matrix has no one-to-one type of its own: a room it
marks direct is direct only when its members are the owner and one other, and
any other room is spelled `matrix:<room id>`. A native thread takes its parent's
kind, so a thread in a one-to-one direct conversation, such as a thread in a
Slack DM, is direct. Mail has no such type: a mail thread in no label room
([§FS-names.3.3](FS-names.md#33-a-label-the-owner-applies-can-be-a-room)) is direct, whoever it is addressed to. A direct conversation is
reported with no room and with an empty reasons list, `"reasons": []`, even
when the owner started it, and for mail whether the owner is in To, in Cc or in
neither.

ephor makes a conversation wait while its last message is someone else's and
the owner has not reacted to it, or while a task on it is open. A conversation
in a room, mail label rooms included, also carries facts about the owner's part
in it, from ephor's closed list, never a judgement of whether it matters:

| Reason | When |
|---|---|
| `mentioned` | a message carries the network's own mention of one of the owner's identities, or natively replies to or quotes one of the owner's messages; in a mail label room, a message names one of the owner's identities in To or Cc. Words that merely contain the owner's name are not a mention |
| `in-thread` | one of the owner's identities wrote a message in the conversation |
| `authored` | one of the owner's identities wrote its first message |

Every reason that applies is reported, in any order. A reason changes the row's
lead label, not whether it waits: for a conversation with messages, ephor does
not read `mentioned` when it decides waiting, which is why a room read with
`addressed` reports an exchange ([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)).

Akoe never reports `review-requested` or `assigned`.
Akoe never reports a `direct` reason, since an unknown reason word fails
ephor's whole answer. The conversation carries no inbox field either: ephor
places a direct conversation by what it names, a reference in its words or an
author a registry row claims ([§FS-names.4.4](FS-names.md#44-an-author-is-reported-by-address)), and otherwise by the `me` row's
fallback claim on its source, which is ephor's.

**Example.** A WhatsApp DM with Ana whose last message is her "Can you call
me?" is reported with `"reasons": []` and no room. ephor shows it waiting. A
friend's mail, sent To the owner and in no label room, is reported with
`"reasons": []` and no room too, and so is a native thread in Ana's Slack DM,
even after the owner writes in it.

**Example.** A three-person Slack group DM of the owner, Bo and Cy is room
`slack:T024BE7LD/G0456EFGH`, and carries reasons like any room.

**Example.** In room `slack:T024BE7LD/C0123ABCD`, a colleague writes "@owner can
you look at rhei#12?", tagging the owner. The thread is reported with
`"reasons": ["mentioned"]`. Once the owner answers in it, `["mentioned",
"in-thread"]`. The reasons only change the row's lead label: before the owner
answers, the row waits because the colleague wrote last. On a mail thread in a
label room, `mentioned` likewise changes only the row's lead label.

Source: V-A12, V-C15; matters V-A06, matters V-A14, matters V-A17, matters V-C08, matters V-C09; settled 2026-10-13, amended 2026-12-05 because `mentioned` now covers every native way of addressing the owner and a group DM is a room; the direct rule is unchanged.

### 3.3 A label the owner applies can be a room

A mail label can be a room: a thread is in room `mail:<address>/label/<label>`
once Akoe records `accepted`, or a person finds `sent`, an operation in it whose
payload carries `--label <label>`, whether or not the label has yet been applied
at the server. The room is worked out from Akoe's own record, never read from
the server, so it is the same on an ordinary IMAP server, which has no labels,
as on Gmail. A thread's room is set by its first such operation, and a later
operation with another label does not move it. Akoe never applies a label on
reception; a label comes only from the sender's explicit act
([§FS-interfaces.5](FS-interfaces.md#5-labels-are-the-senders-act)).

**Example.** crop-warden sends lead 12's first mail with `--label suppliers`.
The supplier's reply carries no label, but its thread does, so the thread is in
room `mail:sourcing@example.org/label/suppliers`, which crop-warden's registry
row claims, with no registry edit per lead.

Source: V-A06, V-A17, matters V-A14, matters V-A15; reading where matters is silent: the label room is read from Akoe's ledger, so it needs no label at the server, and a thread's first label sets it.

### 3.4 Origin does not place

A conversation the owner or a program opened on a project's behalf is not
placed under that project because of how it started:

- no origin room is made up, since a room is the network's venue
  ([§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it));
- no reference is written into its words, its title or any field of the answer;
- Akoe keeps the `--as` project only as provenance, which `akoe thread` and
  `akoe operation` show ([§FS-interfaces.4.2](FS-interfaces.md#42-akoe-thread), [§FS-interfaces.4.3](FS-interfaces.md#43-akoe-operation));
- a mail label stays the sender's explicit way to place a thread
  ([§FS-names.3.3](FS-names.md#33-a-label-the-owner-applies-can-be-a-room));
- an account several projects send through can be split by ownership
  ([§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation)), each project's registry row claiming its part with a
  fallback claim, with no change to ephor.

**Example.** The owner runs `akoe send --account wa-me --as rhei --key ana-1
--to +15550142 --body-file F` to Ana. The DM stays direct, with no room and no
reasons, and ephor places it by what it names or by `me`'s fallback. `akoe
thread` shows that the message was sent as rhei.

Source: matters V-A15; settled 2026-12-05.

## 4. Accounts and identity

### 4.1 The account namespace

Each account has an internal UUID that stays inside Akoe. Pairing again to the
same verified remote identity keeps it. Pairing a different identity creates a
new namespace, so the first identity's history is never shown as the second's.
Akoe verifies and records the remote identity before it reuses an account's id.

**Example.** `wa-me` is paired to +1 555 0100. Later the owner points `wa-me` at
+1 555 0177. Akoe sees a different identity and starts a new namespace; none of
the first number's chats appear under the second.

Source: V-A06, V-A21.

### 4.2 The owner's identities and `mine`

Akoe's configuration lists the owner's identities across all accounts:
addresses, numbers and user ids. A message is the owner's (`mine`) when any of
them wrote it, in any account's conversation, and a reaction is the owner's
when any of them made it, from any account.

**Example.** The owner is in WhatsApp group G from accounts A (+1 555 0100) and
B (+1 555 0101). A message the owner sends from B is reported as `mine` in A's
unit of G that holds it too, and a reaction the owner adds from B is reported
there with `mine: true`.

Source: V-A06; matters V-A11, matters V-A17; settled 2026-12-05.

#### 4.2.1 Where the identities come from

The owner's identities on a network are all of these together: the ones
`akoe.toml` lists under `[identities]`, each account's `identity`, and each
mail account's `[mail]` `address`. Mail addresses are compared in lower case.

Source: reading 2026-12-05; [§FS-names.4.2](FS-names.md#42-the-owners-identities-and-mine), [§FS-privacy.2.1.1](FS-privacy.md#211-the-configurations-files).

### 4.3 An identity reset

A deliberate identity reset gives an account's conversations new ids. It keeps
the operation ledger ([§FS-sending.10.2](FS-sending.md#102-an-identity-reset-keeps-the-ledger)). Rows and drafts that ephor holds under
the old ids are stranded, which is the cost the person accepts by resetting:
once an old id is no longer reported, its row leaves ephor's feed and takes the
draft's work row with it. The draft's plan stays on ephor's work board, and on
the Waiting screen while a ticket of it is parked at a gate or its run is live,
without the matter, and `ephor work retire` cannot put it away
([§FS-loop.3.4](FS-loop.md#34-an-answered-conversation-stays-until-a-person-retires-it)).

**Example.** After a reset, `mail-me:k1` comes back as `mail-me:k1b`. The
draft on `mail-me:k1` leaves the feed with the old row, and its plan, neither
gated nor running, shows only on ephor's work board; operation 41 on that
thread is still in the ledger.

A person resets an account with `sudo -u akoe akoe reset-identity <account>`,
which asks for the account's name to be typed again before it acts.

Source: V-A27, V-C10; matters V-C01; ephor's FS-019-waiting.1.1 and 1.3; settled 2026-10-13 and 2026-12-05.

#### 4.3.1 How an issued id names its epoch

An issued id carries its epoch as letters after its key: none in the first
epoch, then `b` to `z` for the second to the 26th, then `aa`, `ab` and on, as a
spreadsheet names its columns, so no two epochs share a spelling.

**Open:** how a reset gives new ids to the conversations whose ids are the
network's own, a native thread's or a stream's, and to the units cut from a
stream. Until that is settled Akoe reports them unchanged after a reset, and
only issued ids move.

**Example.** After a first reset `mail-me:k1` comes back as `mail-me:k1b`, and
after the 26th as `mail-me:k1aa`.

Source: reading 2026-12-05; [§FS-names.1.2](FS-names.md#12-issued-for-generic-mail), [§FS-names.1.3](FS-names.md#13-an-issued-id-never-changes), [§FS-names.4.3](FS-names.md#43-an-identity-reset).

### 4.4 An author is reported by address

Each message's author is reported as an address, in one form per network, so
that ephor can place a conversation by its authors:

| Network | Author |
|---|---|
| mail | the address, in lower case: `orders@supplier.example.org` |
| WhatsApp | the number, `+15550142`, or the hidden form `<id>@lid` where the network shows no number |
| Signal | the number where Signal shares it, otherwise the service id |
| Slack | `<team id>/<user id>`, such as `T024BE7LD/U012AB3CD` |
| Discord | the user id |
| Matrix | the user id, `@name:example.org` |

The form first reported for an author is kept. When the network later shows
another form of the same author, such as a WhatsApp contact's number behind a
hidden id, it joins as an alias, and the messages keep their first form, because
ephor recognises a message partly by its author. The author's display name is
reported beside it as Akoe's own key `author_name`.

**Example.** A WhatsApp contact first writes from a hidden id and is reported as
`8411337102341@lid`. A week later the network reveals the number +1 555 0142.
The contact's messages, old and new, are still reported as `8411337102341@lid`,
and `akoe thread` lists `+15550142` as its alias.

Source: V-A06, V-A12; ephor's FS-001-forge-interface (attribution from authors, 2026-10-08); settled 2026-10-13.

#### 4.4.1 A mail with no address to report

A mail with no `From` Akoe can read an address from is reported with the author
`(no-from)`, which is no address, so it names no one.

A `From` address with a quoted local part holding a space is an address all the
same, and is its message's author. Since an author holds no whitespace
([§FS-interfaces.1.2.1](FS-interfaces.md#121-names-and-a-block-without-a-scope)), each whitespace or control character in it is written as
`%` and the hex digits of its bytes: `"bo smith"@supplier.example.org` is
reported as `"bo%20smith"@supplier.example.org`. A reply goes to that address
with its space, never `%20`, and in lower case, as Akoe reads every mail
address ([§FS-names.4.4](FS-names.md#44-an-author-is-reported-by-address)): a `From` of `"Bo Smith"@supplier.example.org` is
answered at `"bo smith"@supplier.example.org`, in the envelope and in `To`
(reading 2026-12-07). The author's name is the display name of that same
`From` mailbox, the first with an address, and none where it has none (reading
2026-12-07).

Source: reading 2026-12-05 and 2026-12-07; [§FS-names.4.4](FS-names.md#44-an-author-is-reported-by-address), [§FS-interfaces.1.2.1](FS-interfaces.md#121-names-and-a-block-without-a-scope).

## 5. A group seen from two accounts

A room the owner belongs to from two accounts is reported by both by default.
The configuration may name one account with `report_from` for that room; the
other account then stops reporting it, without deleting its record. A selected
account that cannot vouch fails, rather than borrowing the other account's
observation. Switching `report_from` later moves the room to other row keys,
with the cost of [§FS-names.4.3](FS-names.md#43-an-identity-reset) for drafts on the old rows.

**Example.** The owner is in group G from accounts A and B. ephor shows G's
units under both, such as `wa-a:G@g.us~1` and `wa-b:G@g.us~1`. Setting `report_from =
"A"` for G removes B's rows; B's record of G stays. When A's keeper loses its
lease, `wa-a` fails and B does not stand in.

Source: V-A06; matters V-A01, matters V-A17; settled 2026-12-05.

## 6. A thread that changes scope changes its key

Where an account is split into sources by scope ([§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation)), a thread
that moves from one scope to another is reported by the other source, under
that source's provider name. Its row key changes. This is a known limit.

For a stream, a change of scope or of a room's attention mode
([§FS-names.1.6](FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)) seals the open unit, and the ordinals continue. Such a forced
boundary is not a natural close ([§FS-names.1.5](FS-names.md#15-a-stream-is-cut-into-episodes)): where the stream is still in a
scope and its room is read with `all` or `addressed`, a sealed unit still
waiting on the owner stays reported, by the source whose scope now holds the
stream, and keeps waiting. A change that leaves the stream in no scope, or sets
its room to `none`, takes its units out of the answer instead
([§FS-record.4.1](FS-record.md#41-retirement-is-a-persons-act)).

**Example.** Account `mail-biz` is split into `mail-biz-direct` and
`mail-biz-rooms` by label. When the owner labels a direct thread `suppliers`, it
moves to `mail-biz-rooms`, and row `mail-biz-direct:k7` becomes
`mail-biz-rooms:k7`; a draft on the old row leaves the feed with it, and its
plan stays on the work board, and on the Waiting screen only while gated or
running.

**Example.** Group G is read with `all`, and Bo's question is the last message
of its open episode `~5`. The person switches G to `addressed`. `~5` seals,
still waiting on the owner, and the next message that addresses the owner opens
exchange `~6`.

Source: V-A06, V-A12; matters V-A02, matters V-A03, matters V-A17, matters V-C01; ephor's FS-019-waiting.1.1 and 1.3; settled 2026-12-05.

### 6.1 How a split holds a conversation once, and a stream in no scope

- A split account holds each conversation once. Split by label, every mail
  scope declares its `labels`, a list or `"none"`; at most one says `"none"`,
  and no label is in two lists. On a chat account at most one scope catches the
  direct chats no scope names, and at most one the rooms; a chat or room is
  named by one scope only, and a name wins over the catch-all. A direct chat
  excluded by name is held by no scope.
- While a stream's room is read `none`, or no scope holds the stream, its
  messages join no unit, and none of them joins one after the stream comes
  back. The numbering continues where it was.
- Switching back to `all` or `addressed` reports the stream's earlier units
  again, those not retired, since what is reported follows the current reading
  alone.
- A forced seal is recorded as `scope` when the scope and the attention mode
  both changed, or the stream left every scope, and as `mode` only when the
  mode alone changed. `akoe thread` shows which.
- A native thread whose parent room cannot be established ([§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it)) is
  held by a scope that admits rooms and reads every room it admits with `all`.
  A scope that admits no rooms does not hold it, and in any other scope it
  fails that scope's source as an unsupported mapping. A native thread in a direct
  conversation is held by the account's scope for direct chats, or, where
  there is none, by its only scope.

Source: reading 2026-12-05 and 2026-12-06; [§FS-names.6](FS-names.md#6-a-thread-that-changes-scope-changes-its-key), [§FS-interfaces.2.2](FS-interfaces.md#22-a-split-for-ownership-or-for-a-selector-never-for-isolation), [§FS-record.7.1](FS-record.md#71-attention-per-room-and-exclusion-by-name), [§FS-interfaces.4.2](FS-interfaces.md#42-akoe-thread), [§FS-names.3.1](FS-names.md#31-a-room-is-the-networks-venue-whichever-account-sees-it).
