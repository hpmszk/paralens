use std::collections::{HashMap, HashSet};

use alloy_primitives::Address;

use crate::reconstruction::RawTransaction;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TruthRequirement {
    Heuristic,
    Truth,
}

pub fn classify_truth_requirement(raw: &RawTransaction) -> TruthRequirement {
    if raw
        .traces
        .iter()
        .any(|trace| matches_ci(trace.call_type.as_deref(), "delegatecall"))
    {
        return TruthRequirement::Truth;
    }
    // here we are getting log addresses, 
    // if in the downstream is iterating thru this we should make this as cache and use this,
    // dont iterate through this every time.
    let log_addresses: HashSet<Address> = raw.logs.iter().map(|log| log.address).collect();
    let mut callee_counts: HashMap<Address, usize> = HashMap::new();
    let mut trace_callees = HashSet::new();
    for trace in &raw.traces {
        if let Some(callee) = trace.to.or(trace.created_address).filter(|addr| !addr.is_zero()) {
            *callee_counts.entry(callee).or_insert(0) += 1;
            trace_callees.insert(callee);
        }
    }
    if callee_counts
        .iter()
        .any(|(callee, count)| *count >= 2 && log_addresses.contains(callee))
    {
        return TruthRequirement::Truth;
    }

    if raw.traces.iter().any(|trace| trace.error.is_some()) && !raw.logs.is_empty() {
        return TruthRequirement::Truth;
    }

    if raw.traces.iter().any(|trace| {
        let is_create = matches_ci(trace.trace_type.as_deref(), "create")
            || matches_ci(trace.call_type.as_deref(), "create")
            || matches_ci(trace.call_type.as_deref(), "create2");
        is_create
            && trace
                .created_address
                .map(|created| log_addresses.contains(&created))
                .unwrap_or(false)
    }) {
        return TruthRequirement::Truth;
    }

    if raw
        .traces
        .iter()
        .map(|trace| trace.trace_address.len())
        .max()
        .unwrap_or(0)
        > 5
    {
        return TruthRequirement::Truth;
    }

    if raw.traces.len() > 10 {
        return TruthRequirement::Truth;
    }

    if log_addresses
        .iter()
        .any(|address| !trace_callees.contains(address))
    {
        return TruthRequirement::Truth;
    }

    TruthRequirement::Heuristic
}

fn matches_ci(value: Option<&str>, expected: &str) -> bool {
    value
        .map(|value| value.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}
