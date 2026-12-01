mod common;
mod compaction_support;

use br_llm_messages::{
    AITurn, ClosureReason, Conversation, ErrorCode, InputTurn, ProjectedThread, Turn,
};
use common::Raw as _;
use common::turns::{calling, close, delivery, tid};
use common::{aid, author, bid, eid, oj, refused};
use compaction_support::*;

fn base() -> Conversation {
    conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(
            2,
            TARGET,
            vec![answer(20, "hi"), close(21, ClosureReason::completed())],
        ),
    ])
}

#[test]
fn given_an_earlier_entry_when_a_compaction_covers_it_in_an_input_turn_or_its_own_ai_turn_then_accepted()
 {
    let mut history = base();
    history
        .push_incoming(incoming(30, TARGET, 20), tid(3))
        .unwrap();
    history
        .push_turn(agent_turn(4, TARGET, vec![checkpoint(40, TARGET, 30)]))
        .unwrap();

    assert_eq!(history.turns().len(), 4);
    assert!(!history.turns()[3].as_ai().unwrap().state().is_closed());
}

#[test]
fn given_covers_up_to_that_is_not_an_earlier_entry_when_added_then_unknown_reference() {
    let history = base();
    let cases = [
        (eid(99), "unknown identity"),
        (
            br_llm_messages::EntryId::from_uuid(tid(1).as_uuid()).unwrap(),
            "a turn",
        ),
        (
            br_llm_messages::EntryId::from_uuid(bid(1020).as_uuid()).unwrap(),
            "a block",
        ),
        (eid(30), "its own identity"),
    ];
    for (covers, case) in cases {
        let entry = br_llm_messages::Compaction::new(eid(30), aid(TARGET), "s", covers).unwrap();

        let error = history
            .would_refuse_incoming(&entry.into(), tid(3))
            .unwrap();

        assert_eq!(error.code(), ErrorCode::UnknownReference, "{case}");
        assert_eq!(error.object_id(), Some(eid(30).as_uuid()), "{case}");
    }
}

#[test]
fn given_a_compaction_added_to_an_earlier_turn_when_it_covers_a_later_entry_then_unknown_reference()
{
    let history = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, OTHER, vec![]),
        agent_turn(3, TARGET, vec![answer(30, "later")]),
    ]);

    let error = refused(
        history
            .clone()
            .push_entry(&tid(2), checkpoint(25, OTHER, 30)),
    );

    assert_eq!(error.code(), ErrorCode::UnknownReference);
    assert!(
        history
            .clone()
            .push_entry(&tid(2), checkpoint(25, OTHER, 10))
            .is_ok()
    );
}

#[test]
fn given_an_ai_turn_when_a_compaction_of_another_agent_is_added_then_disallowed_kind() {
    let mut turn = AITurn::open(tid(2), aid(TARGET), author("Claude"));

    let error = refused(turn.push_entry(checkpoint(20, OTHER, 10)));

    assert_eq!(error.code(), ErrorCode::DisallowedKind);
    assert_eq!(error.object_id(), Some(eid(20).as_uuid()));
    let mut history = conversation(vec![input(1, vec![asked(10)])]);
    history
        .push_turn(AITurn::open(tid(2), aid(TARGET), author("Claude")).into())
        .unwrap();
    assert_eq!(
        refused(history.push_entry(&tid(2), checkpoint(20, OTHER, 10))).code(),
        ErrorCode::DisallowedKind
    );
}

#[test]
fn given_an_input_turn_when_compactions_of_several_agents_are_recorded_then_all_are_accepted() {
    let turn = InputTurn::new(
        tid(3),
        vec![asked(30), incoming(31, TARGET, 30), incoming(32, OTHER, 30)],
    );

    assert!(turn.is_ok());
    assert!(
        conversation(vec![input(1, vec![asked(10)]), turn.unwrap().into()])
            .turns()
            .len()
            == 2
    );
}

fn calls(result: Option<u64>, closure: Option<ClosureReason>) -> Turn {
    let mut entries = vec![calling(20, &[(21, "search")])];
    if let Some(id) = result {
        entries.push(delivery(id, &[(id + 1, 21, "search")]));
    }
    if let Some(reason) = closure {
        entries.push(close(29, reason));
    }
    agent_turn(2, TARGET, entries)
}

#[test]
fn given_a_runtime_call_of_its_agent_left_open_at_covers_up_to_when_added_then_unresolved_execution()
 {
    let history = conversation(vec![input(1, vec![asked(10)]), calls(None, None)]);

    let error = history
        .would_refuse_incoming(&incoming(40, TARGET, 20), tid(4))
        .unwrap();

    assert_eq!(error.code(), ErrorCode::UnresolvedExecution);
    assert_eq!(error.object_id(), Some(eid(40).as_uuid()));
}

