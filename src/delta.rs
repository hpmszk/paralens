//! Net balance deltas from DAG edges (e.g. for flash-loan checks).

use std::collections::HashMap;

use crate::dag::{Asset, Edge, Node};

/// Net balance delta per (node, asset). Positive = received, negative = sent.
pub fn compute_delta(edges: &[Edge]) -> HashMap<(Node, Asset), i128> {
    let mut map = HashMap::new();
    for e in edges {
        *map.entry((e.from, e.asset)).or_insert(0) -= e.amount as i128;
        *map.entry((e.to, e.asset)).or_insert(0) += e.amount as i128;
    }
    map
}
