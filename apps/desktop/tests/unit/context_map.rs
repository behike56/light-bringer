use super::{context, node, position};
use crate::core::graph::{ContextPosition, ContextSize, Graph, ProjectMode};

#[test]
fn moving_a_context_skips_members_without_positions() {
    let mut graph = Graph::new(ProjectMode::Ddd);
    let sales = context(10, "受注");
    let placed = position(1, 15.0, 25.0);
    let unplaced = node(2, "注文を確定する");
    graph.put_context(sales.clone()).unwrap();
    graph.put_node(node(1, "注文を受け付ける")).unwrap();
    graph.put_node(unplaced.clone()).unwrap();
    graph
        .set_context_membership(placed.node_id, Some(sales.id))
        .unwrap();
    graph
        .set_context_membership(unplaced.id, Some(sales.id))
        .unwrap();
    graph.put_position(placed).unwrap();
    let new_bounds = ContextPosition {
        context_id: sales.id,
        x: -20.0,
        y: 20.0,
        size: None,
    };

    let moved = graph.move_context(new_bounds, -20.0, 20.0).unwrap();

    assert_eq!(moved, [placed.node_id]);
    assert_eq!(graph.context_map().positions[&sales.id], new_bounds);
    assert_eq!(graph.positions()[&placed.node_id], position(1, -5.0, 45.0));
    assert!(!graph.positions().contains_key(&unplaced.id));
    assert_eq!(graph.context_map().memberships[&unplaced.id], sales.id);
}

#[test]
fn moving_a_context_keeps_all_positions_when_a_member_coordinate_overflows() {
    let mut graph = Graph::new(ProjectMode::Ddd);
    let sales = context(10, "受注");
    graph.put_context(sales.clone()).unwrap();
    for (card, position) in [
        (node(1, "注文を受け付ける"), position(1, 0.0, 20.0)),
        (node(2, "注文を確定する"), position(2, f64::MAX, 40.0)),
    ] {
        let id = card.id;
        graph.put_node(card).unwrap();
        graph.set_context_membership(id, Some(sales.id)).unwrap();
        graph.put_position(position).unwrap();
    }
    let bounds = ContextPosition {
        context_id: sales.id,
        x: 0.0,
        y: 0.0,
        size: None,
    };
    graph.put_context_position(bounds).unwrap();
    let original = graph.clone();

    let result = graph.move_context(
        ContextPosition {
            x: f64::MAX,
            ..bounds
        },
        f64::MAX,
        0.0,
    );

    assert!(result.is_err());
    assert_eq!(graph, original);
}

#[test]
fn context_bounds_require_positive_finite_dimensions() {
    let mut graph = Graph::new(ProjectMode::Ddd);
    let sales = context(10, "受注");
    graph.put_context(sales.clone()).unwrap();
    let original_bounds = ContextPosition {
        context_id: sales.id,
        x: 0.0,
        y: 0.0,
        size: Some(ContextSize {
            width: 240.0,
            height: 160.0,
        }),
    };
    graph.put_context_position(original_bounds).unwrap();

    for (width, height) in [
        (0.0, 160.0),
        (-1.0, 160.0),
        (240.0, 0.0),
        (240.0, -1.0),
        (f64::INFINITY, 160.0),
        (240.0, f64::NAN),
    ] {
        let bounds = ContextPosition {
            size: Some(ContextSize { width, height }),
            ..original_bounds
        };

        assert!(
            graph.put_context_position(bounds).is_err(),
            "size of {width} × {height}"
        );
        assert_eq!(graph.context_map().positions[&sales.id], original_bounds);
    }
}
