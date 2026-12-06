//! Two mail threads late evidence shows to be one, on the SQLite store: the
//! ledger reads the merge set through the adapter, canonical first, so an
//! operation is found through the descriptor it was admitted on, and through
//! either key from the merge's generation on; a draft from before the merge
//! is refused naming it (§AR-store.2, §AR-ledger.2 step 5).

use akoe_model::{Generation, OperationNumber};

use crate::{Harness, answered, refused, reply, t};

/// The owner answered thread `A` at generation 1; a merge with `B` moves the
/// set to one past the greater generation. `A`'s saved descriptor still finds
/// operation 1. The same words drafted on `B` at generation 1 are not that
/// operation, because before the merge `B` counted on its own: like another
/// draft from before the merge, they are refused naming it. From the merge on
/// a reply through either key is found through the other (§AR-store.2,
/// §AR-ledger.2.1, reading 2026-12-06).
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

    let replay = answered(h.press(&yes).await);
    assert_eq!(replay.operation, Some(OperationNumber(1)));
    assert!(!replay.attempted_now);

    for words in ["Yes, ten crates.", "And on Friday?"] {
        let why = refused(h.press(&reply(&h, b, 1, words)).await);
        assert!(
            why.starts_with("stale: found to be one thread with "),
            "{why}"
        );
    }

    let friday = answered(h.press(&reply(&h, a, 3, "And on Friday?")).await);
    assert_eq!(friday.operation, Some(OperationNumber(2)));
    let through_b = answered(h.press(&reply(&h, b, 3, "And on Friday?")).await);
    assert_eq!(through_b.operation, Some(OperationNumber(2)));
    assert!(!through_b.attempted_now);
    assert_eq!(h.net.submissions().len(), 2);
}
