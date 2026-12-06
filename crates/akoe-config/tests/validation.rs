//! A configuration with a problem is refused whole, each problem naming its
//! file and key and quoting no value (§FS-privacy.2.3, §FS-record.7,
//! §FS-interfaces.2.2, §FS-interfaces.1.2).

mod common;

use akoe_config::fixture;
use common::{fails, mail_account, main_listing};

fn one(main: &str, file: &str) -> akoe_config::ConfigError {
    fails(main, &[("acct", file)])
}

fn main1() -> String {
    main_listing(&["acct"])
}

#[test]
fn each_problem_names_its_file_and_key() {
    let bad = mail_account("acct", "replies = \"no\"\nquota_warning = \"90%\"").replace(
        "selection = \"all-delivered\"",
        "selection = \"everything\"",
    );
    let e = one(&main1(), &bad);
    assert!(e.names("acct.toml", "replies"), "{e}");
    assert!(e.names("acct.toml", "quota_warning"), "{e}");
    assert!(e.names("acct.toml", "scope[0].selection"), "{e}");
    let text = e.to_string();
    assert!(
        text.starts_with(
            "/var/lib/akoe/.config/akoe/acct.toml:2:11: replies: expected true or false"
        )
    );
    assert!(
        !text.contains("everything") && !text.contains("\"no\""),
        "{text}"
    );
}

