use anyhow::Result;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::graph::{CardKind, DddRelation, Graph, ProjectMode};

pub trait PublicationStore {
    fn init(&self) -> Result<u32>;
    fn require_schema(&self) -> Result<()>;
    fn head(&self) -> Result<Option<Head>>;
    fn receipt(&self, request_id: Uuid) -> Result<Option<Receipt>>;
    fn publish(
        &self,
        graph: &Graph,
        expected_revision: i64,
        request_id: Uuid,
    ) -> Result<Publication>;
    fn snapshot(&self) -> Result<(Head, Graph)>;
    fn search(&self, command_id: Uuid, depth: u8, limit: u16) -> Result<(Head, Vec<SearchPath>)>;
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Head {
    pub revision: i64,
    pub mode: ProjectMode,
    pub content_hash: String,
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub struct Receipt {
    pub expected_revision: i64,
    pub revision: i64,
    pub content_hash: String,
}

#[derive(Debug, Serialize)]
pub struct Publication {
    #[serde(flatten)]
    pub receipt: Receipt,
    pub replayed: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PathNode {
    pub id: Uuid,
    pub name: String,
    pub source_reference: Option<String>,
    pub event_storming_kind: CardKind,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PathEdge {
    pub id: Uuid,
    pub label: String,
    pub source_reference: Option<String>,
    pub event_storming_relation: DddRelation,
}

#[derive(Debug, Serialize)]
pub struct SearchPath {
    pub nodes: Vec<PathNode>,
    pub edges: Vec<PathEdge>,
}
