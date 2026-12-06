//! Every step the scripted IMAP peer answers `NO` or `BAD` did not finish,
//! whatever came before the refusal: a refused fetch is no message gone, a
//! refused search no empty folder and no copy missing from Sent, a refused
//! label `STORE` no label set, a refused `CAPABILITY` no server without
//! `MOVE`, and a refused `LIST` no account without folders
//! (§AR-networks.4.1, §FS-record.1.2). So no command carries what a server
//! holding RFC 3501 refuses, such as an 8-bit id in a quoted string.

use akoe_model::NativeId;
use akoe_model::mail::MailLocation;
use akoe_model::scope::MailSelection;
use akoe_net::send::{FollowUp, FollowUpKind};
use akoe_net::{Adapter, Sender, Settle, Settler, ThreadRef};
use akoe_net_mail::Server;
use akoe_net_mail::pairing::{self, PairFailure};
use akoe_testkit::imap::{Action, Fault};
use akoe_testkit::{ImapConfig, Mail};

use crate::common::{World, observe_fresh, scope};
use crate::follow_up::filing;
use crate::sender::frozen;
use crate::settle::{k12, thread};

/// Both refusals, with the text a busy server or Office 365 sends.
fn refusals() -> [Action; 2] {
    [
        Action::No("[UNAVAILABLE] busy".into()),
        Action::Bad("Command Error. 12".into()),
    ]
}

/// The owner's question in Sent and Bo's later answer in INBOX: an answer
/// without Bo's message shows the thread waiting on him (§FS-record.1.2).
fn question_and_answer(w: &World) {
    let question = Mail::new()
        .id("<o12@example.org>")
        .from("owner@example.org")
        .to("bo@example.org")
        .subject("Order 12")
        .date("Mon, 09 Nov 2026 09:00:00 +0000")
        .text("Is order 12 ready?")
        .build();
    let answer = Mail::new()
        .id("<b12@example.org>")
        .from("Bo <bo@example.org>")
        .to("owner@example.org")
        .subject("Re: Order 12")
        .date("Tue, 10 Nov 2026 09:14:00 +0000")
        .in_reply_to("<o12@example.org>")
        .references("<o12@example.org>")
        .text("Ready on Friday.")
        .build();
    w.imap.deliver("Sent", question, "2026-11-09T09:00:00Z");
    w.imap.deliver("INBOX", answer, "2026-11-10T09:14:03Z");
}

/// A step the server answers `NO` or `BAD` did not finish: a refused listing
/// or completion search is no empty folder, and a refused header or body
/// fetch no message gone, so the read fails naming the folder rather than
/// answer without Bo's message (§AR-networks.4, §AR-networks.4.1).
#[tokio::test]
async fn a_refused_search_or_fetch_fails_the_whole_read() {
    let filtered = scope(Some("2026-11-05"), MailSelection::Filtered);
    let whole = scope(None, MailSelection::AllDelivered);
    let w = World::new().await;
    question_and_answer(&w);
    let o = observe_fresh(&w, &filtered).await.unwrap();
    assert_eq!(o.conversations[0].messages.len(), 2, "unrefused, both");
    for (on, s) in [
        ("UID SEARCH SINCE", &filtered),
        ("UID SEARCH ALL", &whole),
        ("UID FETCH 1 (UID FLAGS INTERNALDATE", &filtered),
        ("UID SEARCH OR HEADER Message-ID", &filtered),
        ("UID FETCH 1 (UID BODY.PEEK[])", &filtered),
    ] {
        for refusal in refusals() {
            let w = World::new().await;
            question_and_answer(&w);
            w.imap.fault(Fault::new(on, refusal.clone()));
            let read = observe_fresh(&w, s).await;
            let e = read.map(|o| o.conversations).unwrap_err();
            assert_eq!(e.to_string(), "read of INBOX did not finish", "{on}");
        }
    }
}

/// A search or `CAPABILITY` the server answers `NO` or `BAD` did not finish
/// either: an empty index and a refused search never show the thread settled,
/// and a refused `CAPABILITY` is no server without `MOVE`, so nothing moves
/// and settle stays offered (§AR-networks.4, §AR-networks.4.1).
#[tokio::test]
async fn a_refused_search_or_capability_fails_and_moves_nothing() {
    for refusal in refusals() {
        let w = World::new().await;
        k12(&w);
        let mut settler = w.adapter().settler;
        w.imap.fault(Fault::new("UID SEARCH", refusal.clone()));
        let s = settler.settle(&thread(vec![])).await;
        assert!(matches!(s, Settle::Failed(_)), "{s:?}");
        w.imap.fault(Fault::new("CAPABILITY", refusal));
        let s = settler.settle(&thread(vec![])).await;
        assert!(matches!(s, Settle::Failed(_)), "{s:?}");
        assert!(settler.facts().can_settle);
        assert_eq!(w.log().count("UID MOVE"), 0, "{:?}", w.log().lines());
        assert_eq!(w.imap.folder("INBOX").unwrap().messages.len(), 2);
        assert!(w.imap.folder("Archive").unwrap().messages.is_empty());
    }
}

