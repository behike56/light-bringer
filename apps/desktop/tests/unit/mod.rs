mod alignment;
mod canvas_view;
mod context_map;
mod edit;
mod graph;
mod publication;

use uuid::Uuid;

use crate::core::graph::{BoundedContext, Node, Position};

fn node(id: u128, name: &str) -> Node {
    Node {
        id: Uuid::from_u128(id),
        name: name.into(),
        kind: None,
        description: None,
        source_reference: None,
        event_storming_kind: None,
    }
}

fn context(id: u128, name: &str) -> BoundedContext {
    BoundedContext {
        id: Uuid::from_u128(id),
        name: name.into(),
        domain: None,
        description: None,
        source_reference: None,
    }
}

fn position(node_id: u128, x: f64, y: f64) -> Position {
    Position {
        node_id: Uuid::from_u128(node_id),
        x,
        y,
    }
}
