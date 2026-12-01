use std::collections::{HashMap, HashSet};

use super::Conversation;
use crate::block::ContentBlock;
use crate::entry::{Compaction, IncomingEntry, TurnEntry};
use crate::error::{Error, ErrorCode};
use crate::id::{AgentId, BlockId, EntryId};
use crate::turn::Turn;

pub(crate) enum Addition<'a> {
    Turn(&'a Turn),
    Entry { turn: usize, entry: Added<'a> },
}

pub(crate) enum Added<'a> {
    Recorded(&'a TurnEntry),
    Incoming(&'a IncomingEntry),
}

enum What<'a> {
    Compaction(&'a Compaction),
    Calls(Vec<BlockId>),
    Results(Vec<BlockId>),
    Closure,
    Other,
}

struct Fact<'a> {
    id: EntryId,
    turn: usize,
    ai: Option<AgentId>,
    what: What<'a>,
}

fn recorded(entry: &TurnEntry, turn: usize, ai: Option<AgentId>) -> Fact<'_> {
    let what = match entry {
        TurnEntry::Compaction(compaction) => What::Compaction(compaction),
        TurnEntry::ModelResponse(response) => What::Calls(
            response
                .blocks()
                .iter()
                .filter_map(|block| match block {
                    ContentBlock::RuntimeToolCall(call) => Some(call.id()),
                    _ => None,
                })
                .collect(),
        ),
        TurnEntry::RuntimeToolResults(results) => What::Results(
            results
                .results()
                .iter()
                .map(|result| result.call())
                .collect(),
        ),
        TurnEntry::TurnClosure(_) => What::Closure,
        _ => What::Other,
    };
    Fact {
        id: entry.id(),
        turn,
        ai,
        what,
    }
}

fn incoming(entry: &IncomingEntry, turn: usize) -> Fact<'_> {
    Fact {
        id: entry.id(),
        turn,
        ai: None,
        what: match entry {
            IncomingEntry::Compaction(compaction) => What::Compaction(compaction),
            _ => What::Other,
        },
    }
}

fn facts_of<'a>(turn: &'a Turn, position: usize, out: &mut Vec<Fact<'a>>) {
    match turn {
        Turn::AITurn(ai) => out.extend(
            ai.entries()
                .iter()
                .map(|entry| recorded(entry, position, Some(ai.agent()))),
        ),
        Turn::InputTurn(input) => out.extend(
            input
                .entries()
                .iter()
                .map(|entry| incoming(entry, position)),
        ),
    }
}

fn holds_compaction(turn: &Turn) -> bool {
    match turn {
        Turn::AITurn(ai) => ai
            .entries()
            .iter()
            .any(|entry| matches!(entry, TurnEntry::Compaction(_))),
        Turn::InputTurn(input) => input
            .entries()
            .iter()
            .any(|entry| matches!(entry, IncomingEntry::Compaction(_))),
    }
}

impl Conversation {
    pub(crate) fn check_compactions(&self, addition: Addition<'_>) -> Result<(), Error> {
        let (target, mut added) = match addition {
            Addition::Turn(turn) => {
                let mut facts = Vec::new();
                facts_of(turn, self.turns.len(), &mut facts);
                (self.turns.len(), facts)
            }
            Addition::Entry { turn, entry } => {
                let ai = match self.turns.get(turn) {
                    Some(Turn::AITurn(ai)) => Some(ai.agent()),
                    _ => None,
                };
                let fact = match entry {
                    Added::Recorded(entry) => recorded(entry, turn, ai),
                    Added::Incoming(entry) => incoming(entry, turn),
                };
                (turn, vec![fact])
            }
        };
        let brings = added
            .iter()
            .any(|fact| matches!(fact.what, What::Compaction(_)));
        let later = self
            .turns
            .get(target.saturating_add(1)..)
            .is_some_and(|turns| turns.iter().any(holds_compaction));
        if !brings && !later {
            return Ok(());
        }
        let mut facts = Vec::new();
        for (position, turn) in self.turns.iter().enumerate().take(target.saturating_add(1)) {
            facts_of(turn, position, &mut facts);
        }
        let start = facts.len();
        facts.append(&mut added);
        for (position, turn) in self.turns.iter().enumerate().skip(target.saturating_add(1)) {
            facts_of(turn, position, &mut facts);
        }
        for index in start..facts.len() {
            if let What::Compaction(compaction) = facts[index].what {
                check_one(&facts, index, compaction)?;
            }
        }
        Ok(())
    }
}

fn check_one(facts: &[Fact<'_>], index: usize, compaction: &Compaction) -> Result<(), Error> {
    let refused = |code| {
        Error::new(code)
            .with_id(compaction.id().as_uuid())
            .at("covers_up_to")
    };
    let Some(covered) = facts[..index]
        .iter()
        .position(|fact| fact.id == compaction.covers_up_to())
    else {
        return Err(refused(ErrorCode::UnknownReference));
    };
    let mut open: HashMap<usize, HashSet<BlockId>> = HashMap::new();
    for fact in &facts[..=covered] {
        if fact.ai != Some(compaction.agent()) {
            continue;
        }
        match &fact.what {
            What::Calls(calls) => open.entry(fact.turn).or_default().extend(calls),
            What::Results(results) => {
                if let Some(calls) = open.get_mut(&fact.turn) {
                    for call in results {
                        calls.remove(call);
                    }
                }
            }
            What::Closure => {
                open.remove(&fact.turn);
            }
            What::Compaction(_) | What::Other => {}
        }
    }
    if open.values().any(|calls| !calls.is_empty()) {
        return Err(refused(ErrorCode::UnresolvedExecution));
    }
    Ok(())
}