/// A search of Sent the server answers `NO` or `BAD` is no missing copy, so
/// the filing does not finish and appends nothing; a label `STORE` it
/// refuses is no label set, so the label stays owed and the next pass sets
/// it (§AR-ledger.3, §AR-networks.4.1).
#[tokio::test]
async fn a_refused_search_or_label_store_leaves_the_follow_up_owed() {
    for refusal in refusals() {
        // The copy an earlier APPEND that timed out stored.
        let w = World::new().await;
        let f = frozen(&w, 7);
        w.imap
            .deliver("Sent", f.bytes.clone(), "2026-11-12T10:00:00Z");
        w.imap.fault(Fault::new("UID SEARCH", refusal.clone()));
        let mut sender = w.adapter().sender;
        assert!(sender.follow_up(&filing(&f)).await.is_err());
        assert_eq!(w.log().count("APPEND"), 0, "{:?}", w.log().lines());
        assert_eq!(w.imap.folder("Sent").unwrap().messages.len(), 1);
        let g = World::with(
            ImapConfig {
                gmail: true,
                ..Default::default()
            },
            Default::default(),
        )
        .await;
        let f = frozen(&g, 7);
        g.imap
            .deliver("Sent", f.bytes.clone(), "2026-11-12T10:00:00Z");
        g.imap.fault(Fault::new("UID STORE", refusal));
        let mut settings = g.settings();
        settings.server = Server::Gmail;
        let mut sender = akoe_net_mail::MailAdapter::new(settings).sender;
        let label = FollowUp {
            kind: FollowUpKind::Label {
                label: "suppliers".into(),
            },
            ..filing(&f)
        };
        assert!(sender.follow_up(&label).await.is_err());
        assert!(g.imap.folder("Sent").unwrap().messages[0].labels.is_empty());
        sender.follow_up(&label).await.unwrap();
        let sent = g.imap.folder("Sent").unwrap();
        assert!(sent.messages[0].labels.contains("suppliers"));
    }
}

/// An untagged `NO` or `BAD` while a folder opens is a warning, such as the
/// quota alert Cyrus sends on `SELECT` and `EXAMINE` (RFC 3501 7.1.2), and
/// only the tagged `OK` decides the step: the read, settle and the Sent
/// filing each go on as without it (§AR-networks.4.1).
#[tokio::test]
async fn an_untagged_warning_while_a_folder_opens_refuses_nothing() {
    let warnings = [
        "* NO [ALERT] Mailbox is at 92% of quota",
        "* BAD Line too long, ignored",
    ];
    for line in warnings {
        let warn = || Action::Unsolicited(line.to_owned());
        let w = World::new().await;
        question_and_answer(&w);
        w.imap.fault(Fault::new("EXAMINE", warn()));
        let filtered = scope(Some("2026-11-05"), MailSelection::Filtered);
        let o = observe_fresh(&w, &filtered).await.expect(line);
        assert_eq!(o.conversations[0].messages.len(), 2, "{line}");
        let w = World::new().await;
        k12(&w);
        let mut settler = w.adapter().settler;
        w.imap.fault(Fault::new("SELECT", warn()));
        assert_eq!(
            settler.settle(&thread(vec![])).await,
            Settle::Settled,
            "{line}"
        );
        assert_eq!(w.imap.folder("Archive").unwrap().messages.len(), 2);
        let w = World::new().await;
        let f = frozen(&w, 7);
        w.imap.fault(Fault::new("EXAMINE \"Sent\"", warn()));
        let mut sender = w.adapter().sender;
        sender.follow_up(&filing(&f)).await.expect(line);
        assert_eq!(w.imap.folder("Sent").unwrap().messages.len(), 1, "{line}");
    }
}

/// A `LIST` the server answers `NO` or `BAD` did not finish, so pairing
/// fails rather than offer no folder to choose from (§AR-networks.4.1).
#[tokio::test]
async fn a_refused_list_fails_pairing_rather_than_offer_no_folder() {
    let w = World::new().await;
    let listed = pairing::verify(&w.settings()).await.unwrap();
    let names: Vec<&str> = listed.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["INBOX", "Archive", "Sent"]);
    for refusal in refusals() {
        w.imap.fault(Fault::new("LIST", refusal));
        let e = pairing::verify(&w.settings()).await.unwrap_err();
        assert_eq!(e, PairFailure::Unfinished("a step was refused".into()));
    }
}

