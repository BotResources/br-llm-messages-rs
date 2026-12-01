#![allow(
    dead_code,
    reason = "each integration test crate uses a different subset of these helpers"
)]

use br_llm_messages::{
    AITurn, Compaction, CompactionProducer, Conversation, IncomingEntry, InputTurn,
    ProjectedThread, RedactedThinkingBlock, ResponseEnding, ThinkingBlock, Turn, TurnEntry,
};

use crate::common::turns::{human_message, response, tid};
use crate::common::{aid, author, bid, cvid, eid, signature, text_block};

pub const TARGET: u64 = 1;
pub const OTHER: u64 = 2;

pub fn compaction(n: u64, agent: u64, covers: u64) -> Compaction {
    Compaction::new(eid(n), aid(agent), "what happened so far", eid(covers)).unwrap()
}

pub fn native(n: u64, agent: u64, covers: u64) -> Compaction {
    compaction(n, agent, covers)
        .with_replay(signature("opaque-summary-state"))
        .with_producer(CompactionProducer::new("anthropic", "claude-model").unwrap())
}

pub fn checkpoint(n: u64, agent: u64, covers: u64) -> TurnEntry {
    compaction(n, agent, covers).into()
}

pub fn incoming(n: u64, agent: u64, covers: u64) -> IncomingEntry {
    compaction(n, agent, covers).into()
}

pub fn agent_turn(id: u64, agent: u64, entries: Vec<TurnEntry>) -> Turn {
    AITurn::from_parts(tid(id), aid(agent), author("Claude"), entries)
        .unwrap()
        .into()
}

pub fn input(id: u64, entries: Vec<IncomingEntry>) -> Turn {
    InputTurn::new(tid(id), entries).unwrap().into()
}

pub fn asked(n: u64) -> IncomingEntry {
    human_message(n).into()
}

pub fn answer(entry: u64, text: &str) -> TurnEntry {
    response(
        entry,
        vec![text_block(entry + 1000, text).into()],
        ResponseEnding::finished(),
    )
}

pub fn thoughtful(entry: u64) -> TurnEntry {
    response(
        entry,
        vec![
            ThinkingBlock::new(bid(entry + 1000), "let me think")
                .unwrap()
                .into(),
            RedactedThinkingBlock::new(bid(entry + 2000), signature("redacted")).into(),
            text_block(entry + 3000, "done").into(),
        ],
        ResponseEnding::finished(),
    )
}

pub fn conversation(turns: Vec<Turn>) -> Conversation {
    Conversation::from_parts(cvid(900), turns).unwrap()
}

pub fn ids(thread: &ProjectedThread) -> Vec<u128> {
    thread
        .entries()
        .map(|placed| placed.entry().id().as_uuid().as_u128())
        .collect()
}

pub fn entry_ids(ns: &[u64]) -> Vec<u128> {
    ns.iter().map(|n| eid(*n).as_uuid().as_u128()).collect()
}

pub fn turn_ids(thread: &ProjectedThread) -> Vec<u128> {
    thread
        .turns()
        .iter()
        .map(|turn| turn.id().as_uuid().as_u128())
        .collect()
}

pub fn turn_list(ns: &[u64]) -> Vec<u128> {
    ns.iter().map(|n| tid(*n).as_uuid().as_u128()).collect()
}

pub fn conversation_id() -> br_llm_messages::ConversationId {
    cvid(900)
}
