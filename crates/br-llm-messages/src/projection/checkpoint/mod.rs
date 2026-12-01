mod find;
mod rule;

use super::source::Source;
use crate::id::AgentId;
use find::{find, holds_foreign};
use rule::Rule;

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