/// Spam to the owner whose ids hold 8-bit bytes: a raw UTF-8 `Message-ID`,
/// a Latin-1 one, which mail-parser reads with U+FFFD in place of each byte,
/// and a reply whose `References` names the Latin-1 one.
fn spam(w: &World) -> [u32; 3] {
    let mail = |head: &[u8]| -> Vec<u8> {
        let mut m = head.to_vec();
        m.extend_from_slice(
            b"From: offers@spam.example.org\r\nTo: owner@example.org\r\n\
              Subject: Offer\r\nDate: Tue, 10 Nov 2026 09:00:00 +0000\r\n\
              Content-Type: text/plain\r\n\r\nBuy now.\r\n",
        );
        m
    };
    [
        w.imap.deliver(
            "INBOX",
            mail("Message-ID: <123@m\u{fc}nchen.example.org>\r\n".as_bytes()),
            "2026-11-10T09:00:01Z",
        ),
        w.imap.deliver(
            "INBOX",
            mail(b"Message-ID: <\xe9t\xe9@spam.example.org>\r\n"),
            "2026-11-10T09:00:02Z",
        ),
        w.imap.deliver(
            "INBOX",
            mail(
                b"Message-ID: <s3@spam.example.org>\r\n\
                  In-Reply-To: <\xe9t\xe9@spam.example.org>\r\n\
                  References: <\xe9t\xe9@spam.example.org>\r\n",
            ),
            "2026-11-10T09:00:03Z",
        ),
    ]
}

/// Every command the peer logged is 7-bit: none wrote an 8-bit id into a
/// quoted string, which RFC 3501 section 9 does not allow.
fn all_seven_bit(w: &World) {
    let lines = w.log().lines();
    assert!(lines.iter().all(|l| l.is_ascii()), "{lines:#?}");
}

/// An id holding a byte past 7-bit is never searched for, as a digest is not:
/// a quoted string carries none, and a server holding to that refuses the
/// search, which would fail every read of the folder until the spam left it.
/// The read completes the threads from what it listed; settle finds such a
/// message only through the index, and the header fetch reads none
/// (§AR-networks.4.1).
#[tokio::test]
async fn an_id_with_eight_bit_bytes_is_never_searched_for() {
    let w = World::new().await;
    let [a, b, c] = spam(&w);
    let filtered = scope(Some("2026-11-05"), MailSelection::Filtered);
    let o = observe_fresh(&w, &filtered).await.unwrap();
    let mut threads: Vec<Vec<String>> = o
        .conversations
        .iter()
        .map(|c| c.messages.iter().map(|m| m.native_id.to_string()).collect())
        .collect();
    threads.sort();
    assert_eq!(
        threads,
        [
            vec!["<123@m\u{fc}nchen.example.org>".to_owned()],
            vec![
                "<\u{fffd}t\u{fffd}@spam.example.org>".to_owned(),
                "<s3@spam.example.org>".to_owned()
            ],
        ]
    );
    all_seven_bit(&w);
    let latin: NativeId = "<\u{fffd}t\u{fffd}@spam.example.org>".parse().unwrap();
    let thread = |indexed: Vec<MailLocation>| ThreadRef {
        message_ids: vec![latin.clone(), "<s3@spam.example.org>".parse().unwrap()],
        indexed,
        ..crate::settle::thread(Vec::new())
    };
    let mut settler = w.adapter().settler;
    let s = settler.settle(&thread(Vec::new())).await;
    assert_eq!(
        s,
        Settle::Failed("the thread's messages are not in the mail index".into())
    );
    all_seven_bit(&w);
    let inbox = |uid| MailLocation {
        folder: "INBOX".into(),
        uidvalidity: 7,
        uid,
    };
    let s = settler.settle(&thread(vec![inbox(b), inbox(c)])).await;
    assert_eq!(s, Settle::Settled);
    let left: Vec<u32> = w
        .imap
        .folder("INBOX")
        .unwrap()
        .messages
        .iter()
        .map(|m| m.uid)
        .collect();
    assert_eq!(left, [a]);
    let mut sender = w.adapter().sender;
    let eai: NativeId = "<123@m\u{fc}nchen.example.org>".parse().unwrap();
    assert!(sender.headers_of(&eai).await.is_err());
    assert_eq!(sender.words_of(&eai).await, None);
    all_seven_bit(&w);
}
