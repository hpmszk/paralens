//! Accounting policies for the future stateful engine.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountingPolicy {
    pub policy_id: String,
    pub lot_selection: LotSelectionMethod,
    pub mark_policy: MarkPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LotSelectionMethod {
    Fifo,
    Lifo,
    WeightedAverageCost,
    SpecificIdentification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MarkPolicy {
    Cost,
    MarkToMarket,
}
