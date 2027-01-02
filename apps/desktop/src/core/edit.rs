use anyhow::{Context, Result};
use uuid::Uuid;

use super::graph::{
    BoundedContext, CardKind, ContextPattern, ContextRelation, DddRelation, DomainKind, Edge,
    Graph, Node, ProjectMode,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GraphItem {
    Node(Uuid),
    Edge(Uuid),
    Context(Uuid),
    ContextRelation(Uuid),
}

#[derive(Default, PartialEq)]
pub struct EditFields {
    pub name: String,
    pub kind: Option<String>,
    pub card_kind: Option<CardKind>,
    pub description: Option<String>,
    pub reference: Option<String>,
    pub membership: Option<Uuid>,
    pub domain: Option<DomainKind>,
    pub pattern: ContextPattern,
    pub ends: [Option<Uuid>; 2],
    pub relation: Option<DddRelation>,
}

impl EditFields {
    pub fn from_graph(item: GraphItem, graph: &Graph) -> Option<Self> {
        match item {
            GraphItem::Node(id) => graph.nodes().get(&id).map(|node| Self {
                name: node.name.clone(),
                kind: node.kind.clone().filter(|text| !text.is_empty()),
                card_kind: node.event_storming_kind,
                membership: graph.context_map().memberships.get(&id).copied(),
                description: node.description.clone().filter(|text| !text.is_empty()),
                reference: node
                    .source_reference
                    .clone()
                    .filter(|text| !text.is_empty()),
                ..Self::default()
            }),
            GraphItem::Edge(id) => graph.edges().get(&id).map(|edge| Self {
                name: edge.label.clone(),
                description: edge.note.clone().filter(|text| !text.is_empty()),
                reference: edge
                    .source_reference
                    .clone()
                    .filter(|text| !text.is_empty()),
                ends: [Some(edge.source_id), Some(edge.target_id)],
                relation: edge.event_storming_relation,
                ..Self::default()
            }),
            GraphItem::Context(id) => graph.context_map().contexts.get(&id).map(|context| Self {
                name: context.name.clone(),
                domain: context.domain,
                description: context.description.clone().filter(|text| !text.is_empty()),
                reference: context
                    .source_reference
                    .clone()
                    .filter(|text| !text.is_empty()),
                ..Self::default()
            }),
            GraphItem::ContextRelation(id) => {
                graph.context_map().relations.get(&id).map(|relation| Self {
                    name: relation.label.clone(),
                    pattern: relation.pattern,
                    description: relation.note.clone().filter(|text| !text.is_empty()),
                    reference: relation
                        .source_reference
                        .clone()
                        .filter(|text| !text.is_empty()),
                    ends: [Some(relation.source_id), Some(relation.target_id)],
                    ..Self::default()
                })
            }
        }
    }

    pub fn apply(
        mut self,
        item: GraphItem,
        mut graph: Graph,
        is_new: bool,
    ) -> (Graph, Result<Self>) {
        let result = self.update(item, &mut graph, is_new).map(|()| self);
        (graph, result)
    }

    fn update(&mut self, item: GraphItem, graph: &mut Graph, is_new: bool) -> Result<()> {
        self.name = self.name.trim().to_owned();
        match item {
            GraphItem::Node(id) => {
                if graph.mode() == ProjectMode::Ddd && is_new {
                    self.card_kind.context("カード種別を選んでください")?;
                }
                // Validate both parts of the edit before changing the node.
                graph.validate_membership_target(self.membership)?;
                graph.put_node(Node {
                    id,
                    name: self.name.clone(),
                    kind: self.kind.clone(),
                    description: self.description.clone(),
                    source_reference: self.reference.clone(),
                    event_storming_kind: self.card_kind,
                })?;
                graph.set_context_membership(id, self.membership)?;
                graph.place_unpositioned();
            }
            GraphItem::Edge(id) => {
                graph.put_edge(Edge {
                    id,
                    source_id: self.ends[0].context("始点ノードを選んでください")?,
                    target_id: self.ends[1].context("終点ノードを選んでください")?,
                    label: self.name.clone(),
                    note: self.description.clone(),
                    source_reference: self.reference.clone(),
                    event_storming_relation: self.relation,
                })?;
            }
            GraphItem::Context(id) => graph.put_context(BoundedContext {
                id,
                name: self.name.clone(),
                domain: self.domain,
                description: self.description.clone(),
                source_reference: self.reference.clone(),
            })?,
            GraphItem::ContextRelation(id) => {
                if self.name.is_empty() {
                    self.name = self.pattern.label().to_owned();
                }
                graph.put_context_relation(ContextRelation {
                    id,
                    source_id: self.ends[0].context("始点のコンテキストを選んでください")?,
                    target_id: self.ends[1].context("終点のコンテキストを選んでください")?,
                    label: self.name.clone(),
                    pattern: self.pattern,
                    note: self.description.clone(),
                    source_reference: self.reference.clone(),
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_membership_returns_the_original_graph() {
        let mut graph = Graph::default();
        let id = Uuid::from_u128(1);
        graph
            .put_node(Node {
                id,
                name: "注文".into(),
                kind: None,
                description: None,
                source_reference: None,
                event_storming_kind: None,
            })
            .unwrap();
        let original = graph.clone();
        let fields = EditFields {
            name: "発注".into(),
            membership: Some(Uuid::from_u128(2)),
            ..EditFields::default()
        };

        let (graph, result) = fields.apply(GraphItem::Node(id), graph, false);

        assert!(result.is_err());
        assert_eq!(graph, original);
    }
}
