//! An account's settings, played from the examples of §FS-sending.8,
//! §FS-record.4.3, §FS-privacy.1, §FS-record.3.7, §FS-record.7,
//! §FS-record.7.1, §FS-names.4.2, §FS-names.5, §FS-names.6 and
//! §FS-interfaces.7.

mod common;

use std::time::Duration;

use akoe_config::{MailAuth, QuotaLevel, Tls, VenueRef, fixture};
use akoe_model::diagnosis::Refusal;
use akoe_model::scope::{MailSelection, NetworkScope};
use akoe_model::{AttentionMode, Network, Room, Timestamp};
use common::{fails, load, mail_account, main_listing};

fn account<'c>(c: &'c akoe_config::Config, name: &str) -> &'c akoe_config::Account {
    c.account(&name.parse().unwrap()).unwrap()
}

#[test]
fn the_sender_allowlist_and_replies_off() {
    // §FS-sending.8's examples: mail-sourcing.toml says senders = ["crop-warden"] and
    // replies = false; --as rhei is refused, crop-warden's send goes on working.
    let file = mail_account(
        "mail-sourcing",
        "senders = [\"crop-warden\"]\nreplies = false",
    );
    let c = load(
        &main_listing(&["mail-sourcing"]),
        &[("mail-sourcing", &file)],
    );
    let a = account(&c, "mail-sourcing");
    assert!(!a.replies);
    assert_eq!(a.check_sender(&"crop-warden".parse().unwrap()), Ok(()));
    let refused = a.check_sender(&"rhei".parse().unwrap()).unwrap_err();
    assert_eq!(refused, Refusal::SenderNotAllowed("rhei".parse().unwrap()));
    assert_eq!(
        refused.to_string(),
        "rhei is not among this account's senders"
    );
    // An account that says nothing answers ephor, and lets no project send.
    let plain = load(
        &main_listing(&["mail-me"]),
        &[("mail-me", &mail_account("mail-me", ""))],
    );
    let m = account(&plain, "mail-me");
    assert!(m.replies && m.senders.is_empty());
}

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

#[test]
fn a_grant_that_ends_is_listed_a_week_before() {
    // §FS-privacy.1's example: mail-me's grant ends 2026-12-20 and the account declares a
    // week, so it is listed from 2026-12-13; mail-small's app password on
    // imap.example.org:993 states no end.
    let me = mail_account("mail-me", "expiry_warning_days = 7")
        .replace("[mail]\n", "[mail]\nauth = \"oauth\"\n");
    let small = mail_account("mail-small", "");
    let c = load(
        &main_listing(&["mail-me", "mail-small"]),
        &[("mail-me", &me), ("mail-small", &small)],
    );
    let a = account(&c, "mail-me");
    let at = |s: &str| s.parse::<Timestamp>().unwrap();
    let ends = at("2026-12-20T00:00:00Z");
    assert!(!a.expiry_listed(ends, at("2026-12-12T23:59:59Z")));
    assert!(a.expiry_listed(ends, at("2026-12-13T00:00:00Z")));
    assert_eq!(a.mail.as_ref().unwrap().auth, MailAuth::OAuth);
    let s = account(&c, "mail-small");
    let m = s.mail.as_ref().unwrap();
    assert_eq!(m.auth, MailAuth::AppPassword);
    assert_eq!(
        (m.imap.host.as_str(), m.imap.port, m.imap.tls),
        ("imap.example.org", 993, Tls::Implicit)
    );
    assert_eq!(m.login, "owner@example.org");
    assert!(m.smtp.is_none());
    // With no warning period, an end is listed only once it has passed.
    assert!(!s.expiry_listed(ends, at("2026-12-19T23:59:59Z")));
    assert!(s.expiry_listed(ends, at("2026-12-20T00:00:00Z")));
}

#[test]
fn a_keepers_maximum_lease_age() {
    // §FS-record.3.7's example: an exchange every 60 seconds gives 120; an account may set it.
    // §FS-record.3.7.1: every keeper, WhatsApp or Signal, exchanges every 60 seconds, so an
    // account whose file is silent takes 120.
    let keeper_exchange = Duration::from_secs(60);
    let c = load(fixture::MAIN, &fixture::ACCOUNTS);
    for keeper in ["wa-me", "signal-me", "wa-org"] {
        let a = account(&c, keeper);
        assert_eq!(a.max_lease_age_seconds, None, "{keeper}");
        assert_eq!(
            a.max_lease_age(keeper_exchange),
            Duration::from_secs(120),
            "{keeper}"
        );
    }
    // An account may set its own, a Signal account as well as a WhatsApp one.
    let signal =
        fixture::SIGNAL_ME.replace("\n\n[[scope]]", "\nmax_lease_age_seconds = 90\n\n[[scope]]");
    let set = fixture::WA_ME.replace("quota = ", "max_lease_age_seconds = 300\nquota = ");
    let mut accounts = fixture::ACCOUNTS.to_vec();
    accounts[1].1 = &set;
    accounts[2].1 = &signal;
    let c = load(fixture::MAIN, &accounts);
    for (keeper, seconds) in [("wa-me", 300), ("signal-me", 90), ("wa-org", 120)] {
        assert_eq!(
            account(&c, keeper).max_lease_age(keeper_exchange),
            Duration::from_secs(seconds),
            "{keeper}"
        );
    }
}

