//! The printer's proposals, played from the examples of §FS-interfaces.2,
//! §AR-forge.5, §FS-interfaces.1.2, §FS-loop.1 and §FS-privacy.5.1, and the
//! generated ten-source fixture (§AR-testing.4).

mod common;

use akoe_config::{fixture, rooms_seen};
use akoe_model::{AccountName, Room};
use common::{load, mail_account, main_listing};
use serde_json::json;

fn ten() -> akoe_config::Config {
    load(fixture::MAIN, &fixture::ACCOUNTS)
}

fn names(v: &[akoe_model::ProviderName]) -> Vec<&str> {
    v.iter().map(|p| p.as_str()).collect()
}

#[test]
fn the_mail_block_ephor_pastes() {
    // §FS-loop.1's example: the block, the private entry, me's claim and me's provider.
    let c = load(
        &main_listing(&["mail-me"]),
        &[("mail-me", &mail_account("mail-me", ""))],
    );
    let p = c.proposal();
    assert_eq!(
        p.sources_json(),
        [
            json!({"provider": "mail-me", "command": "/usr/bin/akoe-forge", "account": "mail-me",
                "scope": "all", "timeout_seconds": 60})
        ]
    );
    assert_eq!(p.private_json(), ["mail-me"]);
    assert_eq!(p.fallback_json(), json!({"me": ["mail-me"]}));
    assert_eq!(
        p.providers_json(),
        json!({"me": [{"provider": "custom-status", "command": "akoe attention",
                       "format": "answer"}]})
    );
}

#[test]
fn seven_blocks_from_mail_me_to_discord_ag_rooms() {
    // §AR-forge.5's and §FS-interfaces.2.3's example: the specs' seven sources, the
    // ten-source fixture without the organization's WhatsApp.
    let main = fixture::MAIN.replace(", \"wa-org\"]", "]");
    let c = load(&main, &fixture::ACCOUNTS[..5]);
    let p = c.proposal();
    let blocks: Vec<&str> = p.sources.iter().map(|b| b.provider.as_str()).collect();
    assert_eq!(blocks, &fixture::PROVIDERS[..7]);
    assert!(p.sources.iter().all(|b| b.command == "/usr/bin/akoe-forge"));
    let five = [
        "mail-me",
        "wa-me-direct",
        "wa-me-rooms",
        "signal-me",
        "slack-ag-direct",
    ];
    assert_eq!(p.private_json(), five);
    assert_eq!(p.fallback_json(), json!({"me": five}));
    assert_eq!(
        p.providers_json(),
        json!({"me": [{"provider": "custom-status", "command": "akoe attention",
                       "format": "answer"}]})
    );
    // The rooms seen, which `akoed` reads from the stores, sorted with who saw them.
    let slack: Room = "slack:T024BE7LD/C0123ABCD".parse().unwrap();
    let ag: AccountName = "slack-ag".parse().unwrap();
    let wa: Room = "whatsapp:120363000000000010@g.us".parse().unwrap();
    let me_acct: AccountName = "wa-me".parse().unwrap();
    let seen = rooms_seen([
        (wa.clone(), me_acct.clone()),
        (slack.clone(), ag.clone()),
        (slack.clone(), ag.clone()),
    ]);
    assert_eq!(seen, [(slack, vec![ag]), (wa, vec![me_acct])]);
}

#[test]
fn the_ten_source_fixture() {
    // §AR-testing.4's printer test: the private list is the personal sources plus each
    // organization account's direct scope; me's fallback likewise; the project scopes
    // are claimed by their projects (§FS-interfaces.2.2).
    let p = ten().proposal();
    let blocks: Vec<&str> = p.sources.iter().map(|b| b.provider.as_str()).collect();
    assert_eq!(blocks, fixture::PROVIDERS);
    assert_eq!(names(&p.private_sources), fixture::PRIVATE);
    assert_eq!(names(&p.fallback_sources["me"]), fixture::PRIVATE);
    assert_eq!(names(&p.fallback_sources["crop-warden"]), ["wa-org-crop"]);
    assert_eq!(names(&p.fallback_sources["rhei"]), ["wa-org-rhei"]);
    assert_eq!(p.fallback_sources.len(), 3);
    let timeouts: Vec<u32> = p.sources.iter().map(|b| b.timeout_seconds).collect();
    assert_eq!(timeouts, [60, 30, 30, 30, 60, 60, 60, 30, 30, 30]);
}

