//! The scripted IMAP peer's commands on a selected folder: `FETCH`, `SEARCH`,
//! `STORE`, `COPY`, `MOVE`, `EXPUNGE`, `CLOSE` and `UNSELECT`, by sequence
//! number or by UID (§AR-testing.3, §AR-networks.4).
//!
//! A folder opened with `EXAMINE` is read-only: `STORE`, `MOVE` and
//! `EXPUNGE` are refused and a fetch without `.PEEK` sets no flag.

use super::commands::{Reply, Selected, Session};
use super::store::StoredMessage;
use super::{fetch, search};
use crate::proto::{Arg, SeqSet};

/// Carries out a command that needs a selected folder.
pub(crate) fn execute(s: &mut Session, tag: &str, verb: &str, args: &[Arg], by_uid: bool) -> Reply {
    let Some(Selected { folder, read_only }) = s.selected.as_ref() else {
        return match verb {
            "FETCH" | "SEARCH" | "STORE" | "COPY" | "MOVE" | "EXPUNGE" | "CLOSE" | "UNSELECT" => {
                Reply::tagged(tag, "BAD", "no folder selected")
            }
            _ => Reply::tagged(tag, "BAD", "unknown command"),
        };
    };
    let (folder, read_only) = (folder.clone(), *read_only);
    let changes = matches!(verb, "STORE" | "MOVE" | "EXPUNGE");
    if changes && read_only {
        return Reply::tagged(tag, "NO", "[READ-ONLY] the folder was opened with EXAMINE");
    }
    if verb == "MOVE" && !s.shared.config.offers_move {
        return Reply::tagged(tag, "BAD", "unknown command");
    }
    let set = || {
        args.first()
            .and_then(Arg::text)
            .and_then(|t| SeqSet::parse(&t))
    };
    match verb {
        "FETCH" => match (set(), args.get(1).map(fetch::parse_items)) {
            (Some(set), Some(Ok(items))) => {
                fetch_cmd(s, tag, &folder, read_only, &set, &items, by_uid)
            }
            _ => Reply::tagged(tag, "BAD", "a bad FETCH"),
        },
        "SEARCH" => match search::parse(args) {
            Ok(key) => search_cmd(s, tag, &folder, &key, by_uid),
            Err(e) => Reply::tagged(tag, "BAD", &e),
        },
        "STORE" => match set() {
            Some(set) => store_cmd(s, tag, &folder, &set, args.get(1..).unwrap_or(&[]), by_uid),
            None => Reply::tagged(tag, "BAD", "a bad STORE"),
        },
        "COPY" | "MOVE" => {
            let dest = args.get(1).and_then(Arg::text).unwrap_or_default();
            match set() {
                Some(set) => transfer(s, tag, &folder, &dest, &set, by_uid, verb == "MOVE"),
                None => Reply::tagged(tag, "BAD", "a bad set"),
            }
        }
        "EXPUNGE" => expunge(s, tag, &folder, if by_uid { set() } else { None }, true),
        "CLOSE" => {
            let reply = if read_only {
                Reply::tagged(tag, "OK", "CLOSE completed")
            } else {
                expunge(s, tag, &folder, None, false)
            };
            s.selected = None;
            reply
        }
        "UNSELECT" => {
            s.selected = None;
            Reply::tagged(tag, "OK", "UNSELECT completed")
        }
        _ => Reply::tagged(tag, "BAD", "unknown command"),
    }
}

fn in_set(
    set: &SeqSet,
    seq: u32,
    m: &StoredMessage,
    by_uid: bool,
    max_seq: u32,
    max_uid: u32,
) -> bool {
    if by_uid {
        set.contains(m.uid, max_uid)
    } else {
        set.contains(seq, max_seq)
    }
}

fn seq_of(i: usize) -> u32 {
    u32::try_from(i + 1).unwrap_or(u32::MAX)
}

fn fetch_cmd(
    s: &Session,
    tag: &str,
    folder: &str,
    read_only: bool,
    set: &SeqSet,
    items: &[fetch::Item],
    by_uid: bool,
) -> Reply {
    let mut state = s.shared.state();
    let Some(f) = state.folder_mut(folder) else {
        return Reply::tagged(tag, "NO", "the folder is gone");
    };
    let (max_seq, max_uid) = (f.max_seq(), f.max_uid());
    let mut out = Vec::new();
    for (i, m) in f.messages.iter_mut().enumerate() {
        if !in_set(set, seq_of(i), m, by_uid, max_seq, max_uid) {
            continue;
        }
        let (bytes, marks_seen) = fetch::render(seq_of(i), m, items, by_uid);
        out.extend_from_slice(&bytes);
        if marks_seen && !read_only {
            m.flags.insert("\\Seen".to_owned());
        }
    }
    out.extend_from_slice(format!("{tag} OK FETCH completed\r\n").as_bytes());
    Reply {
        bytes: out,
        after: super::commands::After::Nothing,
    }
}

fn search_cmd(s: &Session, tag: &str, folder: &str, key: &search::Key, by_uid: bool) -> Reply {
    let state = s.shared.state();
    let Some(f) = state.folder(folder) else {
        return Reply::tagged(tag, "NO", "the folder is gone");
    };
    let (max_seq, max_uid) = (f.max_seq(), f.max_uid());
    let hits: Vec<String> = f
        .messages
        .iter()
        .enumerate()
        .filter(|(i, m)| search::matches(key, seq_of(*i), m, max_uid, max_seq))
        .map(|(i, m)| if by_uid { m.uid } else { seq_of(i) }.to_string())
        .collect();
    let sep = if hits.is_empty() { "" } else { " " };
    Reply::new(format!(
        "* SEARCH{sep}{}\r\n{tag} OK SEARCH completed\r\n",
        hits.join(" ")
    ))
}

