mod common;
mod compaction_support;
mod projection_support;

use br_llm_messages::{
    ClosureReason, ErrorCode, PendingResponse, Perspective, Position, RecordSet, Turn,
};
use common::turns::{close, tid};
use common::{aid, cvid, eid, refused};
use compaction_support::*;
use projection_support::{open_text, rows_selecting, rows_with};

fn history() -> Vec<Turn> {
    vec![
        input(1, vec![asked(10)]),
        agent_turn(
            2,
            TARGET,
            vec![thoughtful(20), close(21, ClosureReason::completed())],
        ),
        agent_turn(
            3,
            OTHER,
            vec![
                answer(30, "other said"),
                close(31, ClosureReason::completed()),
            ],
        ),
        input(4, vec![asked(40), incoming(41, OTHER, 40)]),
        agent_turn(
            5,
            TARGET,
            vec![checkpoint(50, TARGET, 41), answer(52, "after")],
        ),
        agent_turn(6, OTHER, vec![answer(60, "still here")]),
    ]
}

#[test]
fn given_one_history_when_projected_by_every_entry_point_then_the_checkpoint_rule_gives_one_thread()
{
    let turns = history();
    let stored = conversation(turns.clone());
    let perspective = Perspective::of(aid(TARGET));

    let by_call = stored.project_for(aid(TARGET));
    let by_perspective = perspective.project(&stored);
    let by_turns = perspective
        .project_turns(conversation_id(), &turns)
        .unwrap();
    let by_pending = perspective
        .project_pending(conversation_id(), &turns, &[])
        .unwrap();
    let by_records = rows_with(&[], &turns, TARGET)
        .to_projected_thread(cvid(900), aid(TARGET))
        .unwrap();

    assert_eq!(ids(&by_call), entry_ids(&[50, 52, 60]));
    assert_eq!(turn_ids(&by_call), turn_list(&[5, 6]));
    for other in [&by_perspective, &by_turns, &by_pending, &by_records] {
        assert_eq!(other, &by_call);
    }
}

#[test]
fn given_drafts_when_projected_then_a_draft_after_the_cover_is_kept_and_one_before_it_is_left_out()
{
    let turns = vec![
        input(1, vec![asked(10)]),
        agent_turn(2, OTHER, vec![]),
        input(3, vec![asked(30), incoming(31, TARGET, 30)]),
        agent_turn(4, OTHER, vec![]),
    ];
    let before = open_text(2, 21, 2100, &["early"]);
    let after = open_text(4, 41, 4100, &["late"]);
    let drafts = [before, after];
    let pending: Vec<PendingResponse<'_>> = drafts.iter().map(PendingResponse::from).collect();

    let in_memory = Perspective::of(aid(TARGET))
        .project_pending(conversation_id(), &turns, &pending)
        .unwrap();
    let from_rows = rows_with(&[], &turns, TARGET)
        .to_projected_thread_pending(cvid(900), aid(TARGET), &pending)
        .unwrap();

    assert_eq!(ids(&in_memory), entry_ids(&[31, 41]));
    assert_eq!(in_memory, from_rows);
}

#[test]
fn given_records_holding_a_compaction_under_another_agents_ai_turn_when_projected_then_disallowed_kind()
 {
    let turns = vec![
        input(1, vec![asked(10)]),
        agent_turn(2, OTHER, vec![checkpoint(20, OTHER, 10), answer(22, "x")]),
    ];
    let rows = rows_selecting(&[], &turns, TARGET, &|id| id == eid(20));

    let error = refused(rows.to_projected_thread(cvid(900), aid(TARGET)));

    assert_eq!(error.code(), ErrorCode::DisallowedKind);
    assert_eq!(error.object_id(), Some(eid(20).as_uuid()));
    assert!(
        rows_with(&[], &turns, TARGET)
            .to_projected_thread(cvid(900), aid(TARGET))
            .is_ok()
    );
}

#[test]
fn given_records_without_the_covered_entries_when_projected_then_nothing_received_is_left_out() {
    let turns = history();
    let full = rows_with(&[], &turns, TARGET);
    let dropped = [tid(1), tid(2), tid(3), tid(4)];
    let entries: Vec<_> = full
        .entries()
        .iter()
        .filter(|row| !dropped.contains(&row.turn()))
        .cloned()
        .collect();
    let blocks: Vec<_> = full
        .blocks()
        .iter()
        .filter(|row| entries.iter().any(|entry| entry.id() == row.entry()))
        .cloned()
        .collect();
    let rows = RecordSet::new()
        .with_turns(
            full.turns()
                .iter()
                .filter(|t| !dropped.contains(&t.id()))
                .cloned()
                .collect(),
        )
        .with_entries(entries)
        .with_blocks(blocks);

    let thread = rows.to_projected_thread(cvid(900), aid(TARGET)).unwrap();

    assert_eq!(thread, conversation(turns).project_for(aid(TARGET)));
}

#[test]
fn given_a_cut_before_the_checkpoint_when_projected_then_the_whole_remaining_history_is_shown() {
    let mut stored = conversation(history());

    stored.cut_before(Position::Entry(eid(50))).unwrap();
    let thread = stored.project_for(aid(TARGET));

    assert_eq!(ids(&thread), entry_ids(&[10, 20, 21, 30, 40]));
}

#[test]
fn given_a_fork_before_the_later_of_two_checkpoints_when_projected_then_the_earlier_remaining_one_applies()
 {
    let mut turns = history();
    turns.push(input(7, vec![asked(70), incoming(71, TARGET, 70)]));
    let stored = conversation(turns);

    let fork = stored
        .fork_before(Position::Entry(eid(71)), Some(cvid(901)))
        .unwrap();

    assert_eq!(
        ids(&fork.project_for(aid(TARGET))),
        entry_ids(&[50, 52, 60, 70])
    );
    assert_eq!(ids(&stored.project_for(aid(TARGET))), entry_ids(&[71]));
    assert_eq!(fork.turns()[4], stored.turns()[4]);
}

#[test]
fn given_a_cut_after_the_checkpoint_when_reloaded_then_the_remaining_checkpoint_is_unchanged_and_valid()
 {
    let mut stored = conversation(history());

    stored.cut_before(Position::Turn(tid(6))).unwrap();

    assert_eq!(stored.turns()[4], history()[4]);
    assert!(stored.check().is_ok());
}
