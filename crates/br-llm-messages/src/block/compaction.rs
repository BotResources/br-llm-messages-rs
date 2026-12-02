use serde::{Deserialize, Serialize};

use super::ids::IdSink;
use crate::error::Error;
use crate::id::BlockId;
use crate::value::{ObservedAt, PlainText, ReplayMaterial};

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "CompactionBlockWire")]
pub struct CompactionBlock {
    id: BlockId,
    summary: PlainText,
    #[serde(skip_serializing_if = "Option::is_none")]
    replay: Option<ReplayMaterial>,
    #[serde(skip_serializing_if = "Option::is_none")]
    observed_at: Option<ObservedAt>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactionBlockWire {
    id: BlockId,
    summary: String,
    #[serde(default, deserialize_with = "crate::json::optional")]
    replay: Option<ReplayMaterial>,
    #[serde(default, deserialize_with = "crate::json::optional")]
    observed_at: Option<ObservedAt>,
}

impl CompactionBlock {
    pub fn new(id: BlockId, summary: impl Into<String>) -> Result<Self, Error> {
        let summary =
            PlainText::new(summary).map_err(|error| error.with_id(id.as_uuid()).at("summary"))?;
        Ok(CompactionBlock {
            id,
            summary,
            replay: None,
            observed_at: None,
        })
    }

    pub fn with_replay(mut self, replay: ReplayMaterial) -> Self {
        self.replay = Some(replay);
        self
    }

    pub fn with_observed_at(mut self, observed_at: ObservedAt) -> Self {
        self.observed_at = Some(observed_at);
        self
    }

    pub fn id(&self) -> BlockId {
        self.id
    }

    pub fn summary(&self) -> &str {
        self.summary.as_str()
    }

    pub fn replay(&self) -> Option<&ReplayMaterial> {
        self.replay.as_ref()
    }

    pub fn observed_at(&self) -> Option<&ObservedAt> {
        self.observed_at.as_ref()
    }

    pub(crate) fn collect_ids(&self, sink: &mut IdSink) -> Result<(), Error> {
        sink.insert(self.id.as_uuid())
    }
}

impl TryFrom<CompactionBlockWire> for CompactionBlock {
    type Error = Error;

    fn try_from(wire: CompactionBlockWire) -> Result<Self, Error> {
        let mut block = CompactionBlock::new(wire.id, wire.summary)?;
        block.replay = wire.replay;
        block.observed_at = wire.observed_at;
        Ok(block)
    }
}
