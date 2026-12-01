use std::collections::HashSet;

use super::source::{Foreign, Item, Source};
use crate::block::ContentBlock;
use crate::entry::{Compaction, IncomingEntry, ModelResponse, TurnEntry};
use crate::id::{AgentId, BlockId, EntryId};
use crate::turn::{AITurn, InputTurn, Turn};

type At = (usize, usize);

struct Checkpoint {
    at: At,
    covered: Option<At>,
    keeps_thinking: bool,
    runtime: HashSet<BlockId>,
    provider: HashSet<BlockId>,
}

pub(super) fn apply(sources: Vec<Source>, agent: AgentId) -> Vec<Source> {
    let checkpoint = find(&sources, agent);
    if checkpoint.is_none() && !holds_foreign(&sources, agent) {
        return sources;
    }
    let rule = Rule { agent, checkpoint };
    sources
        .into_iter()
        .enumerate()
        .filter_map(|(source, value)| rule.source(source, value))
        .collect()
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

fn holds_foreign(sources: &[Source], agent: AgentId) -> bool {
    sources.iter().any(|source| match source {
        Source::Kept(Turn::InputTurn(input)) => input.entries().iter().any(
            |entry| matches!(entry, IncomingEntry::Compaction(compaction) if compaction.agent() != agent),
        ),
        _ => false,
    })
}

fn find(sources: &[Source], agent: AgentId) -> Option<Checkpoint> {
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

struct Rule {
    agent: AgentId,
    checkpoint: Option<Checkpoint>,
}

impl Rule {
    fn before_cover(&self, at: At) -> bool {
        self.checkpoint
            .as_ref()
            .and_then(|checkpoint| checkpoint.covered)
            .is_some_and(|covered| at <= covered)
    }

    fn other_compaction(&self, at: At, compaction: &Compaction) -> bool {
        compaction.agent() != self.agent
            || self
                .checkpoint
                .as_ref()
                .is_some_and(|checkpoint| checkpoint.at != at)
    }

    fn source(&self, source: usize, value: Source) -> Option<Source> {
        if let Some(covered) = self.checkpoint.as_ref().and_then(|c| c.covered)
            && source < covered.0
        {
            return None;
        }
        match value {
            Source::Kept(Turn::InputTurn(input)) => self.input(source, input),
            Source::Kept(Turn::AITurn(ai)) => self.ai(source, ai),
            Source::Foreign(foreign) => Some(Source::Foreign(self.foreign(source, foreign))),
        }
    }

    fn input(&self, source: usize, input: InputTurn) -> Option<Source> {
        let total = input.entries().len();
        let entries: Vec<IncomingEntry> = input
            .entries()
            .iter()
            .enumerate()
            .filter(|(entry, value)| {
                let at = (source, *entry);
                !self.before_cover(at)
                    && !matches!(value, IncomingEntry::Compaction(c) if self.other_compaction(at, c))
            })
            .map(|(_, value)| value.clone())
            .collect();
        if entries.len() == total {
            return Some(Source::Kept(Turn::InputTurn(input)));
        }
        let rebuilt = InputTurn::projected(input.id(), entries).ok()?;
        Some(Source::Kept(Turn::InputTurn(match input.observed_at() {
            Some(observed_at) => rebuilt.with_observed_at(observed_at.clone()),
            None => rebuilt,
        })))
    }

    fn ai(&self, source: usize, ai: AITurn) -> Option<Source> {
        let mut changed = false;
        let mut entries = Vec::with_capacity(ai.entries().len());
        for (entry, value) in ai.entries().iter().enumerate() {
            match self.recorded(source, entry, value) {
                Kept::Same => entries.push(value.clone()),
                Kept::Changed(value) => {
                    changed = true;
                    entries.push(*value);
                }
                Kept::Dropped => changed = true,
            }
        }
        if !changed {
            return Some(Source::Kept(Turn::AITurn(ai)));
        }
        if entries.is_empty() {
            return None;
        }
        let rebuilt = AITurn::from_parts(ai.id(), ai.agent(), ai.author().clone(), entries);
        let Ok(rebuilt) = rebuilt else {
            return Some(Source::Kept(Turn::AITurn(ai)));
        };
        Some(Source::Kept(Turn::AITurn(match ai.observed_at() {
            Some(observed_at) => rebuilt.with_observed_at(observed_at.clone()),
            None => rebuilt,
        })))
    }

    fn recorded(&self, source: usize, entry: usize, value: &TurnEntry) -> Kept {
        let at = (source, entry);
        if self.before_cover(at) {
            return Kept::Dropped;
        }
        let Some(checkpoint) = &self.checkpoint else {
            return Kept::Same;
        };
        match value {
            TurnEntry::Compaction(compaction) if self.other_compaction(at, compaction) => {
                Kept::Dropped
            }
            TurnEntry::RuntimeToolResults(results)
                if results
                    .results()
                    .iter()
                    .any(|result| checkpoint.runtime.contains(&result.call())) =>
            {
                Kept::Dropped
            }
            TurnEntry::ModelResponse(response) => {
                let drop_thinking = at < checkpoint.at && !checkpoint.keeps_thinking;
                match trimmed(response, drop_thinking, &checkpoint.provider) {
                    Some(response) => Kept::Changed(Box::new(TurnEntry::ModelResponse(response))),
                    None => Kept::Same,
                }
            }
            _ => Kept::Same,
        }
    }

    fn foreign(&self, source: usize, mut foreign: Foreign) -> Foreign {
        let mut entry = 0;
        foreign.items.retain(|_| {
            let keep = !self.before_cover((source, entry));
            entry += 1;
            keep
        });
        foreign
    }
}

enum Kept {
    Same,
    Changed(Box<TurnEntry>),
    Dropped,
}

fn trimmed(
    response: &ModelResponse,
    drop_thinking: bool,
    covered_provider_calls: &HashSet<BlockId>,
) -> Option<ModelResponse> {
    let leaves_out = |block: &ContentBlock| match block {
        ContentBlock::Thinking(_) | ContentBlock::RedactedThinking(_) => drop_thinking,
        ContentBlock::ProviderToolResult(result) => covered_provider_calls.contains(&result.call()),
        _ => false,
    };
    if !response.blocks().iter().any(leaves_out) {
        return None;
    }
    let blocks = response
        .blocks()
        .iter()
        .filter(|block| !leaves_out(block))
        .cloned()
        .collect();
    ModelResponse::new(
        response.id(),
        blocks,
        response.ending().clone(),
        response.metadata(),
    )
    .ok()
}
