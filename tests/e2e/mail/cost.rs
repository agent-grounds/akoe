//! What one mail refresh costs against the size of the mailbox, measured on
//! synthetic mailboxes before any real account is read (§FS-record.1.1.1).
//!
//! The measurement is ignored by default, because its seconds depend on the
//! machine: it builds mailboxes of ten thousand and a hundred thousand
//! messages on the scripted IMAP server and times `akoe-forge messages`
//! through the built `akoed`, as ephor runs it. Run it in a release build,
//! which builds the release `akoed` beside the test, with
//! `cargo test --workspace --release --locked -- --ignored --nocapture cost`;
//! `AKOE_COST_SIZES` names other sizes, such as `1000,10000`. For each size it
//! prints the messages and threads, then for the cold read (an empty mail
//! index), the warm read (nothing new) and a read after one new message: the
//! seconds, the IMAP commands, the conversations answered and the bytes
//! printed; and the record's size on disk. The scripted server runs in the test's own
//! process, so the times bound Akoe's side and a real server adds its own.
//!
//! What a real server adds is a round trip for each IMAP command, and how
//! many commands a read issues does not depend on the machine, so that rate
//! is checked on every push.

use std::time::{Duration, Instant};

use akoe_testkit::ephor::{self, source_block};
use akoe_testkit::{ImapConfig, Mail};

use super::world::{ALL_DELIVERED, OWNER, World};

/// The sizes measured unless `AKOE_COST_SIZES` names others.
const SIZES: &str = "10000,100000";

/// Messages per thread cycle: a question, an answer from the owner in Sent,
/// and up to three more turns.
const SHAPE: [usize; 5] = [1, 2, 3, 4, 5];

/// One read's cost.
struct Read {
    took: Duration,
    commands: usize,
    conversations: usize,
    bytes: usize,
}

/// Fills `w`'s INBOX and Sent with `n` messages in threads of one to five,
/// the owner's turns in Sent; answers the number of threads.
fn fill(w: &World, n: usize) -> usize {
    let (mut made, mut threads) = (0, 0);
    while made < n {
        let len = SHAPE[threads % SHAPE.len()].min(n - made);
        let correspondent = format!("c{}@example.com", threads % 500);
        let mut previous: Option<String> = None;
        for turn in 0..len {
            let id = format!("<m{made}@example.com>");
            let mine = turn % 2 == 1;
            let (from, to, folder) = if mine {
                (OWNER, correspondent.as_str(), "Sent")
            } else {
                (correspondent.as_str(), OWNER, "INBOX")
            };
            let mut m = Mail::new()
                .id(&id)
                .from(from)
                .to(to)
                .subject(&format!("Order {threads}"))
                .text("Ten crates of seed potatoes, delivered on Friday morning.");
            if let Some(p) = &previous {
                m = m.in_reply_to(p).references(p);
            }
            let minute = made % (60 * 24 * 28);
            let at = format!(
                "2026-11-{:02}T{:02}:{:02}:00Z",
                1 + minute / (60 * 24),
                (minute / 60) % 24,
                minute % 60
            );
            w.peers.imap.deliver(folder, m.build(), &at);
            previous = Some(id);
            made += 1;
        }
        threads += 1;
    }
    threads
}

/// One `akoe-forge messages` with a block whose timeout allows an hour.
fn read(w: &World) -> Read {
    let block = source_block("mail-me", "akoe-forge", "mail-me", "all", 3600);
    let request = ephor::messages(&block, "").to_string();
    let before = w.peers.imap.log().0.len();
    let start = Instant::now();
    let out = w.d.forge(&["messages"], &request).unwrap();
    let took = start.elapsed();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let answer: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    Read {
        took,
        commands: w.peers.imap.log().0.len() - before,
        conversations: answer.len(),
        bytes: out.stdout.len(),
    }
}

fn print(what: &str, r: &Read) {
    println!(
        "  {what:<10} {:>9.2}s {:>8} IMAP commands {:>8} conversations {:>12} bytes",
        r.took.as_secs_f64(),
        r.commands,
        r.conversations,
        r.bytes
    );
}

#[test]
fn a_reads_imap_commands_grow_by_about_one_for_every_twenty_messages() {
    // §FS-record.1.1.1: 5,010 to 5,510 commands for 100,000 messages; at most one per sixteen.
    let [(cold_1k, warm_1k), (cold_2k, warm_2k)] = [1000, 2000].map(|n| {
        let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
        fill(&w, n);
        w.d.start().unwrap();
        (read(&w).commands, read(&w).commands)
    });
    for (what, from, to) in [("cold", cold_1k, cold_2k), ("warm", warm_1k, warm_2k)] {
        assert!(
            to - from <= 1000 / 16,
            "a {what} read issued {from} commands for 1,000 messages and {to} for 2,000"
        );
    }
}

#[test]
#[ignore = "a measurement: run with --ignored --nocapture"]
fn the_cost_of_a_refresh_on_synthetic_mailboxes() {
    // §FS-record.1.1.1: measured on synthetic mailboxes of 10,000 and 100,000 messages.
    let sizes = std::env::var("AKOE_COST_SIZES").unwrap_or_else(|_| SIZES.to_owned());
    for n in sizes
        .split(',')
        .filter_map(|s| s.trim().parse::<usize>().ok())
    {
        let mut w = World::with(ImapConfig::default(), ALL_DELIVERED);
        let threads = fill(&w, n);
        w.d.start().unwrap();
        println!("mailbox of {n} messages in {threads} threads, all delivered mail plus Sent");
        let cold = read(&w);
        print("cold", &cold);
        assert_eq!(cold.conversations, threads);
        print("warm", &read(&w));
        let new = Mail::new()
            .id("<new@example.com>")
            .from("ana@example.com")
            .to(OWNER)
            .subject("New")
            .text("One more.");
        w.peers
            .imap
            .deliver("INBOX", new.build(), "2026-11-30T12:00:00Z");
        print("one new", &read(&w));
        let store = std::fs::metadata(w.d.store_path("mail-me")).map_or(0, |m| m.len());
        println!("  record   {store:>12} bytes");
    }
}