#[test]
fn an_unrelated_change_prints_the_same_bytes() {
    // §FS-interfaces.2.3: an eighth account, a new sender and a new quota leave every
    // existing block byte-identical, so saved sends on them stay recoverable.
    let before: Vec<String> = ten()
        .proposal()
        .sources_json()
        .iter()
        .map(ToString::to_string)
        .collect();
    let main = fixture::MAIN.replace("\"wa-org\"]", "\"wa-org\", \"mail-small\"]");
    let mail_me =
        fixture::MAIL_ME.replace("senders = [\"rhei\"]", "senders = [\"rhei\", \"ephor\"]");
    let wa_me = fixture::WA_ME.replace("quota = \"2 GiB\"", "quota = \"4 GiB\"");
    let small = mail_account("mail-small", "");
    let mut accounts = fixture::ACCOUNTS.to_vec();
    accounts[0].1 = &mail_me;
    accounts[1].1 = &wa_me;
    accounts.push(("mail-small", &small));
    let after: Vec<String> = load(&main, &accounts)
        .proposal()
        .sources_json()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(after.len(), 11);
    assert_eq!(&after[..10], &before[..]);
}

#[test]
fn splitting_an_account_keeps_its_block() {
    // §FS-interfaces.1.2: the unsplit account's block names scope `all`, so carving a
    // scope out of it later leaves that block byte-identical; only the new one is new.
    let unsplit = "network = \"slack\"\nownership = \"organization\"\n\n[[scope]]\n\
                   provider = \"slack-ag\"\nselection = \"both\"\n";
    let split = "network = \"slack\"\nownership = \"organization\"\n\n[[scope]]\n\
                 provider = \"slack-ag\"\nselection = \"direct\"\n\n[[scope]]\n\
                 provider = \"slack-ag-rooms\"\nname = \"rooms\"\nselection = \"rooms\"\n";
    let main = main_listing(&["slack-ag"]);
    let a = load(&main, &[("slack-ag", unsplit)])
        .proposal()
        .sources_json();
    let b = load(&main, &[("slack-ag", split)])
        .proposal()
        .sources_json();
    assert_eq!(a[0]["scope"], "all");
    assert_eq!(a[0].to_string(), b[0].to_string());
    assert_eq!(b[1]["scope"], "rooms");
}

#[test]
fn two_sources_of_one_account_name_it_with_their_scopes() {
    // §FS-interfaces.1.2's example: wa-me-direct and wa-me-rooms, one account.
    let p = ten().proposal();
    let v = p.sources_json();
    assert_eq!(
        v[1],
        json!({"provider": "wa-me-direct", "command": "/usr/bin/akoe-forge", "account": "wa-me",
               "scope": "direct", "timeout_seconds": 30})
    );
    assert_eq!(v[2]["account"], "wa-me");
    assert_eq!(v[2]["scope"], "rooms");
    // Renamed to chat-me, the source prints as a new block, and is private only as chat-me.
    let renamed = fixture::WA_ME.replace("provider = \"wa-me-rooms\"", "provider = \"chat-me\"");
    let mut accounts = fixture::ACCOUNTS.to_vec();
    accounts[1].1 = &renamed;
    let r = load(fixture::MAIN, &accounts).proposal();
    assert_eq!(r.sources[2].provider.as_str(), "chat-me");
    assert!(names(&r.private_sources).contains(&"chat-me"));
    assert!(!names(&r.private_sources).contains(&"wa-me-rooms"));
}

#[test]
fn a_split_slack_account_shares_its_connection() {
    // §FS-interfaces.2.2's first example: slack-ag-direct and slack-ag-rooms are one
    // account, so they share its token and fail together when it fails; a recipe on
    // slack-ag-direct answers direct conversations and not channels.
    let c = ten();
    let (direct, _) = c
        .source_by_provider(&"slack-ag-direct".parse().unwrap())
        .unwrap();
    let (rooms, _) = c
        .source_by_provider(&"slack-ag-rooms".parse().unwrap())
        .unwrap();
    assert_eq!(direct.name, rooms.name);
    let dm = "D0123ABCD".parse().unwrap();
    let channel: Room = "slack:T024BE7LD/C0123ABCD".parse().unwrap();
    let held = direct.source_holding(akoe_config::VenueRef::Direct(&dm));
    assert_eq!(held.unwrap().provider.as_str(), "slack-ag-direct");
    let held = direct.source_holding(akoe_config::VenueRef::Room(&channel));
    assert_eq!(held.unwrap().provider.as_str(), "slack-ag-rooms");
    let p = c.proposal();
    assert!(names(&p.private_sources).contains(&"slack-ag-direct"));
    assert!(!names(&p.private_sources).contains(&"slack-ag-rooms"));
    // A row key's provider resolves to its account and scope (§AR-rpc.2.2).
    let (acct, src) = c
        .source_by_provider(&"wa-me-direct".parse().unwrap())
        .unwrap();
    assert_eq!(
        (acct.name.as_str(), src.scope.name.as_str()),
        ("wa-me", "direct")
    );
    assert!(c.source_by_provider(&"chat-me".parse().unwrap()).is_none());
}