#[test]
fn a_chat_accounts_quiet() {
    // §FS-names.1.5: 12 hours unless the account sets another.
    let c = load(fixture::MAIN, &fixture::ACCOUNTS);
    assert_eq!(account(&c, "wa-me").quiet(), None);
    let set = fixture::WA_ME.replace("quota = ", "quiet_hours = 4\nquota = ");
    let mut accounts = fixture::ACCOUNTS.to_vec();
    accounts[1].1 = &set;
    let c = load(fixture::MAIN, &accounts);
    let wa = account(&c, "wa-me");
    assert_eq!(wa.quiet(), Some(Duration::from_secs(4 * 3_600)));
    assert!(wa.to_toml().contains("quiet_hours = 4\n"));
}

#[test]
fn attention_per_room_and_exclusion_by_name() {
    // §FS-record.7.1's example: the family group at all, two groups at addressed, the
    // delivery bot's chat excluded by name; a room nobody chose for is read as all. The
    // account chooses once, for every scope (§FS-record.7.1.1).
    let c = load(fixture::MAIN, &fixture::ACCOUNTS);
    let wa = account(&c, "wa-me");
    let family: Room = "whatsapp:120363000000000010@g.us".parse().unwrap();
    let busy: Room = "whatsapp:120363000000000011@g.us".parse().unwrap();
    let new: Room = "whatsapp:120363000000000099@g.us".parse().unwrap();
    assert_eq!(wa.mode_of(&family), AttentionMode::All);
    assert_eq!(wa.mode_of(&busy), AttentionMode::Addressed);
    assert_eq!(wa.mode_of(&new), AttentionMode::All);
    let rooms = wa.source(&"rooms".parse().unwrap()).unwrap();
    let NetworkScope::Chat(chat) = &rooms.scope.network else {
        panic!("a chat scope")
    };
    assert_eq!(chat.mode_of(&busy), AttentionMode::Addressed);
    let direct = wa.source(&"direct".parse().unwrap()).unwrap();
    let NetworkScope::Chat(d) = &direct.scope.network else {
        panic!("a chat scope")
    };
    assert_eq!(d.excluded[0].as_str(), "15550123@s.whatsapp.net");
    // The excluded chat is held by no scope; any other direct chat by wa-me-direct.
    assert!(
        wa.source_holding(VenueRef::Direct(&d.excluded[0]))
            .is_none()
    );
    let ana = "15550142@s.whatsapp.net".parse().unwrap();
    assert_eq!(
        wa.source_holding(VenueRef::Direct(&ana))
            .unwrap()
            .provider
            .as_str(),
        "wa-me-direct"
    );
    assert_eq!(
        wa.source_holding(VenueRef::Room(&busy))
            .unwrap()
            .provider
            .as_str(),
        "wa-me-rooms"
    );
    // On mail the exclusion names the sender's address, in lower case.
    let file = mail_account("mail-me", "").replace(
        "selection = \"all-delivered\"",
        "selection = \"all-delivered\"\nexcluded_senders = [\"Bot@Example.com\"]",
    );
    let m = load(&main_listing(&["mail-me"]), &[("mail-me", &file)]);
    let NetworkScope::Mail(ms) = &account(&m, "mail-me").sources[0].scope.network else {
        panic!("a mail scope")
    };
    assert_eq!(ms.excluded_senders, ["bot@example.com"]);
}

#[test]
fn the_declared_scope_with_its_start_date() {
    // §FS-record.7's example: slack-ag's start date is 2026-11-05, and stays so.
    let c = load(fixture::MAIN, &fixture::ACCOUNTS);
    let slack = account(&c, "slack-ag");
    for s in &slack.sources {
        assert_eq!(s.scope.start_date, Some("2026-11-05".parse().unwrap()));
    }
    // A mail scope that names no archive folder refuses settle (§FS-interfaces.1.3).
    let small = mail_account("mail-small", "").replace("archive = \"Archive\"\n", "");
    let m = load(&main_listing(&["mail-small"]), &[("mail-small", &small)]);
    assert_eq!(
        account(&m, "mail-small").sources[0].scope.archive_folder(),
        None
    );
}

