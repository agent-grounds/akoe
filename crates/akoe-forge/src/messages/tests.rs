//! The mapping of units onto ephor's conversations (§AR-forge.2).

use super::*;
use akoe_model::message::file_kind;
use akoe_model::{ConversationId, UnitKind};
use serde_json::json;

fn p<T: std::str::FromStr>(s: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    s.parse().unwrap()
}

fn view(author: &str, when: &str, text: &str) -> MessageView {
    MessageView {
        author: p(author),
        author_name: None,
        mine: false,
        when: p(when),
        text: text.into(),
        attachments: None,
        reactions: None,
        task: None,
        revision: 1,
        edited: false,
        deleted: false,
        operation: None,
        as_project: None,
    }
}

fn unit(id: &str, title: &str, messages: Vec<MessageView>) -> UnitView {
    UnitView {
        id: p::<ConversationId>(id),
        kind: UnitKind::Episode,
        title: title.into(),
        url: None,
        updated_at: messages
            .last()
            .map_or(p("2026-12-05T09:30:00Z"), |m| m.when),
        room: None,
        reasons: vec![],
        messages,
        reply: None,
    }
}

#[test]
fn an_edit_keeps_author_and_when_with_unmarked_words() {
    // §AR-forge.2's first example: "€100" edited to "€1,000" on Signal.
    let mut edited = view("+15550142", "2026-12-04T18:02:11.123Z", "€1,000");
    edited.revision = 2;
    edited.edited = true;
    let answer = MessagesAnswer {
        precision: TimePrecision::Millis,
        units: vec![unit("+15550142~2", "Ana: €1,000", vec![edited])],
    };
    let printed = serde_json::to_value(conversations(answer)).unwrap();
    let m = &printed[0]["threads"][0]["messages"][0];
    assert_eq!(m["author"], "+15550142");
    assert_eq!(m["when"], "2026-12-04T18:02:11.123Z");
    assert_eq!(m["text"], "€1,000");
    assert_eq!(m["revision"], 2);
    assert_eq!(m["edited"], true);
    assert_eq!(m["deleted"], false);
}

#[test]
fn a_closed_episode_carries_no_descriptor_and_the_new_one_does() {
    // §AR-forge.2's second example: Ana's uncaptioned photo opens ~4.
    let mut mine = view("+15550100", "2026-12-04T21:00:00Z", "See you Friday");
    mine.mine = true;
    let mut photo = view("+15550142", "2026-12-05T09:30:00Z", "");
    photo.attachments = Some(vec![Attachment {
        name: file_kind::PHOTO.into(),
        media_type: Some("image/jpeg".into()),
        size: Some(48_213),
    }]);
    let mut newest = unit("15550142@s.whatsapp.net~4", "Ana: [photo]", vec![photo]);
    newest.reply = Some(ReplyDescriptor::new(
        p("0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60"),
        akoe_model::ConversationKey(22),
        akoe_model::Generation(10),
    ));
    let answer = MessagesAnswer {
        precision: TimePrecision::Seconds,
        units: vec![
            unit(
                "15550142@s.whatsapp.net~3",
                "Ana: Are you free?",
                vec![mine],
            ),
            newest,
        ],
    };
    let printed = serde_json::to_value(conversations(answer)).unwrap();
    assert_eq!(printed[0]["id"], "15550142@s.whatsapp.net~3");
    assert!(printed[0]["threads"][0].get("reply").is_none());
    assert!(printed[0].get("terminal").is_none());
    assert_eq!(printed[1]["title"], "Ana: [photo]");
    assert_eq!(printed[1]["reasons"], json!([]));
    assert_eq!(printed[1]["threads"].as_array().unwrap().len(), 1);
    assert_eq!(
        printed[1]["threads"][0]["reply"],
        json!({"akoe": 1, "account": "0b6e5a1c-0b3d-4c5e-9f7a-1b2c3d4e5f60",
            "conversation": 22, "generation": 10})
    );
    assert_eq!(
        printed[1]["threads"][0]["messages"][0]["attachments"],
        json!([{"name": "photo", "media_type": "image/jpeg", "size": 48213}])
    );
}

#[test]
fn one_authors_messages_at_one_instant_are_told_apart_the_same_every_time() {
    // §AR-forge.2: the later in native order gains the precision's smallest step.
    let units = || {
        vec![unit(
            "k1",
            "Order 12",
            vec![
                view("orders@supplier.example.org", "2026-10-07T09:14:00Z", "One"),
                view("bo@example.org", "2026-10-07T09:14:00Z", "Other author"),
                view("orders@supplier.example.org", "2026-10-07T09:14:00Z", "Two"),
                view(
                    "orders@supplier.example.org",
                    "2026-10-07T09:14:01Z",
                    "Three",
                ),
            ],
        )]
    };
    let whens = |precision| {
        let answer = MessagesAnswer {
            precision,
            units: units(),
        };
        conversations(answer)[0].threads[0]
            .messages
            .iter()
            .map(|m| m.when.to_string())
            .collect::<Vec<_>>()
    };
    let seconds = whens(TimePrecision::Seconds);
    assert_eq!(
        seconds,
        [
            "2026-10-07T09:14:00Z",
            "2026-10-07T09:14:00Z",
            "2026-10-07T09:14:01Z",
            "2026-10-07T09:14:02Z"
        ]
    );
    assert_eq!(whens(TimePrecision::Seconds), seconds);
    assert_eq!(
        whens(TimePrecision::Micros)[2],
        "2026-10-07T09:14:00.000001Z"
    );
}

#[test]
fn what_only_akoe_thread_shows_stays_out() {
    // §FS-names.3.4: nothing in the forge answer names the project.
    let mut sent = view(
        "owner@example.org",
        "2026-10-13T14:02:11Z",
        "Seed potatoes?",
    );
    sent.mine = true;
    sent.operation = Some(akoe_model::OperationNumber(41));
    sent.as_project = Some(p("crop-warden"));
    sent.task = Some(TaskState::Open);
    let answer = MessagesAnswer {
        precision: TimePrecision::Seconds,
        units: vec![unit("k9", "Seed potatoes", vec![sent])],
    };
    let printed = serde_json::to_value(conversations(answer)).unwrap();
    let m = &printed[0]["threads"][0]["messages"][0];
    assert!(m.get("as").is_none() && m.get("operation").is_none());
    assert!(m.get("react").is_none());
    assert_eq!(m["task"], json!({"state": "open"}));
    assert!(m.get("attachments").is_none());
}
