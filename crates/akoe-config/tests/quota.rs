//! An account's record quota, played from §FS-record.4.3's example: how it
//! is written, its warning level, and when the record is full
//! (§FS-record.4.3.1).

mod common;

use akoe_config::{QuotaLevel, fixture};
use akoe_model::diagnosis::Refusal;
use common::{account, fails, load, mail_account, main_listing};

#[test]
fn a_two_gib_quota_and_its_warning_level() {
    // §FS-record.4.3's example: wa-me declares 2 GiB, and fails once it is reached.
    let c = load(fixture::MAIN, &fixture::ACCOUNTS);
    let q = account(&c, "wa-me").quota.unwrap();
    assert_eq!(q.bytes, 2_147_483_648);
    assert_eq!(q.warning, Some(1_932_735_283));
    assert_eq!(q.level(2_147_483_648), QuotaLevel::Full);
    assert_eq!(q.level(2_000_000_000), QuotaLevel::Warning);
    assert_eq!(
        Refusal::QuotaFull { bytes: q.bytes }.to_string(),
        "record quota 2147483648 bytes reached"
    );
    assert_eq!(account(&c, "mail-me").quota, None);
}

#[test]
fn how_a_quota_is_written_and_when_it_is_full() {
    // §FS-record.4.3.1: bytes, or a whole number with a binary unit; a warning the same way
    // or as 1% to 99% of the quota, below it and only beside one; full at the quota exactly.
    let main = main_listing(&["acct"]);
    let quota = |extra: &str| {
        let c = load(&main, &[("acct", &mail_account("acct", extra))]);
        c.accounts[0].quota.unwrap()
    };
    assert_eq!(quota("quota = 2147483648").bytes, 2_147_483_648);
    assert_eq!(quota("quota = \"2 GiB\"").bytes, 2_147_483_648);
    for (written, bytes) in [
        ("\"10 B\"", 10),
        ("\"3 KiB\"", 3 << 10),
        ("\"512 MiB\"", 512 << 20),
        ("\"1 TiB\"", 1 << 40),
    ] {
        assert_eq!(
            quota(&format!("quota = {written}")).bytes,
            bytes,
            "{written}"
        );
    }
    assert_eq!(
        quota("quota = 1000\nquota_warning = 999").warning,
        Some(999)
    );
    assert_eq!(
        quota("quota = 1000\nquota_warning = \"1%\"").warning,
        Some(10)
    );
    assert_eq!(
        quota("quota = 1000\nquota_warning = \"99%\"").warning,
        Some(990)
    );
    assert_eq!(
        quota("quota = \"1 KiB\"\nquota_warning = \"1 B\"").warning,
        Some(1)
    );
    assert_eq!(quota("quota = 1000").warning, None);
    for (bad, key) in [
        ("quota = \"2 gb\"", "quota"),
        ("quota = \"2.5 GiB\"", "quota"),
        ("quota = \"0 GiB\"", "quota"),
        ("quota = 0", "quota"),
        ("quota = 1000\nquota_warning = \"0%\"", "quota_warning"),
        ("quota = 1000\nquota_warning = \"100%\"", "quota_warning"),
        ("quota = 1000\nquota_warning = 1000", "quota_warning"),
        (
            "quota = \"1 KiB\"\nquota_warning = \"2 KiB\"",
            "quota_warning",
        ),
        ("quota_warning = 10", "quota_warning"),
    ] {
        let e = fails(&main, &[("acct", &mail_account("acct", bad))]);
        assert!(e.names("acct.toml", key), "{bad}: {e}");
    }
    let q = quota("quota = 1000\nquota_warning = \"90%\"");
    assert_eq!(q.level(900), QuotaLevel::Under);
    assert_eq!(q.level(901), QuotaLevel::Warning);
    assert_eq!(q.level(999), QuotaLevel::Warning);
    assert_eq!(q.level(1000), QuotaLevel::Full);
    assert!(
        q.admits(1000),
        "what leaves the record at the quota is recorded"
    );
    assert!(!q.admits(1001), "what would take it past is not");
}
