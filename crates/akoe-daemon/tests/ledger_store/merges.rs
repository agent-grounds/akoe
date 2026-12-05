//! Two mail threads late evidence shows to be one, on the SQLite store: the
//! ledger reads the merge set through the adapter, canonical first, so an
//! operation under either key is found, and a draft from before the merge is
//! refused naming it (§AR-store.2, §AR-ledger.2 step 5).

use akoe_model::{Generation, OperationNumber};

use crate::{Harness, answered, refused, reply, t};

/// The owner answered thread `A` at generation 1; a merge with `B` moves the
/// set to one past the greater generation. The same answer drafted on `B` at
/// generation 1 is found as operation 1, and another draft from before the
/// merge is refused naming it (§AR-store.2, §AR-ledger.2).
#[tokio::test]
async fn a_merge_set_is_one_conversation_to_the_ledger() {
    let mut h = Harness::mail();
    let a = h.thread(&["<a1@supplier.example.org>"], true);
    let b = h.thread(&[], true);
    h.observe(b, "<b1@supplier.example.org>", 5, true);
    let yes = reply(&h, a, 1, "Yes, ten crates.");
    answered(h.press(&yes).await);
    assert_eq!(h.generation(a), Generation(2));

    let tx = h.store.begin().unwrap();
    let merged = tx.merge(a, b, t("2026-10-13T15:00:00Z")).unwrap();
    tx.commit().unwrap();
    assert_eq!(merged.canonical, a.min(b));
    assert_eq!(h.generation(b), Generation(3));

    let replay = answered(h.press(&reply(&h, b, 1, "Yes, ten crates.")).await);
    assert_eq!(replay.operation, Some(OperationNumber(1)));
    assert!(!replay.attempted_now);

    let why = refused(h.press(&reply(&h, b, 1, "And on Friday?")).await);
    assert!(
        why.starts_with("stale: found to be one thread with "),
        "{why}"
    );
    assert_eq!(h.net.submissions().len(), 1);
}
