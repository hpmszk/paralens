use crate::SemanticClassification;

use super::types::FlowPattern;

pub fn classify_flow(semantic: &SemanticClassification) -> FlowPattern {
    if semantic.economic_summary.capital_cycle {
        return FlowPattern::RoundTrip;
    }

    let route_len = semantic.economic_narrative.route.len();
    if route_len == 0 && semantic.execution_graph.largest_component_size <= 2 {
        FlowPattern::SimpleTransfer
    } else if route_len >= 3 || semantic.strategy_result.composite {
        FlowPattern::Composite
    } else {
        FlowPattern::SwapFlow
    }
}
