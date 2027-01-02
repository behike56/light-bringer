use uuid::Uuid;

use super::{context, node};
use crate::core::{
    edit::{EditFields, GraphItem},
    graph::{ContextPattern, Graph, ProjectMode},
};

#[test]
fn creating_a_ddd_card_requires_a_card_kind() {
    let graph = Graph::new(ProjectMode::Ddd);
    let original = graph.clone();
    let fields = EditFields {
        name: "注文を受け付ける".into(),
        ..EditFields::default()
    };

    let (graph, result) = fields.apply(GraphItem::Node(Uuid::from_u128(1)), graph, true);

    assert!(result.is_err());
    assert_eq!(graph, original);
}

#[test]
fn editing_an_existing_untyped_card_in_ddd_mode_keeps_it_untyped() {
    let mut graph = Graph::new(ProjectMode::Ddd);
    let card = node(1, "注文");
    let id = card.id;
    graph.put_node(card).unwrap();
    let item = GraphItem::Node(id);
    let mut fields = EditFields::from_graph(item, &graph).unwrap();
    fields.name = " 受注 ".into();

    let (graph, result) = fields.apply(item, graph, false);

    assert_eq!(result.unwrap().name, "受注");
    assert_eq!(graph.nodes()[&id], node(1, "受注"));
}

#[test]
fn creating_a_card_relation_requires_both_endpoints() {
    let mut graph = Graph::new(ProjectMode::Free);
    let source = node(1, "注文");
    let target = node(2, "明細");
    graph.put_node(source.clone()).unwrap();
    graph.put_node(target.clone()).unwrap();
    let item = GraphItem::Edge(Uuid::from_u128(3));

    for ends in [[Some(source.id), None], [None, Some(target.id)]] {
        let fields = EditFields {
            name: "注文に含まれる".into(),
            ends,
            ..EditFields::default()
        };

        let (updated, result) = fields.apply(item, graph.clone(), true);

        assert!(result.is_err(), "endpoints of {ends:?}");
        assert_eq!(updated, graph);
    }
}

#[test]
fn a_context_relation_with_a_blank_name_uses_its_pattern_name() {
    let mut graph = Graph::new(ProjectMode::Ddd);
    let sales = context(10, "受注");
    let inventory = context(11, "在庫");
    graph.put_context(sales.clone()).unwrap();
    graph.put_context(inventory.clone()).unwrap();
    let id = Uuid::from_u128(12);
    let fields = EditFields {
        name: " \t".into(),
        pattern: ContextPattern::CustomerSupplier,
        ends: [Some(sales.id), Some(inventory.id)],
        ..EditFields::default()
    };

    let (graph, result) = fields.apply(GraphItem::ContextRelation(id), graph, true);

    assert_eq!(result.unwrap().name, "顧客／供給者");
    let relation = &graph.context_map().relations[&id];
    assert_eq!(relation.label, "顧客／供給者");
    assert_eq!(relation.source_id, sales.id);
    assert_eq!(relation.target_id, inventory.id);
}