#[test]
fn no_value_is_quoted() {
    // §FS-privacy.2.3: an address or a group's id in the wrong place stays out of the log.
    let bad = "network = \"whatsapp\"\nsenders = \"ana@example.org\"\n\n[attention]\n\
               \"whatsapp:120363000000000010@g.us\" = \"loud\"\n\"mail:a@example.org/label/x\" = \"all\"\n\n\
               [[scope]]\nprovider = \"acct\"\nselection = \"named\"\ndirect = [\"Ana Example\"]\n";
    let text = one(&main1(), bad).to_string();
    for secret in [
        "ana@example.org",
        "120363000000000010",
        "a@example.org",
        "Ana Example",
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    assert!(
        text.contains("attention.<room>: expected all, addressed or none"),
        "{text}"
    );
    assert!(
        text.contains("attention.<room>: a room of this account is spelled whatsapp:"),
        "{text}"
    );
}

#[test]
fn a_secret_in_a_file_is_refused() {
    // §FS-privacy.1: the app password is typed at `akoe pair`, never in a file.
    let bad = mail_account("acct", "").replace("[mail]\n", "[mail]\npassword = \"hunter2\"\n");
    let e = one(&main1(), &bad);
    assert!(e.names("acct.toml", "mail.password"), "{e}");
    assert!(!e.to_string().contains("hunter2"));
}

#[test]
fn the_accounts_and_their_files_agree() {
    let e = fails(
        &main_listing(&["mail-me", "wa-me"]),
        &[
            ("mail-me", &mail_account("mail-me", "")),
            ("stray", "network = \"signal\"\n"),
        ],
    );
    let text = e.to_string();
    assert!(
        text.contains("stray.toml: not an account listed in akoe.toml's accounts"),
        "{text}"
    );
    assert!(
        text.contains("akoe.toml: accounts: lists wa-me, which has no file wa-me.toml"),
        "{text}"
    );
}

#[test]
fn a_provider_name_is_one_sources() {
    // §FS-interfaces.1.2: two sources both named alike would overwrite each other in ephor.
    let a = mail_account("akoe-mail", "");
    let b = mail_account("akoe-mail", "");
    let e = fails(
        &main_listing(&["mail-a", "mail-b"]),
        &[("mail-a", &a), ("mail-b", &b)],
    );
    assert!(e.names("mail-b.toml", "scope[0].provider"), "{e}");
    assert!(e.to_string().contains("already a source of mail-a"));
    let two = format!(
        "{}\n[[scope]]\nprovider = \"akoe-mail\"\nname = \"x\"\nfolders = [\"INBOX\"]\nselection = \"all-delivered\"\nlabels = [\"x\"]\n",
        a.replace(
            "selection = \"all-delivered\"",
            "selection = \"all-delivered\"\nlabels = \"none\""
        )
    );
    let e = one(&main1(), &two);
    assert!(e.names("acct.toml", "scope[1].provider"), "{e}");
}

#[test]
fn a_split_account_holds_each_conversation_once() {
    // §FS-names.6: a thread is reported by one source; the split must say which.
    let any_and_label = mail_account("acct", "")
        + "\n[[scope]]\nprovider = \"acct-rooms\"\nname = \"rooms\"\nfolders = [\"INBOX\"]\nselection = \"all-delivered\"\nlabels = [\"suppliers\"]\n";
    let e = one(&main1(), &any_and_label);
    assert!(e.names("acct.toml", "scope[1]"), "{e}");
    assert!(e.to_string().contains("gives every scope its labels"));
    let chat = "network = \"slack\"\nownership = \"organization\"\n\n[[scope]]\nprovider = \"a\"\nselection = \"both\"\n\n[[scope]]\nprovider = \"b\"\nname = \"rooms\"\nselection = \"rooms\"\n";
    let e = one(&main1(), chat);
    assert!(
        e.to_string()
            .contains("only one scope holds the rooms no other scope names"),
        "{e}"
    );
    let named = "network = \"slack\"\n\n[[scope]]\nprovider = \"a\"\nselection = \"named\"\nrooms = [\"slack:T1/C1\"]\n\n[[scope]]\nprovider = \"b\"\nname = \"b\"\nselection = \"named\"\nrooms = [\"slack:T1/C1\"]\n";
    assert!(
        one(&main1(), named)
            .to_string()
            .contains("named by one scope only")
    );
}

#[test]
fn ownership_rules() {
    // §FS-privacy.5.4: a personal source falls under me; §FS-interfaces.2.2: so does the
    // organization's direct scope. §FS-interfaces.2.2.1: `project` is refused on both.
    let own = fixture::WA_ME.replace("name = \"rooms\"", "name = \"rooms\"\nproject = \"rhei\"");
    let e = one(&main1(), &own);
    assert!(e.names("acct.toml", "scope[1].project"), "{e}");
    let direct =
        fixture::WA_ORG.replace("name = \"direct\"", "name = \"direct\"\nproject = \"rhei\"");
    let e = one(&main1(), &direct);
    assert!(e.names("acct.toml", "scope[2].project"), "{e}");
    assert!(e.to_string().contains("falls under me"));
    // An account that says no ownership is the owner's own, so the organization's
    // project scopes are refused once its `ownership` line is gone.
    let unsaid = fixture::WA_ORG.replace("ownership = \"organization\"\n", "");
    let e = one(&main1(), &unsaid);
    assert!(e.names("acct.toml", "scope[0].project"), "{e}");
    assert!(e.names("acct.toml", "scope[1].project"), "{e}");
    assert!(
        e.to_string().contains("belongs to me, never a project"),
        "{e}"
    );
    // The organization's direct scope is whichever catches the direct conversations no
    // other scope names: an unsplit `both`, or a mail scope with no labels or "none".
    let both = "network = \"slack\"\nownership = \"organization\"\n\n[[scope]]\nprovider = \"s\"\n\
                project = \"rhei\"\nselection = \"both\"\n";
    assert!(one(&main1(), both).names("acct.toml", "scope[0].project"));
    let org_mail = |labels: &str| {
        mail_account("acct", "ownership = \"organization\"").replace(
            "selection = \"all-delivered\"\n",
            &format!("selection = \"all-delivered\"\nproject = \"rhei\"\n{labels}"),
        )
    };
    for labels in ["", "labels = \"none\"\n"] {
        let e = one(&main1(), &org_mail(labels));
        assert!(e.names("acct.toml", "scope[0].project"), "{labels}: {e}");
        assert!(e.to_string().contains("falls under me"), "{e}");
    }
    let rooms = org_mail("labels = [\"suppliers\"]\n");
    let c = common::load(&main1(), &[("acct", &rooms)]);
    assert_eq!(
        c.accounts[0].sources[0].project.as_ref().unwrap().as_str(),
        "rhei"
    );
}

#[test]
fn settings_that_belong_to_another_network() {
    // §FS-record.3.7.1: only a keeper, WhatsApp or Signal, holds a lease; §FS-record.7.1.1:
    // a mail account chooses no attention per room.
    let wa =
        "network = \"whatsapp\"\nmax_lease_age_seconds = 0\n[mail]\naddress = \"o@example.org\"\n";
    let e = one(&main1(), wa);
    assert!(e.names("acct.toml", "max_lease_age_seconds"), "{e}");
    assert!(e.names("acct.toml", "mail"), "{e}");
    let mail = mail_account(
        "acct",
        "max_lease_age_seconds = 120\nquiet_hours = 4\n[attention]\n\"mail:a@example.org/label/x\" = \"all\"",
    );
    let e = one(&main1(), &mail);
    assert!(
        e.to_string()
            .contains("max_lease_age_seconds: only a keeper holds a lease"),
        "{e}"
    );
    assert!(
        e.to_string()
            .contains("quiet_hours: a mail account cuts no stream into episodes"),
        "{e}"
    );
    assert!(
        e.to_string()
            .contains("attention: a mail account chooses no attention per room"),
        "{e}"
    );
    for chat in ["slack", "discord", "matrix"] {
        let file = format!(
            "network = \"{chat}\"\nmax_lease_age_seconds = 120\n\n[[scope]]\nprovider = \"p\"\n\
             selection = \"rooms\"\n"
        );
        assert!(
            one(&main1(), &file)
                .to_string()
                .contains("max_lease_age_seconds: only a keeper holds a lease"),
            "{chat}"
        );
    }
    let edits = fixture::WA_ME.replace(
        "selection = \"rooms\"",
        "selection = \"rooms\"\nedit_window_days = 7",
    );
    assert!(
        one(&main1(), &edits)
            .to_string()
            .contains("only a network read again for edits")
    );
    // §FS-record.6.3.1: Matrix's sync delivers its edits, so it has no window either.
    let matrix = "network = \"matrix\"\n\n[[scope]]\nprovider = \"mx\"\nselection = \"rooms\"\n\
                  edit_window_days = 7\n";
    assert!(
        one(&main1(), matrix)
            .to_string()
            .contains("only a network read again for edits")
    );
}

#[test]
fn mail_scope_rules() {
    // §FS-record.7.2: the filtered scope reads from a start date.
    let filtered = mail_account("acct", "").replace("all-delivered", "filtered");
    assert!(one(&main1(), &filtered).names("acct.toml", "scope[0].start_date"));
    let twice = mail_account("acct", "").replace("[\"INBOX\"]", "[\"INBOX\", \"Archive\"]");
    assert!(
        one(&main1(), &twice)
            .to_string()
            .contains("Sent and the archive folder are each read once")
    );
    let none = mail_account("acct", "").replace("[\"INBOX\"]", "[]");
    assert!(one(&main1(), &none).names("acct.toml", "scope[0].folders"));
    let gmail = mail_account("acct", "").replace("imap.example.org", "imap.gmail.com");
    assert!(one(&main1(), &gmail).names("acct.toml", "mail.gmail"));
    let plaintext = mail_account("acct", "").replace(
        "host = \"imap.example.org\"",
        "host = \"imap.example.org\", tls = \"none\"",
    );
    assert!(
        one(&main1(), &plaintext)
            .to_string()
            .contains("there is no plaintext")
    );
    let missing = "network = \"mail\"\n";
    assert!(one(&main1(), missing).names("acct.toml", "mail"));
}

#[test]
fn a_syntax_error_names_the_line() {
    let e = one(&main1(), "network = \"mail\"\nreplies = = true\n");
    assert!(
        e.to_string()
            .starts_with("/var/lib/akoe/.config/akoe/acct.toml:2:"),
        "{e}"
    );
}
