//! Causal adjacency for L4 (`docs/motifs.md` §7.1).

use std::collections::{BTreeSet, HashMap, VecDeque};

use smallvec::SmallVec;

use crate::execution_graph::cluster::ClusterId;
use crate::execution_graph::{ExecutionGraph, causal::EdgeKind};

#[derive(Debug, Clone)]
pub struct CausalAdjacency {
    forward_frame_contains: HashMap<ClusterId, SmallVec<[ClusterId; 4]>>,
    forward_all: HashMap<ClusterId, SmallVec<[ClusterId; 8]>>,
}

impl CausalAdjacency {
    pub fn build(graph: &ExecutionGraph) -> Self {
        let mut forward_frame_contains: HashMap<ClusterId, SmallVec<[ClusterId; 4]>> =
            HashMap::new();
        let mut forward_all: HashMap<ClusterId, SmallVec<[ClusterId; 8]>> = HashMap::new();

        for edge in &graph.edges {
            if matches!(edge.kind, EdgeKind::FrameContains) {
                forward_frame_contains
                    .entry(edge.from)
                    .or_default()
                    .push(edge.to);
            }
            forward_all.entry(edge.from).or_default().push(edge.to);
        }

        for v in forward_frame_contains.values_mut() {
            v.sort();
            v.dedup();
        }
        for v in forward_all.values_mut() {
            v.sort();
            v.dedup();
        }

        Self {
            forward_frame_contains,
            forward_all,
        }
    }

    pub fn frame_contains_children(&self, id: ClusterId) -> &[ClusterId] {
        self.forward_frame_contains
            .get(&id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Forward neighbors on any causal edge (`FrameContains`, `AssetHandoff`, …).
    #[inline]
    pub fn causal_successors(&self, id: ClusterId) -> &[ClusterId] {
        self.forward_all
            .get(&id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// BFS using only `FrameContains` edges, max `max_depth` hops from `from` (§6.3).
    pub fn bfs_frame_contains(
        &self,
        from: ClusterId,
        target: ClusterId,
        max_depth: u8,
    ) -> bool {
        let mut queue: VecDeque<(ClusterId, u8)> = VecDeque::new();
        let mut visited: BTreeSet<ClusterId> = BTreeSet::new();
        queue.push_back((from, 0));
        visited.insert(from);
        while let Some((current, depth)) = queue.pop_front() {
            if current == target {
                return true;
            }
            if depth >= max_depth {
                continue;
            }
            for &next in self.frame_contains_children(current) {
                if visited.insert(next) {
                    queue.push_back((next, depth + 1));
                }
            }
        }
        false
    }

    /// Minimum number of `FrameContains` edges from `from` to `target`, if reachable within `max_depth`.
    pub fn frame_contains_min_hops(
        &self,
        from: ClusterId,
        target: ClusterId,
        max_depth: u8,
    ) -> Option<u8> {
        if from == target {
            return Some(0);
        }
        let mut queue: VecDeque<(ClusterId, u8)> = VecDeque::new();
        let mut visited: BTreeSet<ClusterId> = BTreeSet::new();
        queue.push_back((from, 0));
        visited.insert(from);
        while let Some((current, depth)) = queue.pop_front() {
            if depth >= max_depth {
                continue;
            }
            for &next in self.frame_contains_children(current) {
                if next == target {
                    return Some(depth + 1);
                }
                if visited.insert(next) {
                    queue.push_back((next, depth + 1));
                }
            }
        }
        None
    }

    /// Reachability using any causal edge (§6.6 `causal_path_exists_any_edge_type`).
    pub fn path_exists_any(&self, from: ClusterId, target: ClusterId) -> bool {
        let mut queue: VecDeque<ClusterId> = VecDeque::new();
        let mut visited: BTreeSet<ClusterId> = BTreeSet::new();
        queue.push_back(from);
        visited.insert(from);
        while let Some(current) = queue.pop_front() {
            if current == target {
                return true;
            }
            for &next in self.forward_all.get(&current).map(|v| v.as_slice()).unwrap_or(&[]) {
                if visited.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        false
    }

    /// Shortest path length in clusters from `from` to `target` (any edge), for interior count.
    /// Returns `None` if unreachable.
    pub fn shortest_path_len_clusters(&self, from: ClusterId, target: ClusterId) -> Option<usize> {
        let mut queue: VecDeque<(ClusterId, usize)> = VecDeque::new();
        let mut visited: BTreeSet<ClusterId> = BTreeSet::new();
        queue.push_back((from, 0));
        visited.insert(from);
        while let Some((current, d)) = queue.pop_front() {
            if current == target {
                return Some(d);
            }
            for &next in self.forward_all.get(&current).map(|v| v.as_slice()).unwrap_or(&[]) {
                if visited.insert(next) {
                    queue.push_back((next, d + 1));
                }
            }
        }
        None
    }
}
