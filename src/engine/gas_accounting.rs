//! Gas as metadata only — not part of Layer 3 flow or primitives.
//!
//! Gas ≠ transfer, gas ≠ primitive. Extracted from tx/block metadata.
//! Base fee is burned; priority fee is paid to block builder (proposer reward).

use alloy_primitives::U256;

/// Gas accounting: extracted from tx metadata only. Not part of value-flow or L4 primitives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GasAccounting {
    pub gas_used: U256,
    /// Block base fee (EIP-1559). When absent, burned_base_fee is zero.
    pub base_fee: Option<U256>,
    /// Priority fee per gas (effective_gas_price - base_fee when base_fee is set).
    pub priority_fee_per_gas: U256,
    /// Total paid to block builder (proposer reward): gas_used * priority_fee_per_gas.
    pub proposer_reward: U256,
    /// Base fee burned: gas_used * base_fee when base_fee is set, else 0.
    pub burned_base_fee: U256,
}

impl GasAccounting {
    /// Build from raw tx. When `base_fee` is None (block not provided), burned_base_fee = 0
    /// and priority_fee_per_gas = effective_gas_price (entire fee treated as priority).
    pub fn from_tx(gas_used: U256, effective_gas_price: U256, base_fee: Option<U256>) -> Self {
        let (burned_base_fee, priority_fee_per_gas) = match base_fee {
            Some(bf) if bf <= effective_gas_price => {
                let burned = gas_used.saturating_mul(bf);
                let priority = effective_gas_price.saturating_sub(bf);
                (burned, priority)
            }
            _ => (U256::ZERO, effective_gas_price),
        };
        let proposer_reward = gas_used.saturating_mul(priority_fee_per_gas);
        Self {
            gas_used,
            base_fee,
            priority_fee_per_gas,
            proposer_reward,
            burned_base_fee,
        }
    }

    /// Total cost to the gas payer: proposer reward + burned base fee.
    /// Use this to adjust PnL: initiator net in NativeEth minus total_cost() for true after-gas profit.
    pub fn total_cost(&self) -> U256 {
        self.proposer_reward.saturating_add(self.burned_base_fee)
    }
}
