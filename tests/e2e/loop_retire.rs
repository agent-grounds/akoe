//! The `x` menu's retire action of §FS-loop.1.3, played through the pinned
//! ephor's own action machinery: the action pasted into the site's
//! `status.json` as the owner pastes it, offered on Ana's WhatsApp episode
//! under `me`, refused until it is confirmed, and run by `ephor actions run`
//! in `me`'s registry root, which holds no checkout, in the terminal ephor
//! hands over; the episode then leaves the next refresh (§FS-record.4.1,
//! §FS-loop.3.4).
//!
//! The world has no `akoe` user to `sudo` to, so its `bin/sudo` stands in for
//! sudo: it keeps where it ran, the row ephor named and the line it read as
//! the owner's password from the terminal it was handed, then runs the rest of
//! its command as the test's user.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use serde_json::{Value, json};

use crate::loop_pin;
use crate::loop_script::{self as fake, ANA};
use crate::loop_world::{World, said};

/// The action's name in ephor's menu, its description.
const RETIRE: &str = "retire in Akoe";
/// Where the stand-in sudo keeps each call.
const CALLS: &str = "sudo.calls";

#[test]
fn the_x_menus_retire_action_runs_in_mes_root_and_takes_the_episode_out() {
    let Some(ephor) = loop_pin::ephor("loop_retire") else {
        return;
    };
    let mut w = World::new(ephor);
    let row = ANA.row();
    fake::from_ana(&w.wa, "a1", "2026-12-01T08:00:00Z", "Friday?");
    w.content("Friday?");
    w.refresh_until("Ana's message", |w| w.row(&row).is_some());
    assert_eq!(w.listed(&row)["project"], "me", "the fallback claim");
    let root = w.dir().join("me");
    assert!(!root.join(".git").exists(), "me has no checkout");
    stand_in_sudo(w.dir());

    // §FS-loop.1.3: the owner adds the action to the site's `actions`; with
    // no `icon`, ephor refuses the whole `status.json`.
    let action = json!({
        "icon": "r", "description": RETIRE,
        "command": "sudo -u akoe akoe retire \"$EPHOR_ITEM_ID\"",
        "cwd": "root", "confirm": true,
        "when": {"kinds": ["msg"], "sources": ["mail-me", "wa-me-direct"]}
    });
    let mut status = w.status();
    let mut iconless = action.clone();
    iconless.as_object_mut().unwrap().remove("icon");
    status["actions"] = json!([iconless]);
    w.configure(status.clone());
    let out = w.ephor(&["feed", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
    assert!(
        said(&out).contains("missing field `icon`"),
        "{}",
        said(&out)
    );
    status["actions"] = json!([action]);
    w.configure(status);

    // The `x` menu offers it on the episode, ready, confirmed, in the terminal.
    let menu = w.json(&["actions", "--item", &row]);
    let offers = menu["offers"].as_array().expect("the menu lists offers");
    let offer = offers
        .iter()
        .find(|o| o["id"] == RETIRE)
        .unwrap_or_else(|| panic!("no {RETIRE:?} on {row}: {menu}"));
    assert_eq!(
        (&offer["kind"], &offer["gate"], &offer["cwd"]),
        (&json!("command"), &json!("ready"), &json!("root")),
        "{offer}"
    );
    assert_eq!(
        (&offer["confirm"], &offer["background"]),
        (&json!(true), &json!(false))
    );

    // Unconfirmed, ephor runs nothing.
    let out = w.ephor(&["actions", "run", RETIRE, "--item", &row, "--json"]);
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
    assert!(said(&out).contains("pass --yes"), "{}", said(&out));
    assert!(!w.dir().join(CALLS).exists(), "nothing ran");

    // Confirmed, it runs in me's root, where sudo reads the owner's password
    // from the terminal ephor handed over; `akoe retire` answers beside the
    // outcome (§FS-record.4.1).
    let (out, outcome) = run_confirmed(&w, &row);
    assert!(out.status.success(), "{}", said(&out));
    assert_eq!(outcome["ok"], true, "{outcome}");
    let ran = &outcome["steps"][0];
    assert_eq!(real(ran["cwd"].as_str().unwrap()), real(&root));
    let calls = std::fs::read_to_string(w.dir().join(CALLS)).unwrap();
    let expected = format!(
        "cwd {}\nitem {row}\nargs -u akoe akoe retire {row}\npassword owner-password\n",
        real(&root)
    );
    assert_eq!(calls, expected);
    let aside = String::from_utf8_lossy(&out.stderr);
    let answer = aside
        .find('{')
        .and_then(|at| serde_json::from_str::<Value>(&aside[at..]).ok());
    let unit = row.split_once(':').unwrap().1;
    assert_eq!(
        answer,
        Some(json!({"account": "wa-me", "unit": unit})),
        "{aside}"
    );

    // The next refresh lists the episode nowhere.
    w.refreshed();
    assert!(w.row(&row).is_none(), "{:?}", w.feed());
    let me = w.json(&["feed", "--project", "me"]);
    assert!(!me.to_string().contains(&row), "{me}");
    assert!(w.check() > 0);
}

/// `ephor actions run "retire in Akoe" --item <row> --yes --json`, the owner
/// typing a password on the terminal it hands over; what ran and its outcome.
fn run_confirmed(w: &World, row: &str) -> (std::process::Output, Value) {
    let mut child = w
        .ephor_command()
        .args(["actions", "run", RETIRE, "--item", row, "--yes", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ephor runs");
    let mut terminal = child.stdin.take().unwrap();
    terminal.write_all(b"owner-password\n").unwrap();
    drop(terminal);
    let out = child.wait_with_output().unwrap();
    let outcome = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("no outcome ({e}): {}", said(&out)));
    (out, outcome)
}

/// Writes the world's `bin/sudo`: it keeps its directory, `EPHOR_ITEM_ID`,
/// its arguments and the password line it reads, and runs the command after
/// `-u akoe`.
fn stand_in_sudo(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let calls = dir.join(CALLS);
    let body = format!(
        "#!/usr/bin/env bash\n\
         {{ echo \"cwd $(pwd -P)\"; echo \"item ${{EPHOR_ITEM_ID-unset}}\"; \
         echo \"args $*\"; }} > '{calls}'\n\
         [ \"${{1:-}}\" = -u ] && [ \"${{2:-}}\" = akoe ] || exit 1\n\
         shift 2\n\
         IFS= read -r password || exit 1\n\
         echo \"password $password\" >> '{calls}'\n\
         exec \"$@\"\n",
        calls = calls.display()
    );
    let path = dir.join("bin").join("sudo");
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `path` with its symbolic links resolved, as `pwd -P` prints it.
fn real(path: impl AsRef<Path>) -> String {
    std::fs::canonicalize(path).unwrap().display().to_string()
}
