# AR-crates: one workspace, one crate per seam, so each part can be built and tested on its own

How the code is laid out, and which crate may depend on which. The seams are
drawn so that parts can be built in parallel against types that land first.
No crate is published ([§FS-interfaces.6](../functional-spec/FS-interfaces.md#6-no-library-crate-and-no-mcp-server)); every one sets `publish = false`.

## 1. The crates

| Crate | Holds | Depends on |
|---|---|---|
| `akoe-model` | ids, generations, operations and outcomes, descriptors, scopes, diagnoses; no I/O | nothing of Akoe's |
| `akoe-units` | the cutter: which episode or exchange a message joins, and when a unit closes ([§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes), [§FS-names.1.6](../functional-spec/FS-names.md#16-in-a-room-read-with-addressed-the-unit-is-the-exchange)); pure rules, the time passed in, no I/O | model |
| `akoe-config` | the configuration files, their validation, the source blocks, and the printer's other proposals: the private sources, the fallback claims and `me`'s status provider ([§FS-interfaces.2.3](../functional-spec/FS-interfaces.md#23-a-budget-of-about-ten-sources)) | model |
| `akoe-store` | the schema, migrations and every query ([§AR-store](AR-store.md#ar-store-one-sqlite-file-per-account-its-tables-split-into-record-and-cache)) | model |
| `akoe-ledger` | admission, the attempt protocol, recovery, the generation ([§AR-ledger](AR-ledger.md#ar-ledger-admission-is-one-transaction-an-attempt-is-bracketed-by-two-and-recovery-never-resubmits)) | model, net (traits only) |
| `akoe-net` | the adapter traits, the event sink, the lease, the conformance kit ([§AR-networks.2](AR-networks.md#2-the-adapter-traits)) | model |
| `akoe-net-fake` | a scripted network with faults, for every test layer | net |
| `akoe-net-mail`, `-whatsapp`, `-signal`, `-slack`, `-discord`, `-matrix` | one adapter each, on its library | net, model |
| `akoe-rpc` | the socket protocol and its client ([§AR-rpc](AR-rpc.md#ar-rpc-clients-speak-one-json-request-per-connection-over-three-sockets-whose-paths-are-the-permissions)) | model |
| `akoe-daemon` | `akoed`: accounts, actors, the lease, the sockets ([§AR-overview](AR-overview.md#ar-overview-one-daemon-running-as-akoes-own-user-owns-every-account-thin-clients-carry-requests-to-it)) | everything above |
| `akoe-forge` | the `akoe-forge` binary ([§AR-forge](AR-forge.md#ar-forge-akoe-forge-maps-ephors-forge-protocol-onto-akoes-sockets-and-adds-nothing-of-its-own)) | rpc, model |
| `akoe-cli` | the `akoe` binary | rpc, model |
| `akoe-testkit` | scripted IMAP and SMTP peers, temporary daemons, ephor request builders | dev-dependency only |

The cutter keeps no clock and reads nothing. The account's actor
([§AR-overview.3](AR-overview.md#3-account-actors)) hands it a stream's records, the time, how far the account
vouches and the scope's start date, and commits the membership it returns with
the record. The cutter gives no unit to a stream message dated before the start
date, nor to a Slack or Discord channel message the reader marked as a native
thread's root or as a thread reply also shown in the channel, which belongs to
its thread's unit alone ([§AR-overview.4.1](AR-overview.md#41-messages)). So
[§AR-testing.2](AR-testing.md#2-unit-tests-hold-the-rules) proves every close, and every message that must select nothing,
with a fake clock.

`akoed` answers `config-sources` ([§AR-rpc.2](AR-rpc.md#2-methods)) from `akoe-config`'s blocks and
proposals and from the rooms seen, which it reads from the account stores, so
`akoe-config` reads no store.

The clients depend on no store, adapter or library of a network, and a test in
`akoe-cli` asserts it from `cargo metadata`, so a client cannot grow a way
around `akoed`.

**Example.** A change to how Signal reports sync-sent events touches
`akoe-net-signal` alone; `akoe-forge` is not rebuilt, and the conformance kit
and the end-to-end tests are what tell whether it still fits. A change to when
an episode closes touches `akoe-units` alone, and its fake-clock fixtures tell
whether it still holds: the owner answers Ana at 21:00, and her next message
joins `~3` if it comes at 08:59 the next morning, and opens `~4` if it comes at
09:01.

### 1.1 What the frame placed where the table is silent

- `akoe-model` also holds the facts of a message and of an observation, which
  the cutter, the store and the adapters all handle, and the mail index's row,
  which the mail reader, a reply's rendering and settle share through the
  store. `akoe-units` and `akoe-store` may depend on the model alone, so a type
  they share with `akoe-net` can live nowhere else.
- The model's `Network` names the real networks only. An account runs on
  `akoe-net-fake` only in an `akoed` built with the `fake-network` feature,
  and only while the account's fake directory exists, never by a key of its
  configuration ([§AR-testing.4.1](AR-testing.md#41-how-a-tests-akoed-is-set-up)); a release build has no such account.
- The generation's rule is `akoe-ledger`'s (`generation.rs`), and the ledger
  advances it for an observed message, an acceptance and a finding of `sent`.
  `akoe-store` still advances it itself for a revision, a tombstone and a
  merge, in the call that records the fact, by the same rule as the ledger's
  `revision_observed`, `tombstone_observed` and `merge_found`; the actor's
  read path relies on that and advances nothing again. Moving those three
  into the ledger's hands is left for later ([§AR-ledger.5](AR-ledger.md#5-the-generation)).
- The cutter clamps how far the account vouches to the time it is given,
  because Akoe cannot vouch for quiet it has not lived through, and a keeper
  without its lease gives it no frontier, so nothing closes. Whether a frontier
  committed under an earlier lease still counts is the actor's to decide
  ([§AR-overview.4.1](AR-overview.md#41-messages)).
- Until the Open of [§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes) is settled, the cutter keeps a root it
  recorded into a unit of the stream before the root's first reply arrived: the
  membership stands, and a later mark of the message as a thread's root moves
  nothing ([§AR-networks.5](AR-networks.md#5-slack-discord-and-matrix)).

Source: reading 2026-12-05 and 2026-12-06; [§AR-crates.1](AR-crates.md#1-the-crates)'s table, [§AR-crates.2](AR-crates.md#2-what-lands-first), [§AR-overview.4.1](AR-overview.md#41-messages), and the Open of [§FS-names.1.5](../functional-spec/FS-names.md#15-a-stream-is-cut-into-episodes); [§AR-testing.4.1](AR-testing.md#41-how-a-tests-akoed-is-set-up), [§AR-ledger.5](AR-ledger.md#5-the-generation).

## 2. What lands first

The order that lets the most work run at once:

1. **The frame:** the workspace, `akoe-model`, the traits of `akoe-net`, the
   types of `akoe-rpc`, `akoe-net-fake`'s skeleton, and CI. Every other part
   codes against these.
2. **In parallel:** `akoe-store`; `akoe-ledger` on in-memory fakes;
   `akoe-units` with its fake-clock fixtures; `akoe-config` with the source
   blocks; `akoe-testkit`'s mail peers; the mail adapter; `akoe-forge` and
   `akoe-cli` against a stub daemon.
3. **Then:** `akoe-daemon`, which joins them; the end-to-end suite; the ephor
   loop.
4. **Alongside, from step 1:** each keeper and each history reader (Slack,
   Discord, Matrix) with its conformance run, and the runbooks of the keeper
   proof and the addressed-room proof.

A part changes a type of step 1 only through its own small pull request, which
lands before the change that uses it.

## 3. The toolchain

The workspace pins one Rust toolchain in `rust-toolchain.toml`, high enough for
every adapter (Rust 1.96, for `matrix-sdk` 0.19.1), and commits `Cargo.lock`;
every build and install is `--locked` ([§DA-network-libraries.2](../decisions/architectural/DA-network-libraries.md#2-decision)). Each network
library is pinned to an exact version, and moving one reruns that adapter's
conformance kit and, for a keeper, the keeper proof; moving WhatsApp's also
reruns the addressed-room proof ([§AR-testing.10](AR-testing.md#10-the-addressed-room-proof)).
