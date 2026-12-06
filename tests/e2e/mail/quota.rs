//! The record quota on a mail read: a quota measures the account's whole
//! store file, the index of headers among it, so what a read would add to
//! the index is held to it as what the read records is (§FS-record.4.3.1).

use super::world::{ALL_DELIVERED, MAIN, World, to_owner};

/// The store's size, as `akoe status` reports it.
fn record_bytes(w: &World) -> u64 {
    let status = w.akoe_json(&["status"]);
    status["accounts"][0]["record_bytes"].as_u64().unwrap()
}

/// Declares `quota` on `mail-me`, or none, and reloads it.
fn requota(w: &World, quota: Option<u64>) {
    let line = quota.map(|q| format!("quota = {q}\n")).unwrap_or_default();
    let senders = "senders = [\"crop-warden\"]\n";
    let file = w
        .account_file(ALL_DELIVERED)
        .replacen(senders, &format!("{senders}{line}"), 1);
    w.d.write_config(MAIN, &[("mail-me", &file)]).unwrap();
    assert_eq!(w.akoe(&["reload"]).0, 0);
}

/// Cy's mail `n`, an order of its own.
fn order(w: &World, n: usize) {
    let id = format!("<o{n}@example.com>");
    let subject = format!("Order {n}");
    let words = "Ten crates of seed potatoes, delivered on Friday morning.";
    let mail = to_owner(&id, "cy@example.com", &subject, words);
    w.deliver("INBOX", &mail, "2026-12-01T09:00:05Z");
}

#[test]
fn a_read_whose_index_would_pass_the_quota_fails_the_source_and_writes_none_of_it() {
    // §FS-record.4.3.1: "A quota measures the record as the account's whole store file, its
    // cache included", and what a read would add past it is not written: the source fails
    // naming the quota, the store no larger than it, and once raised the next read answers.
    let w = World::started();
    order(&w, 0);
    assert_eq!(w.refresh().len(), 1);
    let before = record_bytes(&w);
    let quota = before + 1;
    requota(&w, Some(quota));
    for n in 1..=100 {
        order(&w, n);
    }
    let full = format!("mail-me: cannot vouch: record quota {quota} bytes reached");
    match w.messages() {
        Err((_, err)) => assert_eq!(err, full),
        Ok(answer) => panic!("answered {} conversations", answer.len()),
    }
    let after = record_bytes(&w);
    assert!(
        after <= quota,
        "the store took {after} bytes of a {quota}-byte quota"
    );
    requota(&w, None);
    assert_eq!(w.refresh().len(), 101);
}
