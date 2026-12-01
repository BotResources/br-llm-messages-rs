use std::collections::HashSet;

use super::super::source::{Item, Source};
use crate::block::ContentBlock;
use crate::entry::{Compaction, IncomingEntry, TurnEntry};
use crate::id::{AgentId, BlockId, EntryId};
use crate::turn::Turn;

pub(super) type At = (usize, usize);

pub(super) struct Checkpoint {
    pub(super) at: At,
    pub(super) covered: Option<At>,
    pub(super) keeps_thinking: bool,
    pub(super) runtime: HashSet<BlockId>,
    pub(super) provider: HashSet<BlockId>,
}

fn ids(source: &Source) -> Vec<EntryId> {
    match source {
        Source::Kept(Turn::InputTurn(input)) => input.entries().iter().map(|e| e.id()).collect(),
        Source::Kept(Turn::AITurn(ai)) => ai.entries().iter().map(TurnEntry::id).collect(),
        Source::Foreign(foreign) => foreign.items.iter().map(Item::entry).collect(),
    }
}

fn compaction_of(source: &Source, entry: usize) -> Option<&Compaction> {
    match source {
        Source::Kept(Turn::InputTurn(input)) => match input.entries().get(entry)? {
            IncomingEntry::Compaction(compaction) => Some(compaction),
            _ => None,
        },
        Source::Kept(Turn::AITurn(ai)) => match ai.entries().get(entry)? {
            TurnEntry::Compaction(compaction) => Some(compaction),
            _ => None,
        },
        Source::Foreign(_) => None,
    }
}

pub(super) fn holds_foreign(sources: &[Source], agent: AgentId) -> bool {
    sources.iter().any(|source| match source {
        Source::Kept(Turn::InputTurn(input)) => input.entries().iter().any(
            |entry| matches!(entry, IncomingEntry::Compaction(compaction) if compaction.agent() != agent),
        ),
        _ => false,
    })
}

pub(super) fn find(sources: &[Source], agent: AgentId) -> Option<Checkpoint> {
    let mut last: Option<(At, &Compaction)> = None;
    for (source, value) in sources.iter().enumerate() {
        for entry in 0..ids(value).len() {
            if let Some(compaction) = compaction_of(value, entry)
                && compaction.agent() == agent
            {
                last = Some(((source, entry), compaction));
            }
        }
    }
    let (at, compaction) = last?;
    let target = compaction.covers_up_to();
    let mut covered = None;
    'search: for (source, value) in sources.iter().enumerate().take(at.0 + 1) {
        for (entry, id) in ids(value).into_iter().enumerate() {
            if (source, entry) >= at {
                break 'search;
            }
            if id == target {
                covered = Some((source, entry));
            }
        }
    }
    let mut checkpoint = Checkpoint {
        at,
        covered,
        keeps_thinking: compaction.replay().is_some(),
        runtime: HashSet::new(),
        provider: HashSet::new(),
    };
    if let Some(covered) = covered {
        for (source, value) in sources.iter().enumerate().take(covered.0 + 1) {
            let Source::Kept(Turn::AITurn(ai)) = value else {
                continue;
            };
            for (entry, item) in ai.entries().iter().enumerate() {
                if (source, entry) > covered {
                    break;
                }
                if let TurnEntry::ModelResponse(response) = item {
                    for block in response.blocks() {
                        match block {
                            ContentBlock::RuntimeToolCall(call) => {
                                checkpoint.runtime.insert(call.id());
                            }
                            ContentBlock::ProviderToolCall(call) => {
                                checkpoint.provider.insert(call.id());
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    Some(checkpoint)
}
