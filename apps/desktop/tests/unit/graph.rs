use uuid::Uuid;

use super::{node, position};
use crate::core::graph::{Edge, Graph, ProjectMode};

#[test]
fn restoring_records_reports_duplicate_ids_in_each_collection() {
    let source = node(1, "注文");
    let target = node(2, "明細");
    let edge = Edge {
        id: Uuid::from_u128(3),
        source_id: source.id,
        target_id: target.id,
        label: "注文に含まれる".into(),
        note: None,
        source_reference: None,
        event_storming_relation: None,
    };
    let position = position(1, 10.0, 20.0);

    let error = Graph::from_records(
        ProjectMode::Free,
        vec![source.clone(), target, source.clone()],
        vec![edge.clone(), edge.clone()],
        vec![position, position],
    )
    .unwrap_err()
    .to_string();

    for (record, id) in [
        ("nodes[2]", source.id),
        ("edges[1]", edge.id),
        ("node_positions[1]", source.id),
    ] {
        assert!(
            error.contains(&format!("{record} ID {id} が重複")),
            "{error}"
        );
    }
}