fn store_cmd(
    s: &Session,
    tag: &str,
    folder: &str,
    set: &SeqSet,
    args: &[Arg],
    by_uid: bool,
) -> Reply {
    let op = args.first().map(Arg::upper).unwrap_or_default();
    let values: Vec<String> = match args.get(1) {
        Some(Arg::List(items)) => items.iter().filter_map(Arg::text).collect(),
        Some(a) => a.text().into_iter().collect(),
        None => Vec::new(),
    };
    let silent = op.ends_with(".SILENT");
    let op = op.trim_end_matches(".SILENT");
    let labels = op.ends_with("X-GM-LABELS");
    if labels && !s.shared.config.gmail {
        return Reply::tagged(tag, "BAD", "unknown STORE item");
    }
    let mut state = s.shared.state();
    let Some(f) = state.folder_mut(folder) else {
        return Reply::tagged(tag, "NO", "the folder is gone");
    };
    let (max_seq, max_uid) = (f.max_seq(), f.max_uid());
    let mut out = String::new();
    for (i, m) in f.messages.iter_mut().enumerate() {
        if !in_set(set, seq_of(i), m, by_uid, max_seq, max_uid) {
            continue;
        }
        let target = if labels { &mut m.labels } else { &mut m.flags };
        match op.chars().next() {
            Some('+') => target.extend(values.iter().cloned()),
            Some('-') => target.retain(|v| !values.contains(v)),
            _ => *target = values.iter().cloned().collect(),
        }
        if !silent {
            let flags: Vec<&str> = m.flags.iter().map(String::as_str).collect();
            out.push_str(&format!(
                "* {} FETCH (UID {} FLAGS ({}))\r\n",
                seq_of(i),
                m.uid,
                flags.join(" ")
            ));
        }
    }
    out.push_str(&format!("{tag} OK STORE completed\r\n"));
    Reply::new(out)
}

fn transfer(
    s: &Session,
    tag: &str,
    folder: &str,
    dest: &str,
    set: &SeqSet,
    by_uid: bool,
    remove: bool,
) -> Reply {
    let mut state = s.shared.state();
    let Some(dv) = state.folder(dest).map(|d| d.uidvalidity) else {
        return Reply::tagged(tag, "NO", "[TRYCREATE] no such folder");
    };
    let Some(f) = state.folder_mut(folder) else {
        return Reply::tagged(tag, "NO", "the folder is gone");
    };
    let (max_seq, max_uid) = (f.max_seq(), f.max_uid());
    let mut picked = Vec::new();
    for (i, m) in f.messages.iter().enumerate() {
        if in_set(set, seq_of(i), m, by_uid, max_seq, max_uid) {
            picked.push((seq_of(i), m.clone()));
        }
    }
    if remove {
        let gone: Vec<u32> = picked.iter().map(|(_, m)| m.uid).collect();
        f.messages.retain(|m| !gone.contains(&m.uid));
    }
    let Some(d) = state.folder_mut(dest) else {
        return Reply::tagged(tag, "NO", "[TRYCREATE] no such folder");
    };
    let mut src = Vec::new();
    let mut dst = Vec::new();
    for (_, m) in &picked {
        src.push(m.uid.to_string());
        dst.push(
            d.add(m.raw.clone(), m.internal_date, m.flags.clone())
                .to_string(),
        );
    }
    let verb = if remove { "MOVE" } else { "COPY" };
    let mut out = String::new();
    if !picked.is_empty() {
        let code = format!("[COPYUID {dv} {} {}]", src.join(","), dst.join(","));
        if remove {
            out.push_str(&format!("* OK {code}\r\n"));
            for (seq, _) in picked.iter().rev() {
                out.push_str(&format!("* {seq} EXPUNGE\r\n"));
            }
            out.push_str(&format!("{tag} OK {verb} completed\r\n"));
        } else {
            out.push_str(&format!("{tag} OK {code} {verb} completed\r\n"));
        }
    } else {
        out.push_str(&format!("{tag} OK {verb} completed\r\n"));
    }
    Reply::new(out)
}

fn expunge(s: &Session, tag: &str, folder: &str, only: Option<SeqSet>, report: bool) -> Reply {
    let mut state = s.shared.state();
    let Some(f) = state.folder_mut(folder) else {
        return Reply::tagged(tag, "NO", "the folder is gone");
    };
    let max_uid = f.max_uid();
    let mut out = String::new();
    let mut i = 0;
    while i < f.messages.len() {
        let m = &f.messages[i];
        let chosen = only.as_ref().is_none_or(|set| set.contains(m.uid, max_uid));
        if chosen && m.flags.contains("\\Deleted") {
            f.messages.remove(i);
            if report {
                out.push_str(&format!("* {} EXPUNGE\r\n", i + 1));
            }
        } else {
            i += 1;
        }
    }
    let verb = if report { "EXPUNGE" } else { "CLOSE" };
    out.push_str(&format!("{tag} OK {verb} completed\r\n"));
    Reply::new(out)
}