#[test]
fn given_the_call_resolved_or_closed_at_or_before_covers_up_to_when_added_then_accepted() {
    let resolved = conversation(vec![input(1, vec![asked(10)]), calls(Some(25), None)]);
    let abandoned = conversation(vec![
        input(1, vec![asked(10)]),
        calls(None, Some(ClosureReason::cancelled())),
    ]);

    assert!(
        resolved
            .would_refuse_entry(&tid(2), &checkpoint(40, TARGET, 25))
            .is_none()
    );
    assert!(
        abandoned
            .clone()
            .push_incoming(incoming(40, TARGET, 29), tid(4))
            .is_ok()
    );
    assert_eq!(
        resolved
            .would_refuse_entry(&tid(2), &checkpoint(40, TARGET, 20))
            .unwrap()
            .code(),
        ErrorCode::UnresolvedExecution
    );
}

#[test]
fn given_an_open_call_of_another_agent_when_a_compaction_covers_it_then_accepted() {
    let history = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, OTHER, vec![calling(20, &[(21, "search")])]),
    ]);

    let own = input(4, vec![incoming(40, TARGET, 20)]);
    let foreign = input(4, vec![incoming(40, OTHER, 20)]);

    assert!(history.would_refuse_turn(&own).is_none());
    assert_eq!(
        history.would_refuse_turn(&foreign).unwrap().code(),
        ErrorCode::UnresolvedExecution
    );
}

#[test]
fn given_a_compaction_when_added_then_the_turn_state_is_unchanged_and_a_later_one_may_cover_it() {
    let mut history = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, TARGET, vec![answer(20, "a")]),
    ]);
    let before = history.turns()[1].as_ai().unwrap().state();

    history
        .push_entry(&tid(2), checkpoint(30, TARGET, 20))
        .unwrap();
    history
        .push_entry(&tid(2), checkpoint(31, TARGET, 30))
        .unwrap();
    history
        .push_entry(&tid(2), checkpoint(32, TARGET, 10))
        .unwrap();

    assert_eq!(history.turns()[1].as_ai().unwrap().state(), before);
}

#[test]
fn given_a_stored_conversation_with_an_invalid_compaction_when_loaded_then_the_load_refuses_it_at_its_place()
 {
    let history = conversation(vec![
        input(1, vec![asked(10)]),
        input(3, vec![asked(30), incoming(31, TARGET, 30)]),
    ]);
    let mut document = history.to_value().unwrap().raw();
    document["turns"][1]["entries"][1]["covers_up_to"] = serde_json::json!(eid(77).to_string());

    let error = refused(Conversation::from_value(oj(document)));

    assert_eq!(error.code(), ErrorCode::UnknownReference);
    assert_eq!(error.location(), Some("turns[1].entries[1].covers_up_to"));
    assert_eq!(
        Conversation::from_value(history.to_value().unwrap()).unwrap(),
        history
    );
}

#[test]
fn given_a_later_checkpoint_when_a_call_is_added_to_an_earlier_open_turn_of_its_agent_then_unresolved_execution()
 {
    let mut history = conversation(vec![
        input(1, vec![asked(10)]),
        agent_turn(2, TARGET, vec![]),
        input(3, vec![asked(30), incoming(31, TARGET, 30)]),
    ]);

    let error = refused(history.push_entry(&tid(2), calling(20, &[(21, "search")])));

    assert_eq!(error.code(), ErrorCode::UnresolvedExecution);
    assert_eq!(error.object_id(), Some(eid(31).as_uuid()));
    assert!(history.push_entry(&tid(2), answer(22, "fine")).is_ok());
}

#[test]
fn given_a_projected_thread_when_it_holds_a_compaction_of_another_agent_then_disallowed_kind_at_its_place()
 {
    let turns = vec![input(3, vec![asked(30), incoming(31, OTHER, 99)])];

    let error = refused(ProjectedThread::from_turns(
        conversation_id(),
        aid(TARGET),
        turns,
    ));

    assert_eq!(error.code(), ErrorCode::DisallowedKind);
    assert_eq!(error.location(), Some("turns[0].entries[1]"));
}

#[test]
fn given_a_projected_thread_when_its_own_compaction_names_an_absent_entry_then_it_is_kept_unresolved()
 {
    let turns = vec![input(3, vec![incoming(31, TARGET, 99), asked(32)])];

    let thread =
        ProjectedThread::from_turns(conversation_id(), aid(TARGET), turns.clone()).unwrap();

    assert_eq!(thread.turns(), turns.as_slice());
    assert_eq!(
        ProjectedThread::from_value(thread.to_value().unwrap()).unwrap(),
        thread
    );
}
