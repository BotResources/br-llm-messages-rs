use serde::{Deserialize, Serialize};

use super::{locate, refuse_author};
use crate::error::{Error, ErrorCode};
use crate::id::{AgentId, EntryId};
use crate::value::{ObservedAt, PlainText, ReplayMaterial};

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "CompactionWire")]
pub struct Compaction {
    id: EntryId,
    agent: AgentId,
    summary: PlainText,
    covers_up_to: EntryId,
    #[serde(skip_serializing_if = "Option::is_none")]
    replay: Option<ReplayMaterial>,
    #[serde(skip_serializing_if = "Option::is_none")]
    producer: Option<CompactionProducer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    observed_at: Option<ObservedAt>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompactionWire {
    id: EntryId,
    agent: AgentId,
    summary: String,
    covers_up_to: EntryId,
    #[serde(default, deserialize_with = "crate::json::optional")]
    replay: Option<ReplayMaterial>,
    #[serde(default, deserialize_with = "crate::json::optional")]
    producer: Option<CompactionProducer>,
    #[serde(default, deserialize_with = "super::present")]
    author: bool,
    #[serde(default, deserialize_with = "crate::json::optional")]
    observed_at: Option<ObservedAt>,
}

impl Compaction {
    pub fn new(
        id: EntryId,
        agent: AgentId,
        summary: impl Into<String>,
        covers_up_to: EntryId,
    ) -> Result<Self, Error> {
        let summary = PlainText::new(summary).map_err(|error| locate(error.at("summary"), id))?;
        Ok(Compaction {
            id,
            agent,
            summary,
            covers_up_to,
            replay: None,
            producer: None,
            observed_at: None,
        })
    }

    pub fn with_replay(mut self, replay: ReplayMaterial) -> Self {
        self.replay = Some(replay);
        self
    }

    pub fn with_producer(mut self, producer: CompactionProducer) -> Self {
        self.producer = Some(producer);
        self
    }

    pub fn with_observed_at(mut self, observed_at: ObservedAt) -> Self {
        self.observed_at = Some(observed_at);
        self
    }

    pub fn id(&self) -> EntryId {
        self.id
    }

    pub fn agent(&self) -> AgentId {
        self.agent
    }

    pub fn summary(&self) -> &str {
        self.summary.as_str()
    }

    pub fn covers_up_to(&self) -> EntryId {
        self.covers_up_to
    }

    pub fn replay(&self) -> Option<&ReplayMaterial> {
        self.replay.as_ref()
    }

    pub fn producer(&self) -> Option<&CompactionProducer> {
        self.producer.as_ref()
    }

    pub fn observed_at(&self) -> Option<&ObservedAt> {
        self.observed_at.as_ref()
    }
}

impl TryFrom<CompactionWire> for Compaction {
    type Error = Error;

    fn try_from(wire: CompactionWire) -> Result<Self, Error> {
        refuse_author(wire.author, wire.id)?;
        let mut compaction = Compaction::new(wire.id, wire.agent, wire.summary, wire.covers_up_to)?;
        compaction.replay = wire.replay;
        compaction.producer = wire.producer;
        compaction.observed_at = wire.observed_at;
        Ok(compaction)
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "ProducerWire")]
pub struct CompactionProducer {
    platform: String,
    model: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProducerWire {
    platform: String,
    model: String,
}

impl CompactionProducer {
    pub fn new(platform: impl Into<String>, model: impl Into<String>) -> Result<Self, Error> {
        let (platform, model) = (platform.into(), model.into());
        if platform.trim().is_empty() {
            return Err(Error::new(ErrorCode::InvalidContent).at("platform"));
        }
        if model.trim().is_empty() {
            return Err(Error::new(ErrorCode::InvalidContent).at("model"));
        }
        Ok(CompactionProducer { platform, model })
    }

    pub fn platform(&self) -> &str {
        &self.platform
    }

    pub fn model(&self) -> &str {
        &self.model
    }
}

impl TryFrom<ProducerWire> for CompactionProducer {
    type Error = Error;

    fn try_from(wire: ProducerWire) -> Result<Self, Error> {
        CompactionProducer::new(wire.platform, wire.model)
    }
}
