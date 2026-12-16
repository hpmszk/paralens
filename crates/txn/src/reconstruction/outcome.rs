//! Execution outcome: success vs reverted, with gas for every transaction.
//!
//! **Plan: don’t ignore failed transactions**
//!
//! - **Value-flow (L1–L4):** Reverted txs produce *no* movements/transfers/flow (EVM semantics:
//!   state rolled back). So L1 returns empty movements when `status != 1`.
//! - **Analytics:** Every tx is still analyzed. We expose an **execution outcome** (success vs
//!   reverted) and **gas used** so that:
//!   - Reverted txs can be shown as "Status: Reverted", "Gas used: X", "Gas payer: from".
//!   - Failed txs consume gas; that cost can be displayed and, in the future, modeled in flow.
//!
//! **Possible extensions (not in scope here):**
//! - Model gas burn in L3 (e.g. gas_payer → burn) so reverted txs show a gas-cost flow.
//! - Optional "attempted" reconstruction (what would have moved if the tx had not reverted) for
//!   debugging, clearly labeled and separate from canonical value-flow.

use alloy_primitives::U256;

/// Result of executing a transaction for value-flow and analytics.
///
/// - **Success:** Tx succeeded; movements/transfers/flow reflect on-chain state. `gas_used` is
///   still set for analytics (e.g. fee display).
/// - **Reverted:** Tx reverted; no value movements. `gas_used` is set so we can show cost (gas
///   was consumed even though no value moved).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecutionOutcome {
    Success { gas_used: U256 },
    Reverted { gas_used: U256 },
}

impl ExecutionOutcome {
    pub fn gas_used(&self) -> U256 {
        match self {
            ExecutionOutcome::Success { gas_used } => *gas_used,
            ExecutionOutcome::Reverted { gas_used } => *gas_used,
        }
    }

    pub fn is_success(&self) -> bool {
        matches!(self, ExecutionOutcome::Success { .. })
    }
}