#[test]
fn ownership_decides_the_private_list() {
    // §FS-privacy.5.1's example: slack-ag-direct listed, slack-ag-rooms not; every
    // source of the owner's own accounts listed (§FS-privacy.5.2: wa-me-rooms too).
    let c = ten();
    let p = c.proposal();
    let private = names(&p.private_sources);
    assert!(private.contains(&"slack-ag-direct") && !private.contains(&"slack-ag-rooms"));
    assert!(private.contains(&"wa-me-direct") && private.contains(&"wa-me-rooms"));
    assert!(private.contains(&"mail-me"));
    // §FS-interfaces.2.1: each account is its own source, so one failing leaves the other.
    let wa = c
        .source_by_provider(&"wa-me-direct".parse().unwrap())
        .unwrap();
    let mail = c.source_by_provider(&"mail-me".parse().unwrap()).unwrap();
    assert_ne!(wa.0.name, mail.0.name);
}

#[test]
fn an_account_that_names_no_ownership_is_the_owners() {
    // §FS-interfaces.2.2.1: `ownership` is `own` when the file does not say, so every
    // source of the account is proposed private and claimed by me; an unsplit
    // organization account selecting `both` is its direct scope, wholly private under me.
    let own = mail_account("mail-x", "");
    let org = "network = \"slack\"\nownership = \"organization\"\n\n[[scope]]\n\
               provider = \"slack-x\"\nselection = \"both\"\n";
    let rooms = "network = \"discord\"\nownership = \"organization\"\n\n[[scope]]\n\
                 provider = \"discord-x\"\nselection = \"rooms\"\n";
    let c = load(
        &main_listing(&["mail-x", "slack-x", "discord-x"]),
        &[("mail-x", &own), ("slack-x", org), ("discord-x", rooms)],
    );
    let mail = c.account(&"mail-x".parse().unwrap()).unwrap();
    assert_eq!(mail.ownership, akoe_config::Ownership::Own);
    let p = c.proposal();
    assert_eq!(names(&p.private_sources), ["mail-x", "slack-x"]);
    assert_eq!(names(&p.fallback_sources["me"]), ["mail-x", "slack-x"]);
    assert_eq!(p.fallback_sources.len(), 1);
}

#[test]
fn a_project_scope_that_names_a_direct_chat_is_proposed_private() {
    // §FS-interfaces.2.2's second example: wa-org-crop and wa-org-rhei hold groups only;
    // had wa-org-crop named the supplier's direct chat, it would be proposed private and
    // the supplier's reply placed under crop-warden by its claim.
    let p = ten().proposal();
    let private = names(&p.private_sources);
    assert!(!private.contains(&"wa-org-crop") && !private.contains(&"wa-org-rhei"));
    assert!(private.contains(&"wa-org-direct"));
    let with_supplier = fixture::WA_ORG.replace(
        "rooms = [\"whatsapp:120363000000000021@g.us\"]",
        "rooms = [\"whatsapp:120363000000000021@g.us\"]\ndirect = [\"15550142@s.whatsapp.net\"]",
    );
    let mut accounts = fixture::ACCOUNTS.to_vec();
    accounts[5].1 = &with_supplier;
    let c = load(fixture::MAIN, &accounts);
    let p = c.proposal();
    assert!(names(&p.private_sources).contains(&"wa-org-crop"));
    assert_eq!(names(&p.fallback_sources["crop-warden"]), ["wa-org-crop"]);
    let org = c.account(&"wa-org".parse().unwrap()).unwrap();
    let supplier = "15550142@s.whatsapp.net".parse().unwrap();
    let held = org.source_holding(akoe_config::VenueRef::Direct(&supplier));
    assert_eq!(held.unwrap().provider.as_str(), "wa-org-crop");
    let other = "15550177@s.whatsapp.net".parse().unwrap();
    let held = org.source_holding(akoe_config::VenueRef::Direct(&other));
    assert_eq!(held.unwrap().provider.as_str(), "wa-org-direct");
}
