//! Mail on GreenMail: a refresh leaves the mail unread (§FS-record.5); `s`
//! moves a thread to Archive and a later reply still arrives in it
//! (§FS-interfaces.3.3); and `akoe send --label suppliers` puts its thread,
//! and the supplier's later reply in it, in the label room with no label act
//! at the server (§FS-names.3.3).

use akoe_testkit::Akoed;
use akoe_testkit::ephor::{self, source_block};
use serde_json::Value;

use crate::greenmail::{GreenMail, OWNER_SECRET, SUPPLIER};
use crate::plain::{Plain, deliver};

const OWNER: &str = "owner@example.org";

const MAIN: &str = "accounts = [\"mail-me\"]\n\n[identities]\nmail = [\"owner@example.org\"]\n";

/// `mail-me` on the container, all delivered mail plus Sent and Archive,
/// with the folders an owner's other client made; started.
struct World {
    d: Akoed,
    g: GreenMail,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::Builder::new()
        .prefix("akoe-gm")
        .tempdir()
        .unwrap();
    let g = GreenMail::start(dir.path());
    let mut owner = Plain::login(g.imap, OWNER, OWNER_SECRET);
    owner.run("CREATE Archive");
    owner.run("CREATE Sent");
    owner.logout();
    let mut d = Akoed::new().expect("the test binaries are built");
    let account = format!(
        "network = \"mail\"\nsenders = [\"crop-warden\"]\n\n[mail]\naddress = \"{OWNER}\"\n\
         imap = {{ host = \"127.0.0.1\", port = {}, tls = \"implicit\" }}\n\
         smtp = {{ host = \"127.0.0.1\", port = {}, tls = \"implicit\" }}\n\
         ca_file = {:?}\n\n[[scope]]\nprovider = \"mail-me\"\nfolders = [\"INBOX\"]\n\
         sent = \"Sent\"\narchive = \"Archive\"\nselection = \"all-delivered\"\n",
        g.imaps,
        g.smtps,
        g.ca.to_str().unwrap()
    );
    d.write_config(MAIN, &[("mail-me", &account)]).unwrap();
    let secrets = d.secrets_dir("mail-me");
    std::fs::create_dir_all(&secrets).unwrap();
    std::fs::write(secrets.join("secret"), format!("{OWNER_SECRET}\n")).unwrap();
    d.start().unwrap();
    World { d, g, _dir: dir }
}

impl World {
    fn messages(&self) -> Vec<Value> {
        let block = source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
        let out = self
            .d
            .forge(&["messages"], &ephor::messages(&block, "").to_string())
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn settle(&self, id: &str) -> (i32, String) {
        let block = source_block("mail-me", "akoe-forge", "mail-me", "all", 60);
        let out = self
            .d
            .forge(&["settle"], &ephor::settle(&block, "", id).to_string())
            .unwrap();
        let said = String::from_utf8_lossy(if out.status.success() {
            &out.stdout
        } else {
            &out.stderr
        });
        (out.status.code().unwrap_or(-1), said.trim().to_owned())
    }

    fn owner(&self) -> Plain {
        Plain::login(self.g.imap, OWNER, OWNER_SECRET)
    }
}

/// The supplier's mail to the owner, `in_reply_to` another where given.
fn supplier(id: &str, text: &str, in_reply_to: Option<&str>) -> String {
    let thread = in_reply_to.map_or(String::new(), |r| {
        format!("In-Reply-To: {r}\r\nReferences: {r}\r\n")
    });
    format!(
        "Message-ID: {id}\r\nFrom: {}\r\nTo: {OWNER}\r\nSubject: Crates\r\n{thread}\
         Date: Tue, 01 Dec 2026 09:00:00 +0000\r\n\r\n{text}\r\n",
        SUPPLIER.0
    )
}

fn texts(c: &Value) -> Vec<String> {
    c["threads"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["text"].as_str().unwrap().trim_end().to_owned())
        .collect()
}

#[test]
fn s_moves_a_greenmail_thread_to_archive_and_a_later_reply_arrives_in_it() {
    // §FS-interfaces.3.3, on an ordinary IMAP server.
    if !crate::enabled() {
        return;
    }
    let w = world();
    let first = supplier("<a1@supplier.example.org>", "Ten crates?", None);
    deliver(w.g.smtp, SUPPLIER.0, OWNER, &first);
    let answer = w.messages();
    assert_eq!(answer.len(), 1, "{answer:#?}");
    assert_eq!(answer[0]["id"], "k1");
    assert_eq!(texts(&answer[0]), ["Ten crates?"]);
    // §FS-record.5: the read left the mail unread.
    let mut owner = w.owner();
    owner.run("EXAMINE INBOX");
    let flags = owner.run("FETCH 1:* (FLAGS)");
    assert!(!flags.contains("\\Seen"), "{flags}");
    assert_eq!(w.settle("k1"), (0, "{}".to_owned()));
    assert_eq!((owner.count("INBOX"), owner.count("Archive")), (0, 1));
    assert_eq!(
        w.settle("k1"),
        (0, "{}".to_owned()),
        "a repeat answers {{}}"
    );
    let reply = supplier(
        "<a2@supplier.example.org>",
        "Shipped.",
        Some("<a1@supplier.example.org>"),
    );
    deliver(w.g.smtp, SUPPLIER.0, OWNER, &reply);
    let answer = w.messages();
    assert_eq!(answer.len(), 1, "{answer:#?}");
    assert_eq!(answer[0]["id"], "k1");
    assert_eq!(texts(&answer[0]), ["Ten crates?", "Shipped."]);
    owner.logout();
}

#[test]
fn a_label_send_puts_the_thread_and_the_reply_in_its_room_with_no_label_act() {
    // §FS-names.3.3: the room is Akoe's record, never a label at the server.
    if !crate::enabled() {
        return;
    }
    let w = world();
    let body = w.d.home().join("lead.txt");
    std::fs::write(&body, "Can you quote 40 crates?").unwrap();
    let out =
        w.d.akoe(
            &[
                "send",
                "--account",
                "mail-me",
                "--as",
                "crop-warden",
                "--key",
                "lead-12",
                "--to",
                SUPPLIER.0,
                "--subject",
                "Lead 12",
                "--label",
                "suppliers",
                "--body-file",
                body.to_str().unwrap(),
            ],
            None,
        )
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut theirs = Plain::login(w.g.imap, SUPPLIER.0, SUPPLIER.1);
    theirs.run("EXAMINE INBOX");
    let header = theirs.run("FETCH 1 (BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])");
    theirs.logout();
    let at = header.find('<').expect("the mail carries its Message-ID");
    let id = &header[at..=at + header[at..].find('>').unwrap()];
    let reply = supplier("<q1@supplier.example.org>", "€4 a crate.", Some(id));
    deliver(w.g.smtp, SUPPLIER.0, OWNER, &reply);
    let answer = w.messages();
    assert_eq!(answer.len(), 1, "{answer:#?}");
    assert_eq!(answer[0]["room"], "mail:owner@example.org/label/suppliers");
    assert_eq!(
        texts(&answer[0]).last().map(String::as_str),
        Some("€4 a crate.")
    );
    let mut owner = w.owner();
    for folder in ["INBOX", "Sent"] {
        owner.run(&format!("EXAMINE {folder}"));
        if owner.count(folder) > 0 {
            let flags = owner.run("FETCH 1:* (FLAGS)");
            assert!(!flags.contains("suppliers"), "{folder}: {flags}");
        }
    }
    owner.logout();
}
