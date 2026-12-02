mod common;
mod compaction_support;

use std::sync::{Arc, Mutex};

use br_llm_messages::{
    ClosureReason, ContentBlock, IncomingEntry, Perspective, Turn, TurnEntry, TurnEntryKind,
};
use common::aid;
use common::turns::{calling, close, delivery, tid};
use compaction_support::*;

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
        input(4, vec![asked(40)]),
        agent_turn(
            5,
            TARGET,
            vec![
                checkpoint(50, TARGET, 40),
                answer(52, "after"),
                close(53, ClosureReason::completed()),
            ],
        ),
        input(6, vec![asked(60)]),
    ]
}

#[test]
fn given_a_checkpoint_right_after_what_it_covers_when_projected_for_its_agent_then_the_thread_starts_at_it()
 {
    let stored = conversation(history());

    let thread = stored.project_for(aid(TARGET));

    assert_eq!(turn_ids(&thread), turn_list(&[5, 6]));
    assert_eq!(ids(&thread), entry_ids(&[50, 52, 53, 60]));
    assert_eq!(stored.entries().count(), 10);
}

#[test]
fn given_a_checkpoint_when_projected_for_another_agent_then_it_never_appears_and_nothing_is_left_out()
 {
    let thread = conversation(history()).project_for(aid(OTHER));

    assert_eq!(turn_ids(&thread), turn_list(&[1, 2, 3, 4, 5, 6]));
    assert_eq!(ids(&thread), entry_ids(&[10, 20, 30, 31, 40, 52, 60]));
}

fn thinking_history(checkpoint_entry: IncomingEntry) -> Vec<Turn> {
    vec![
        input(1, vec![asked(10)]),
        agent_turn(
            2,
            TARGET,
            vec![thoughtful(20), close(21, ClosureReason::completed())],
        ),
        input(3, vec![checkpoint_entry]),
        agent_turn(4, TARGET, vec![thoughtful(40)]),
    ]
}

fn kinds_of(thread: &br_llm_messages::ProjectedThread, turn: usize) -> Vec<&'static str> {
    let Some(Turn::AITurn(ai)) = thread.turns().get(turn) else {
        panic!("AI turn expected");
    };
    let TurnEntry::ModelResponse(response) = &ai.entries()[0] else {
        panic!("response expected");
    };
    response
        .blocks()
        .iter()
        .map(|b| b.kind().as_str())
        .collect()
}

#[test]
fn given_a_text_checkpoint_when_projected_then_thinking_between_cover_and_checkpoint_is_left_out_and_later_thinking_kept()
 {
    let thread = conversation(thinking_history(incoming(30, TARGET, 10))).project_for(aid(TARGET));

    assert_eq!(ids(&thread), entry_ids(&[20, 21, 30, 40]));
    assert_eq!(kinds_of(&thread, 0), ["text"]);
    assert_eq!(
        kinds_of(&thread, 2),
        ["thinking", "redacted_thinking", "text"]
    );
}

#[test]
fn given_a_checkpoint_with_replay_material_when_projected_then_thinking_is_kept_as_recorded() {
    let stored = conversation(thinking_history(native(30, TARGET, 10).into()));

    let thread = stored.project_for(aid(TARGET));

    assert_eq!(
        kinds_of(&thread, 0),
        ["thinking", "redacted_thinking", "text"]
    );
    assert_eq!(thread.turns()[0], stored.turns()[1]);
}

#[test]
fn given_a_late_result_of_a_covered_call_when_projected_then_it_is_left_out_with_the_call() {
    let mut stored = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(
            2,
            TARGET,
            vec![
                calling(20, &[(21, "search")]),
                close(22, ClosureReason::cancelled()),
            ],
        ),
        input(3, vec![incoming(30, TARGET, 22)]),
    ]);
    stored
        .push_entry(&tid(2), delivery(23, &[(24, 21, "search")]))
        .unwrap();

    let thread = stored.project_for(aid(TARGET));

    assert_eq!(turn_ids(&thread), turn_list(&[3]));
    assert_eq!(ids(&thread), entry_ids(&[30]));
}

#[test]
fn given_several_checkpoints_of_the_target_when_projected_then_the_last_applies_and_the_others_are_left_out()
 {
    let stored = conversation(vec![
        input(1, vec![asked(10)]),
        input(2, vec![incoming(20, TARGET, 10), asked(21)]),
        agent_turn(3, OTHER, vec![answer(30, "x")]),
        input(4, vec![incoming(40, TARGET, 30), asked(41)]),
    ]);

    let thread = stored.project_for(aid(TARGET));

    assert_eq!(ids(&thread), entry_ids(&[40, 41]));
    assert_eq!(turn_ids(&thread), turn_list(&[4]));
}

#[test]
fn given_kept_entries_before_the_checkpoint_when_projected_then_the_checkpoint_and_those_entries_are_all_shown()
 {
    let stored = conversation(vec![
        input(1, vec![asked(10)]),
        input(
            2,
            vec![incoming(20, OTHER, 10), asked(21), incoming(22, TARGET, 10)],
        ),
    ]);

    let mut shown = ids(&stored.project_for(aid(TARGET)));
    shown.sort_unstable();

    assert_eq!(shown, entry_ids(&[21, 22]));
}

#[test]
fn given_a_foreign_compaction_in_an_input_turn_when_projected_then_it_is_left_out_and_an_emptied_turn_gives_no_turn()
 {
    let stored = conversation(vec![
        input(1, vec![asked(10), incoming(11, OTHER, 10)]),
        input(2, vec![incoming(20, OTHER, 11)]),
        input(3, vec![asked(30)]),
    ]);

    let thread = stored.project_for(aid(TARGET));

    assert_eq!(turn_ids(&thread), turn_list(&[1, 3]));
    assert_eq!(ids(&thread), entry_ids(&[10, 30]));
}

#[test]
fn given_a_compaction_in_another_agents_ai_turn_when_projected_with_a_selection_then_the_selection_is_not_asked_about_it()
 {
    let stored = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(
            2,
            OTHER,
            vec![
                checkpoint(20, OTHER, 10),
                common::turns::human(21),
                answer(22, "x"),
            ],
        ),
    ]);
    let asked_about: Arc<Mutex<Vec<TurnEntryKind>>> = Arc::default();
    let log = Arc::clone(&asked_about);
    let perspective = Perspective::of(aid(TARGET)).keeping(move |entry: &IncomingEntry| {
        log.lock().unwrap().extend(entry.kind());
        true
    });

    let thread = perspective.project(&stored);

    assert_eq!(*asked_about.lock().unwrap(), [TurnEntryKind::HumanMessage]);
    assert_eq!(ids(&thread), entry_ids(&[10, 21, 22]));
}

#[test]
fn given_a_compaction_block_in_a_response_when_projected_then_it_is_no_checkpoint() {
    let block =
        br_llm_messages::CompactionBlock::new(common::bid(2100), "provider summary").unwrap();
    let reply = common::turns::response(
        21,
        vec![
            ContentBlock::from(block),
            common::text_block(2200, "ok").into(),
        ],
        br_llm_messages::ResponseEnding::finished(),
    );
    let stored = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, TARGET, vec![reply.clone()]),
    ]);

    let own = stored.project_for(aid(TARGET));
    let other = stored.project_for(aid(OTHER));

    assert_eq!(own.turns(), stored.turns());
    assert_eq!(ids(&other), entry_ids(&[10, 21]));
    let Some(IncomingEntry::AgentOutput(output)) =
        other.turns()[1].as_input().unwrap().entries().first()
    else {
        panic!("output expected");
    };
    assert_eq!(output.content().len(), 1);
}
