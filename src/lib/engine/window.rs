//! Sliding window: aggregate actions by entity and time window.

use crate::normalize::NormalizedAction;
use std::collections::HashMap;

/// Sliding window per entity: keeps actions within the window duration.
pub struct SlidingWindow {
    per_entity: HashMap<String, Vec<(i64, String)>>,
    window_secs: i64,
}

impl SlidingWindow {
    pub fn new(window_secs: i64) -> Self {
        Self {
            per_entity: HashMap::new(),
            window_secs,
        }
    }

    /// Add an action and evict older entries. Returns the list of (timestamp, tx_hash) in window for "from" entity.
    pub fn push(&mut self, action: &NormalizedAction, now_secs: i64) -> Vec<(i64, String)> {
        let cutoff = now_secs - self.window_secs;
        let from_entries = self.per_entity.entry(action.from.clone()).or_default();
        from_entries.push((action.timestamp, action.tx_hash.clone()));
        from_entries.retain(|(ts, _)| *ts >= cutoff);
        from_entries.sort_by_key(|(ts, _)| *ts);
        from_entries.clone()
    }
}