#[test]
fn config_show_reads_the_mail_scope() {
    // §FS-interfaces.7's example: mail-me reads all delivered mail from the beginning,
    // its archive folder Archive, and Sent.
    let c = load(fixture::MAIN, &fixture::ACCOUNTS);
    let scopes = account(&c, "mail-me").scopes();
    let NetworkScope::Mail(m) = &scopes[0].network else {
        panic!("a mail scope")
    };
    assert_eq!(
        m.selection.describe(scopes[0].start_date),
        "all delivered mail, from the beginning"
    );
    assert_eq!(scopes[0].archive_folder(), Some("Archive"));
    assert_eq!(m.sent.as_deref(), Some("Sent"));
    assert_eq!(m.folders, ["INBOX"]);
    assert_eq!(scopes[0].owner[0].as_str(), "owner@example.org");
}

#[test]
fn the_owners_identities_across_accounts() {
    // §FS-names.4.2's example: the owner is in group G from +1 555 0100 and +1 555 0101.
    let wa = |id: &str| {
        format!("network = \"whatsapp\"\nidentity = \"{id}\"\n\n[[scope]]\nprovider = \"p{id}\"\nselection = \"both\"\n").replace("p+", "wa-")
    };
    let (a, b) = (wa("+15550100"), wa("+15550101"));
    let c = load(
        &main_listing(&["wa-a", "wa-b"]),
        &[("wa-a", &a), ("wa-b", &b)],
    );
    let owner: Vec<String> = c
        .owner_identities(Network::WhatsApp)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(owner, ["+15550100", "+15550101"]);
    let scope_owner = &account(&c, "wa-a").sources[0].scope.owner;
    assert_eq!(scope_owner.len(), 2);
    // §FS-names.5's example: report_from = "wa-a" for G removes wa-b's rows of it.
    let g: Room = "whatsapp:G@g.us".parse().unwrap();
    assert!(c.reports_room(&"wa-b".parse().unwrap(), &g));
    let main = format!(
        "{}[report_from]\n\"whatsapp:G@g.us\" = \"wa-a\"\n",
        main_listing(&["wa-a", "wa-b"])
    );
    let c = load(&main, &[("wa-a", &a), ("wa-b", &b)]);
    assert!(c.reports_room(&"wa-a".parse().unwrap(), &g));
    assert!(!c.reports_room(&"wa-b".parse().unwrap(), &g));
}

#[test]
fn a_thread_that_changes_scope_changes_source() {
    // §FS-names.6's example: mail-biz split by label; labelling a direct thread
    // `suppliers` moves it from mail-biz-direct to mail-biz-rooms.
    let base = mail_account("mail-biz-direct", "ownership = \"organization\"");
    let file = format!(
        "{}labels = \"none\"\nname = \"direct\"\n\n[[scope]]\nprovider = \"mail-biz-rooms\"\n\
         name = \"rooms\"\nfolders = [\"INBOX\"]\nsent = \"Sent\"\nselection = \"all-delivered\"\n\
         labels = [\"suppliers\"]\n",
        base.replace("archive = \"Archive\"\n", "")
    );
    let c = load(&main_listing(&["mail-biz"]), &[("mail-biz", &file)]);
    let a = account(&c, "mail-biz");
    let unlabelled = a
        .source_holding(VenueRef::MailThread { label: None })
        .unwrap();
    assert_eq!(unlabelled.provider.as_str(), "mail-biz-direct");
    let labelled = a.source_holding(VenueRef::MailThread {
        label: Some("suppliers"),
    });
    assert_eq!(labelled.unwrap().provider.as_str(), "mail-biz-rooms");
    assert!(
        a.source_holding(VenueRef::MailThread {
            label: Some("other")
        })
        .is_none()
    );
    let p = c.proposal();
    let private: Vec<&str> = p.private_sources.iter().map(|s| s.as_str()).collect();
    assert_eq!(private, ["mail-biz-direct"]);
}

#[test]
fn a_change_of_choices_is_a_new_scope_version() {
    // §FS-record.7.2: a change the person makes to the declared scope judges selection
    // again; a change that is not a choice of the scope does not.
    let v = |extra: &str, sel: &str| {
        let file = mail_account("mail-me", extra).replace("all-delivered", sel);
        load(&main_listing(&["mail-me"]), &[("mail-me", &file)]).accounts[0].sources[0]
            .scope
            .version
    };
    let base = v("", "all-delivered");
    assert_eq!(base, v("senders = [\"rhei\"]", "all-delivered"));
    assert_ne!(base, v("", "filtered\"\nstart_date = \"2026-11-05"));
    let c = load(fixture::MAIN, &fixture::ACCOUNTS);
    let NetworkScope::Mail(m) = &account(&c, "mail-me").sources[0].scope.network else {
        panic!("a mail scope")
    };
    assert_eq!(m.selection, MailSelection::AllDelivered);
}
