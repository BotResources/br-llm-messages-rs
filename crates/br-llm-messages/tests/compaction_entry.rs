mod common;
mod compaction_support;

use br_llm_messages::{
    Compaction, CompactionProducer, Conversation, ErrorCode, IncomingEntry, ProjectedThread,
    RecordSet, TurnEntry, TurnEntryKind,
};
use common::Raw as _;
use common::{aid, at, eid, oj, refused};
use compaction_support::*;
use serde_json::{Value, json};

fn s<T: ToString>(value: T) -> String {
    value.to_string()
}

#[test]
fn given_a_compaction_when_built_then_its_fields_are_kept_and_it_has_no_author() {
    let entry = native(5, TARGET, 4).with_observed_at(at(1));

    assert_eq!(entry.id(), eid(5));
    assert_eq!(entry.agent(), aid(TARGET));
    assert_eq!(entry.summary(), "what happened so far");
    assert_eq!(entry.covers_up_to(), eid(4));
    assert_eq!(
        entry.replay(),
        Some(&common::signature("opaque-summary-state"))
    );
    let producer = entry.producer().unwrap();
    assert_eq!(
        (producer.platform(), producer.model()),
        ("anthropic", "claude-model")
    );
    assert_eq!(entry.observed_at(), Some(&at(1)));
    assert_eq!(TurnEntry::from(entry).kind(), TurnEntryKind::Compaction);
}

#[test]
fn given_a_blank_summary_when_built_then_invalid_content_at_summary() {
    let error = refused(Compaction::new(eid(5), aid(TARGET), " \n\t", eid(4)));

    assert_eq!(error.code(), ErrorCode::InvalidContent);
    assert_eq!(error.object_id(), Some(eid(5).as_uuid()));
    assert_eq!(error.location(), Some("summary"));
}

#[test]
fn given_a_producer_with_a_blank_platform_or_model_when_built_then_invalid_content_at_that_field() {
    for (platform, model, field) in [
        ("", "m", "platform"),
        (" \t", "m", "platform"),
        ("p", "", "model"),
        ("p", " \n", "model"),
    ] {
        let error = refused(CompactionProducer::new(platform, model));

        assert_eq!(error.code(), ErrorCode::InvalidContent);
        assert_eq!(error.location(), Some(field));
    }
    assert!(CompactionProducer::new("p", "m").is_ok());
}

#[test]
fn given_a_full_compaction_when_serialized_then_the_golden_holds_and_it_reloads() {
    let entry: TurnEntry = native(5, TARGET, 4).with_observed_at(at(1)).into();
    let golden = json!({
        "type": "compaction", "id": s(eid(5)), "agent": s(aid(TARGET)),
        "summary": "what happened so far", "covers_up_to": s(eid(4)),
        "replay": {"format": "anthropic.signature", "payload": {"type": "text", "value": "opaque-summary-state"}},
        "producer": {"platform": "anthropic", "model": "claude-model"},
        "observed_at": "2026-10-23T08:00:01.12Z",
    });

    assert_eq!(entry.to_value().unwrap().raw(), golden);
    assert_eq!(TurnEntry::from_value(oj(golden.clone())).unwrap(), entry);
    assert_eq!(
        IncomingEntry::from_value(oj(golden)).unwrap(),
        IncomingEntry::try_from(entry).unwrap()
    );
}

fn minimal() -> Value {
    json!({"type": "compaction", "id": s(eid(5)), "agent": s(aid(TARGET)),
        "summary": "x", "covers_up_to": s(eid(4))})
}

#[test]
fn given_compaction_json_with_an_author_when_loaded_then_author_forbidden() {
    let mut value = minimal();
    value["author"] = json!("Claude");

    let error = refused(TurnEntry::from_value(oj(value)));

    assert_eq!(error.code(), ErrorCode::AuthorForbidden);
    assert_eq!(error.object_id(), Some(eid(5).as_uuid()));
}

