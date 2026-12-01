mod common;
mod compaction_support;
mod projection_support;

use br_llm_messages::{
    CompactionBlock, ContentBlock, ContentBlockKind, DeltaOp, ErrorCode, RecordSet, ResponseDraft,
    ResponseEnding,
};
use common::Raw as _;
use common::{bid, cvid, oj, refused, signature};
use compaction_support::*;
use projection_support::{feed, started};
use serde_json::json;

fn provider_summary() -> CompactionBlock {
    CompactionBlock::new(bid(2100), "provider summary")
        .unwrap()
        .with_replay(signature("opaque"))
}

#[test]
fn given_a_compaction_block_when_built_then_its_summary_and_replay_are_kept_and_a_blank_summary_is_refused()
 {
    let block = provider_summary();

    assert_eq!(block.summary(), "provider summary");
    assert_eq!(block.replay(), Some(&signature("opaque")));
    assert_eq!(
        ContentBlock::from(block).kind(),
        ContentBlockKind::Compaction
    );
    let error = refused(CompactionBlock::new(bid(2100), "   "));
    assert_eq!(error.code(), ErrorCode::InvalidContent);
    assert_eq!(error.location(), Some("summary"));
}

#[test]
fn given_a_compaction_block_when_serialized_then_the_golden_holds_and_unknown_fields_are_refused() {
    let block = ContentBlock::from(provider_summary());
    let golden = json!({"type": "compaction", "id": bid(2100).to_string(), "summary": "provider summary",
        "replay": {"format": "anthropic.signature", "payload": {"type": "text", "value": "opaque"}}});

    assert_eq!(block.to_value().unwrap().raw(), golden);
    assert_eq!(ContentBlock::from_value(oj(golden.clone())).unwrap(), block);
    let mut extra = golden;
    extra["text"] = json!("x");
    assert_eq!(
        refused(ContentBlock::from_value(oj(extra))).code(),
        ErrorCode::InvalidContent
    );
}

#[test]
fn given_a_stream_when_a_compaction_block_is_inserted_whole_then_the_completed_response_holds_it() {
    let mut draft: ResponseDraft = started(2, 21);

    feed(
        &mut draft,
        2,
        21,
        vec![
            DeltaOp::block_inserted(provider_summary()),
            DeltaOp::response_completed(ResponseEnding::finished()),
        ],
    );

    let view = draft.view();
    assert_eq!(
        view.slot(bid(2100)).unwrap().replay(),
        Some(&signature("opaque"))
    );
    let response = draft.into_response().unwrap();
    assert_eq!(response.blocks(), [ContentBlock::from(provider_summary())]);
}

#[test]
fn given_a_producing_draft_with_a_compaction_block_when_snapshotted_then_it_is_restored() {
    let mut draft = started(2, 21);
    feed(
        &mut draft,
        2,
        21,
        vec![DeltaOp::block_inserted(provider_summary())],
    );

    let snapshot = draft.to_snapshot().unwrap();

    assert_eq!(ResponseDraft::from_snapshot(&snapshot).unwrap(), draft);
}

#[test]
fn given_a_history_with_compaction_entries_and_blocks_when_decomposed_into_records_then_it_is_rebuilt_equal()
 {
    let reply = common::turns::response(
        21,
        vec![
            provider_summary().into(),
            common::text_block(2200, "ok").into(),
        ],
        ResponseEnding::finished(),
    );
    let stored = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, TARGET, vec![reply, native(22, TARGET, 21).into()]),
        input(3, vec![incoming(30, OTHER, 22)]),
    ]);

    let records = RecordSet::from_conversation(&stored).unwrap();
    let reloaded = RecordSet::from_value(records.to_value().unwrap()).unwrap();

    assert_eq!(reloaded.to_conversation(cvid(900)).unwrap(), stored);
    let row = records
        .entries()
        .iter()
        .find(|r| r.id() == common::eid(22))
        .unwrap();
    assert!(row.sender().is_none() && row.author().is_none());
    assert_eq!(
        row.payload().raw()["agent"],
        json!(common::aid(TARGET).to_string())
    );
}
