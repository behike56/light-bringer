use std::collections::BTreeMap;

use uuid::Uuid;

use super::position;
use crate::core::alignment::{Alignment, Axis, Placement};

#[test]
fn vertical_center_alignment_changes_only_y_of_selected_cards() {
    let top = position(1, -5.0, 10.0);
    let bottom = position(2, 20.0, 50.0);
    let unselected = position(3, 30.0, 100.0);
    let positions = BTreeMap::from([
        (top.node_id, top),
        (bottom.node_id, bottom),
        (unselected.node_id, unselected),
    ]);

    let change = Alignment(Axis::Vertical, Placement::Center)
        .plan(&positions, [top.node_id, bottom.node_id].into_iter(), 44.0)
        .unwrap()
        .expect("selected cards should move");

    assert_eq!(change.before, [top, bottom]);
    assert_eq!(
        change.after,
        [position(1, -5.0, 30.0), position(2, 20.0, 30.0)]
    );
}

#[test]
fn alignment_ignores_movement_at_or_below_the_threshold() {
    let cases = [(0.0, false), (0.001, false), (0.001_f64.next_up(), true)];
    for (x, should_move) in cases {
        let first = position(1, 0.0, 20.0);
        let second = position(2, x, 40.0);
        let positions = BTreeMap::from([(first.node_id, first), (second.node_id, second)]);

        let change = Alignment(Axis::Horizontal, Placement::Start)
            .plan(&positions, positions.keys().copied(), 156.0)
            .unwrap();

        assert_eq!(change.is_some(), should_move, "movement of {x}");
    }
}

#[test]
fn distribution_requires_three_selected_cards() {
    let first = position(1, 0.0, 20.0);
    let second = position(2, 400.0, 40.0);
    let unselected = position(3, 800.0, 60.0);
    let positions = BTreeMap::from([
        (first.node_id, first),
        (second.node_id, second),
        (unselected.node_id, unselected),
    ]);

    let result = Alignment(Axis::Horizontal, Placement::Distribute).plan(
        &positions,
        [first.node_id, second.node_id].into_iter(),
        156.0,
    );

    assert!(result.is_err());
}

#[test]
fn alignment_rejects_a_selection_with_an_unpositioned_card() {
    let first = position(1, 0.0, 20.0);
    let second = position(2, 400.0, 40.0);
    let positions = BTreeMap::from([(first.node_id, first), (second.node_id, second)]);

    let result = Alignment(Axis::Horizontal, Placement::End).plan(
        &positions,
        [first.node_id, second.node_id, Uuid::from_u128(3)].into_iter(),
        156.0,
    );

    assert!(result.is_err());
}