#[test]
fn given_compaction_json_missing_or_with_invalid_fields_when_loaded_then_invalid_content() {
    let edits: [fn(&mut Value); 8] = [
        |v| v["content"] = json!([]),
        |v| v["summary"] = json!("  "),
        |v| v["replay"] = Value::Null,
        |v| v["producer"] = json!({"platform": "p"}),
        |v| v["producer"] = json!({"platform": "  ", "model": "m"}),
        |v| v["producer"] = json!({"platform": "p", "model": "m", "region": "eu"}),
        |v| {
            v.as_object_mut().unwrap().remove("covers_up_to");
        },
        |v| {
            v.as_object_mut().unwrap().remove("agent");
        },
    ];
    for edit in edits {
        let mut value = minimal();
        edit(&mut value);

        let error = refused(TurnEntry::from_value(oj(value.clone())));

        assert_eq!(error.code(), ErrorCode::InvalidContent, "{value}");
    }
}

#[test]
fn given_a_compaction_when_converted_between_incoming_and_turn_entry_then_both_directions_hold() {
    let entry: TurnEntry = compaction(5, TARGET, 4).into();

    let incoming = IncomingEntry::try_from(entry.clone()).unwrap();

    assert_eq!(incoming.kind(), Some(TurnEntryKind::Compaction));
    assert_eq!(incoming, IncomingEntry::from(compaction(5, TARGET, 4)));
    assert_eq!(TurnEntry::try_from(incoming).unwrap(), entry);
    assert!(entry.is_incoming());
    assert_eq!(
        "compaction".parse::<TurnEntryKind>().unwrap(),
        TurnEntryKind::Compaction
    );
}

const KINDS_OF_2_1: [&str; 12] = [
    "human_message",
    "agent_request",
    "agent_mail",
    "request_accepted",
    "queue_position",
    "task_started",
    "task_completed",
    "task_failed",
    "model_response",
    "runtime_tool_results",
    "turn_closure",
    "runtime_notice",
];

fn with_kind(document: &Value, from: &str, to: &str) -> Value {
    serde_json::from_str(&document.to_string().replace(from, to)).unwrap()
}

#[test]
fn given_a_document_holding_a_compaction_when_its_kind_is_unknown_to_the_reader_then_the_whole_document_is_refused()
 {
    let history = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, TARGET, vec![checkpoint(20, TARGET, 10)]),
    ]);
    let records = RecordSet::from_conversation(&history).unwrap();
    let thread = history.project_for(aid(TARGET));
    assert!(!KINDS_OF_2_1.contains(&"compaction"));
    assert!(
        KINDS_OF_2_1
            .iter()
            .all(|k| TurnEntryKind::ALL.iter().any(|a| a.as_str() == *k))
    );

    let unknown = "\"compaction_of_a_later_minor\"";
    let conversation_doc = with_kind(
        &history.to_value().unwrap().raw(),
        "\"compaction\"",
        unknown,
    );
    let records_doc = with_kind(
        &records.to_value().unwrap().raw(),
        "\"compaction\"",
        unknown,
    );
    let thread_doc = with_kind(&thread.to_value().unwrap().raw(), "\"compaction\"", unknown);

    assert_eq!(
        refused(Conversation::from_value(oj(conversation_doc))).code(),
        ErrorCode::VariantMismatch
    );
    assert_eq!(
        refused(RecordSet::from_value(oj(records_doc))).code(),
        ErrorCode::VariantMismatch
    );
    assert_eq!(
        refused(ProjectedThread::from_value(oj(thread_doc))).code(),
        ErrorCode::VariantMismatch
    );
}

#[test]
fn given_a_recorded_compaction_when_the_same_identity_is_added_again_then_it_is_refused() {
    let mut history = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, TARGET, vec![checkpoint(20, TARGET, 10)]),
    ]);

    let error = refused(history.push_entry(&common::turns::tid(2), checkpoint(20, TARGET, 10)));

    assert_eq!(error.code(), ErrorCode::ReusedIdentity);
    assert_eq!(error.object_id(), Some(eid(20).as_uuid()));
    assert_eq!(history.entries().count(), 2);
}
