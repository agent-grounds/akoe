//! Tests of the TOML walk: every problem names its file, place and key, and
//! none quotes a value (§FS-interfaces.7, §FS-privacy.2.3).

use super::*;

fn walk(text: &str, f: impl FnOnce(&mut Doc<'_>, Table<'_, '_>)) -> Vec<String> {
    let file = Path::new("t.toml");
    let mut doc = Doc::new(file, text);
    if let Some(root) = doc.parse() {
        f(&mut doc, Table::root(&root));
    }
    doc.problems.iter().map(ToString::to_string).collect()
}

#[test]
fn a_syntax_error_names_the_line() {
    let p = walk("a = 1\nb = = 2\n", |_, _| {});
    assert_eq!(p.len(), 1);
    assert!(p[0].starts_with("t.toml:2:"), "{p:?}");
}

#[test]
fn a_wrong_type_names_the_key_and_never_the_value() {
    // §FS-privacy.2.3: an address written where a list belongs stays out of the problem.
    let p = walk("\n\nsenders = \"ana@example.org\"\n", |doc, mut t| {
        let item = t.take("senders").unwrap();
        assert!(item.array(doc).is_none());
        t.finish(doc);
    });
    assert_eq!(p, ["t.toml:3:11: senders: expected an array, found string"]);
}

#[test]
fn unknown_and_secret_keys_are_refused() {
    // §FS-privacy.1: an app password is typed at `akoe pair`, never written in a file.
    let p = walk(
        "replies = true\nrepiles = false\npassword = \"x\"\n\"a@b\" = 1\n",
        |doc, mut t| {
            t.take("replies");
            t.finish(doc);
        },
    );
    assert_eq!(p.len(), 3, "{p:?}");
    assert_eq!(p[0], "t.toml:2:1: repiles: unknown key");
    assert!(p[1].starts_with("t.toml:3:1: password: a secret never goes"));
    assert_eq!(p[2], "t.toml:4:1: <key>: unknown key");
}

#[test]
fn a_missing_key_under_a_table_points_at_the_table() {
    let p = walk("[mail]\nlogin = \"x\"\n", |doc, mut t| {
        let mut m = t.take("mail").unwrap().table(doc).unwrap();
        assert!(m.require(doc, "address").is_none());
        m.take("login");
        m.finish(doc);
        assert!(t.require(doc, "network").is_none());
        t.finish(doc);
    });
    assert_eq!(p.len(), 2, "{p:?}");
    assert!(p[0].ends_with(": mail.address: missing"), "{p:?}");
    assert_eq!(p[1], "t.toml: network: missing");
}

#[test]
fn dates_and_numbers_are_checked() {
    let p = walk(
        "a = 2026-11-05\nb = \"2026-11-05\"\nc = 2026-11-05T08:00:00Z\nd = 0\ne = 0x10\n",
        |doc, mut t| {
            let d: CalendarDate = "2026-11-05".parse().unwrap();
            assert_eq!(t.take("a").unwrap().date(doc), Some(d));
            assert_eq!(t.take("b").unwrap().date(doc), Some(d));
            assert_eq!(t.take("c").unwrap().date(doc), None);
            assert_eq!(t.take("d").unwrap().uint(doc, 1), None);
            assert_eq!(t.take("e").unwrap().uint(doc, 1), Some(16));
            t.finish(doc);
        },
    );
    assert_eq!(p.len(), 2, "{p:?}");
    assert!(p[0].contains("c: a start date is a calendar date"));
    assert!(p[1].contains("d: expected a whole number of at least 1"));
}
