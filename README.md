# Akoe

Akoe is a message gateway. It turns the owner's mail and chat accounts, and an
organization's channels, into ephor forge sources, and it gives other programs
a small command line to send and read through the same accounts. It decides
nothing about work: where a conversation belongs, whether it waits, and what to
answer stay with ephor, the consuming project and the person. [§GRUND-akoe](docs/grund.md#grund-akoe-no-person-carries-a-conversation-into-the-work-loop-or-an-answer-back)

## Status

The specifications and architecture, and the first slice of the code: mail
on a synthetic IMAP account through `akoed`, `akoe-forge` and `akoe`, with the
ledger, the lease and the cutter proven on the fake network. The chat
adapters are specified and not built yet. The owner confirmed on 2026-10-07
that the grund is real and serves the workspace's intake rather than adding a
reason of its own, that Akoe is a project of its own under agent-grounds, and
that it builds on the libraries ZeroClaw wraps ([§DA-network-libraries](docs/decisions/architectural/DA-network-libraries.md#da-network-libraries-akoe-builds-on-the-libraries-zeroclaw-wraps-not-on-zeroclaw)). On
2026-10-13 the owner chose every network the specs name for the first version,
a daemon reached through local sockets ([§DA-local-daemon](docs/decisions/architectural/DA-local-daemon.md#da-local-daemon-the-owners-processes-reach-akoe-through-a-daemon-and-unix-sockets-not-through-sudo)), logs without
content, and app passwords over TLS for mail without OAuth; every point the
founding record left open is settled. On 2026-12-05 a second agora settled how
a conversation lands as an ephor matter: a stream is reported as successive
episodes or exchanges, settle archives mail, and Akoe's own troubles reach the
feed as one status row. The order of work is
tracked in agent-grounds/agent-grounds#15. No real account is added until agents
are confined; synthetic test accounts carry the proofs until then
([§FS-privacy.4.3](docs/functional-spec/FS-privacy.md#43-no-real-account-before-confinement)).

## Where to start

1. [docs/grund.md](docs/grund.md): why Akoe exists, what it does not do, when
   it shrinks, and why it is a project of its own. [§GRUND-akoe](docs/grund.md#grund-akoe-no-person-carries-a-conversation-into-the-work-loop-or-an-answer-back)
2. The functional specs, [docs/functional-spec/](docs/functional-spec/README.md):
   - [§FS-record](docs/functional-spec/FS-record.md#fs-record-akoe-reads-what-a-network-keeps-keeps-what-it-does-not-and-fails-when-it-cannot-vouch): what Akoe keeps per account, and how it shows an answer is
     complete;
   - [§FS-sending](docs/functional-spec/FS-sending.md#fs-sending-each-authorized-operation-is-admitted-once-attempted-at-most-once-and-recorded-as-accepted-rejected-or-unknown): how an operation is admitted once and recorded as accepted,
     rejected or unknown;
   - [§FS-names](docs/functional-spec/FS-names.md#fs-names-a-conversations-id-never-changes-a-room-names-a-venue-and-the-owner-is-one-person-across-accounts): conversation ids, episodes and exchanges, rooms and
     identities;
   - [§FS-interfaces](docs/functional-spec/FS-interfaces.md#fs-interfaces-ephor-reads-akoe-through-the-forge-protocol-and-programs-through-a-small-command-line): `akoe-forge` for ephor, `settle`, the command line for
     programs, and Akoe's own status row;
   - [§FS-privacy](docs/functional-spec/FS-privacy.md#fs-privacy-a-person-pairs-akoes-own-user-holds-the-keys-and-no-real-account-enters-before-agents-are-confined): pairing, custody, and confinement;
   - [§FS-loop](docs/functional-spec/FS-loop.md#fs-loop-a-conversation-goes-round-ephors-loop-and-its-answer-comes-back-through-akoe): one conversation through ephor's loop and back, end to end,
     and the ephor changes Akoe may ask for later.
3. The architecture, [docs/architecture/](docs/architecture/README.md), from
   [§AR-overview](docs/architecture/AR-overview.md#ar-overview-one-daemon-running-as-akoes-own-user-owns-every-account-thin-clients-carry-requests-to-it): the daemon, its sockets, the ledger, the store, the
   adapters, the forge, the tests and the crates.
4. The decision records [§DA-network-libraries](docs/decisions/architectural/DA-network-libraries.md#da-network-libraries-akoe-builds-on-the-libraries-zeroclaw-wraps-not-on-zeroclaw) and [§DA-local-daemon](docs/decisions/architectural/DA-local-daemon.md#da-local-daemon-the-owners-processes-reach-akoe-through-a-daemon-and-unix-sockets-not-through-sudo).

Every rule ends with `Source:`, naming the entries of the founding agora's
verdict (V-C certain, V-A agreed) and its rulings (V-D) that it rests on, and
says when a point was settled after it. Entries prefixed `matters`, such as
`matters V-A01` or `matters ruling V-D02`, name the verdict and rulings of the
`akoe-matters` agora of 2026-12-05; both verdicts are kept locally, outside
this repository. Examples are synthetic.

## Build and test

The workspace builds with the toolchain `rust-toolchain.toml` pins, and every
build is `--locked` ([§AR-crates.3](docs/architecture/AR-crates.md#3-the-toolchain)):

```bash
cargo build --workspace --locked
cargo test --workspace --locked
```

Always test with `--workspace`, and narrow a run by test name after `--`, as in
`cargo test --workspace --locked -- loop_`, never with `--test`. The end-to-end
and integration tests start the built `akoed`, `akoe` and `akoe-forge`, which
belong to other crates; only a workspace run builds them, with the features the
tests need, and a `--test` run tests whatever binaries an earlier run left.

Three layers need more than the fakes, and each skips unless its switch is set.
A skipped test still passes, with a line starting `skipped` on stderr beside its
`ok`, `--nocapture` or not ([§AR-testing.9.2.2](docs/architecture/AR-testing.md#922-a-skipped-test-says-so-beside-its-ok)).
`.github/workflows/nightly.yml` sets the three switches every night and before a
release ([§AR-testing.9.2](docs/architecture/AR-testing.md#92-the-nightly-run)):

| Layer | Switch | Needs |
|---|---|---|
| the ephor loop | `AKOE_EPHOR_SRC`, a clone of agent-grounds/ephor holding the commit in `tests/ephor.pin`; `AKOE_EPHOR_REQUIRED=1` fails a loop that cannot run instead of skipping it | a network to build ephor |
| the network layer | `AKOE_NETWORK_TESTS=1` | `podman`, `openssl`, the GreenMail image |
| the install test | `AKOE_INSTALL_TESTS=1`; `AKOE_INSTALL_IMAGE` and `AKOE_INSTALL_PODMAN_ARGS` change the image and podman's options | `podman`, an image with systemd, Oracle Linux 10 unless set |

One loop test, `tests/e2e/loop_greenmail.rs`, pairs `akoed` to GreenMail and
needs both the loop's switch and the network layer's; it skips, saying which
it lacks, until both are set, and the nightly `loop` job sets both.

## Gates

Before committing, run what `.github/workflows/ci.yml` runs on every pull
request ([§AR-testing.9](docs/architecture/AR-testing.md#9-continuous-integration)):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
grund check --full
grund fmt --check
fissile check
```

with grund 0.23.0 and fissile 0.11.3, the releases CI pins
([§AR-testing.9.1](docs/architecture/AR-testing.md#91-the-gates-are-pinned)). The managed block in `AGENTS.md` is v47, the one grund 0.23.0
renders, and an older grund refuses it. Install both with
`cargo install grund --version 0.23.0 --locked` and
`cargo install fissile --version 0.11.3 --locked`.

## Run

`akoed` is the daemon, and `akoe` and `akoe-forge` reach it through its three
sockets ([§AR-overview.2](docs/architecture/AR-overview.md#2-users-groups-and-sockets)). `AKOE_HOME` names its home in place of
`/var/lib/akoe` and `AKOE_SOCKET_DIR` its socket directory in place of
`/run/akoe`, for the daemon and the clients alike, so it can be tried as your
own user, on synthetic accounts only:

```bash
export AKOE_HOME=/tmp/akoe/home AKOE_SOCKET_DIR=/tmp/akoe/run
mkdir -p "$AKOE_HOME" "$AKOE_SOCKET_DIR"
target/debug/akoed &
until target/debug/akoe status >/dev/null 2>&1 || ! kill -0 $!; do sleep 0.1; done
target/debug/akoe status
```

`akoed &` returns before the daemon answers: it opens its sockets last, after
its stores and recovery ([§AR-overview.2.1](docs/architecture/AR-overview.md#21-how-the-sockets-and-the-service-are-installed)). Waiting for `read.sock`'s path is
not enough, because an `akoed` that was killed leaves its sockets behind until
the next one replaces them, last. So the block asks `akoe status` until it
answers, and stops asking if `akoed` exits, whose error then says why. Where
`CARGO_TARGET_DIR` is set, the binaries are in `$CARGO_TARGET_DIR/debug/`
rather than `target/debug/`.

The configuration is `$AKOE_HOME/.config/akoe/akoe.toml` and a file per
account beside it ([§FS-privacy.2.1](docs/functional-spec/FS-privacy.md#21-configuration-secrets-and-record)).

## Install

`packaging/` holds the unit, Akoe's user and groups, and its directories
([§AR-overview.2.1](docs/architecture/AR-overview.md#21-how-the-sockets-and-the-service-are-installed)). As root, with `akoed`, `akoe` and `akoe-forge` from
`cargo build --workspace --locked --release` in `/usr/bin`:

```bash
install -m 0644 packaging/systemd/akoed.service /usr/lib/systemd/system/
install -m 0644 packaging/sysusers.d/akoe.conf /usr/lib/sysusers.d/
install -m 0644 packaging/tmpfiles.d/akoe.conf /usr/lib/tmpfiles.d/
systemd-sysusers
systemd-tmpfiles --create /usr/lib/tmpfiles.d/akoe.conf
systemctl daemon-reload
systemctl enable --now akoed
usermod -aG akoe-read,akoe-send <owner>
```

The package cannot know who the owner is, so `usermod` puts them in both
groups, and the owner has them from their next login ([§FS-loop.1.1](docs/functional-spec/FS-loop.md#11-installing-akoe)).

The unit has no `RuntimeDirectory`: `/run/akoe` is the tmpfiles entry's, so
`systemd-tmpfiles --create` runs before the first start, as every boot does.
