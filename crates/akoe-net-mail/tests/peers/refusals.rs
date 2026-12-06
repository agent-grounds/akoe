//! Every step the scripted IMAP peer answers `NO` or `BAD` did not finish,
//! whatever came before the refusal: a refused fetch is no message gone, a
//! refused search no empty folder and no copy missing from Sent, a refused
//! label `STORE` no label set, a refused `CAPABILITY` no server without
//! `MOVE`, and a refused `LIST` no account without folders
//! (§AR-networks.4.1, §FS-record.1.2).

use akoe_model::scope::MailSelection;
use akoe_net::send::{FollowUp, FollowUpKind};
use akoe_net::{Adapter, Sender, Settle, Settler};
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
