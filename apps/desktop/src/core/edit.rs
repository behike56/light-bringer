use std::fmt;

use anyhow::Context;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditField {
    Name,
    CardKind,
    Membership,
    Source,
    Target,
}

#[derive(Debug)]
pub struct EditError {
    pub field: EditField,
    cause: anyhow::Error,
}

impl EditError {
    fn at(field: EditField) -> impl FnOnce(anyhow::Error) -> Self {
        move |cause| Self { field, cause }
    }
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}

impl std::error::Error for EditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause.source()
    }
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
    ) -> (Graph, Result<Self, EditError>) {
        let result = self.update(item, &mut graph, is_new).map(|()| self);
        (graph, result)
    }

    fn update(
        &mut self,
        item: GraphItem,
        graph: &mut Graph,
        is_new: bool,
    ) -> Result<(), EditError> {
        self.name = self.name.trim().to_owned();
        match item {
            GraphItem::Node(id) => {
                if graph.mode() == ProjectMode::Ddd && is_new {
                    self.card_kind
                        .context("カード種別を選んでください")
                        .map_err(EditError::at(EditField::CardKind))?;
                }
                // Validate both parts of the edit before changing the node.
                graph
                    .validate_membership_target(self.membership)
                    .map_err(EditError::at(EditField::Membership))?;
                graph
                    .put_node(Node {
                        id,
                        name: self.name.clone(),
                        kind: self.kind.clone(),
                        description: self.description.clone(),
                        source_reference: self.reference.clone(),
                        event_storming_kind: self.card_kind,
                    })
                    .map_err(|cause| EditError {
                        field: if self.name.is_empty() {
                            EditField::Name
                        } else {
                            EditField::CardKind
                        },
                        cause,
                    })?;
                graph
                    .set_context_membership(id, self.membership)
                    .map_err(EditError::at(EditField::Membership))?;
                graph.place_unpositioned();
            }
            GraphItem::Edge(id) => {
                let source_id = self.ends[0]
                    .context("始点ノードを選んでください")
                    .map_err(EditError::at(EditField::Source))?;
                let target_id = self.ends[1]
                    .context("終点ノードを選んでください")
                    .map_err(EditError::at(EditField::Target))?;
                graph
                    .put_edge(Edge {
                        id,
                        source_id,
                        target_id,
                        label: self.name.clone(),
                        note: self.description.clone(),
                        source_reference: self.reference.clone(),
                        event_storming_relation: self.relation,
                    })
                    .map_err(|cause| EditError {
                        field: if self.name.is_empty() {
                            EditField::Name
                        } else if !graph.nodes().contains_key(&source_id) {
                            EditField::Source
                        } else {
                            EditField::Target
                        },
                        cause,
                    })?;
            }
            GraphItem::Context(id) => graph
                .put_context(BoundedContext {
                    id,
                    name: self.name.clone(),
                    domain: self.domain,
                    description: self.description.clone(),
                    source_reference: self.reference.clone(),
                })
                .map_err(EditError::at(EditField::Name))?,
            GraphItem::ContextRelation(id) => {
                if self.name.is_empty() {
                    self.name = self.pattern.label().to_owned();
                }
                let source_id = self.ends[0]
                    .context("始点のコンテキストを選んでください")
                    .map_err(EditError::at(EditField::Source))?;
                let target_id = self.ends[1]
                    .context("終点のコンテキストを選んでください")
                    .map_err(EditError::at(EditField::Target))?;
                graph
                    .put_context_relation(ContextRelation {
                        id,
                        source_id,
                        target_id,
                        label: self.name.clone(),
                        pattern: self.pattern,
                        note: self.description.clone(),
                        source_reference: self.reference.clone(),
                    })
                    .map_err(|cause| EditError {
                        field: if !graph.context_map().contexts.contains_key(&source_id) {
                            EditField::Source
                        } else {
                            EditField::Target
                        },
                        cause,
                    })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph_with_endpoints() -> (Graph, Uuid, Uuid) {
        let node = Uuid::from_u128(1);
        let context = Uuid::from_u128(2);
        let mut graph = Graph::default();
        graph
            .put_node(Node {
                id: node,
                name: "注文".into(),
                kind: None,
                description: None,
                source_reference: None,
                event_storming_kind: None,
            })
            .unwrap();
        graph
            .put_context(BoundedContext {
                id: context,
                name: "販売".into(),
                domain: None,
                description: None,
                source_reference: None,
            })
            .unwrap();
        (graph, node, context)
    }

    #[test]
    fn reports_required_names_that_are_empty_or_only_whitespace() {
        let (original, node, _) = graph_with_endpoints();
        let id = Uuid::from_u128(3);

        for (case, item, name) in [
            ("empty node name", GraphItem::Node(id), ""),
            ("blank relation name", GraphItem::Edge(id), " \t "),
            ("blank context name", GraphItem::Context(id), "\u{3000}"),
        ] {
            let fields = EditFields {
                name: name.into(),
                ends: [Some(node); 2],
                ..EditFields::default()
            };

            let (graph, result) = fields.apply(item, original.clone(), true);

            assert_eq!(result.err().expect(case).field, EditField::Name, "{case}");
            assert_eq!(graph, original, "{case}");
        }
    }

    #[test]
    fn reports_the_card_kind_when_adding_an_unclassified_ddd_card() {
        let original = Graph::new(ProjectMode::Ddd);
        let fields = EditFields {
            name: "注文".into(),
            ..EditFields::default()
        };

        let (graph, result) =
            fields.apply(GraphItem::Node(Uuid::from_u128(1)), original.clone(), true);

        let error = result.err().expect("a new DDD card requires a kind");
        assert_eq!(error.field, EditField::CardKind);
        assert_eq!(graph, original);
    }

    #[test]
    fn reports_the_relation_endpoint_that_needs_correction() {
        let (original, node, context) = graph_with_endpoints();
        let edge = GraphItem::Edge(Uuid::from_u128(3));
        let relation = GraphItem::ContextRelation(Uuid::from_u128(4));
        let missing = Uuid::from_u128(5);

        for (case, item, ends, expected) in [
            (
                "unselected node source",
                edge,
                [None, Some(node)],
                EditField::Source,
            ),
            (
                "unselected node target",
                edge,
                [Some(node), None],
                EditField::Target,
            ),
            (
                "unknown node source",
                edge,
                [Some(missing), Some(node)],
                EditField::Source,
            ),
            (
                "unknown node target",
                edge,
                [Some(node), Some(missing)],
                EditField::Target,
            ),
            (
                "unselected context source",
                relation,
                [None, Some(context)],
                EditField::Source,
            ),
            (
                "unselected context target",
                relation,
                [Some(context), None],
                EditField::Target,
            ),
            (
                "unknown context source",
                relation,
                [Some(missing), Some(context)],
                EditField::Source,
            ),
            (
                "unknown context target",
                relation,
                [Some(context), Some(missing)],
                EditField::Target,
            ),
            (
                "same context at both ends",
                relation,
                [Some(context); 2],
                EditField::Target,
            ),
        ] {
            let fields = EditFields {
                name: "関係".into(),
                ends,
                ..EditFields::default()
            };

            let (graph, result) = fields.apply(item, original.clone(), true);

            assert_eq!(result.err().expect(case).field, expected, "{case}");
            assert_eq!(graph, original, "{case}");
        }
    }

    #[test]
    fn uses_the_pattern_label_when_the_context_relation_name_is_blank() {
        let (mut graph, _, context) = graph_with_endpoints();
        let target = Uuid::from_u128(3);
        let id = Uuid::from_u128(4);
        graph
            .put_context(BoundedContext {
                id: target,
                name: "出荷".into(),
                domain: None,
                description: None,
                source_reference: None,
            })
            .unwrap();
        let fields = EditFields {
            name: " ".into(),
            ends: [Some(context), Some(target)],
            pattern: ContextPattern::Partnership,
            ..EditFields::default()
        };

        let (graph, result) = fields.apply(GraphItem::ContextRelation(id), graph, true);

        assert_eq!(result.unwrap().name, "パートナーシップ");
        assert_eq!(graph.context_map().relations[&id].label, "パートナーシップ");
    }

    #[test]
    fn invalid_membership_returns_the_original_graph() {
        let (graph, id, _) = graph_with_endpoints();
        let original = graph.clone();
        let fields = EditFields {
            name: "発注".into(),
            membership: Some(Uuid::from_u128(3)),
            ..EditFields::default()
        };

        let (graph, result) = fields.apply(GraphItem::Node(id), graph, false);

        assert_eq!(
            result.err().expect("unknown membership").field,
            EditField::Membership
        );
        assert_eq!(graph, original);
    }
}
