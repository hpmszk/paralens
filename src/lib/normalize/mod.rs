//! Normalization layer: raw events → chain-agnostic actions (Purpose §9).

mod schema;

pub use schema::{NORMALIZED_ACTIONS_TOPIC, NormalizedAction, NormalizedActionType};

use crate::kafka::RawErc20Event;

/// Map a raw ERC-20 event to a normalized action.
pub fn raw_erc20_to_normalized(raw: &RawErc20Event) -> NormalizedAction {
    NormalizedAction {
        action_id: raw.event_id.clone(),
        chain: raw.chain_name.to_lowercase().replace(' ', "_"),
        r#type: NormalizedActionType::Transfer,
        from: raw
            .from_address
            .clone()
            .unwrap_or_else(|| "0x0000000000000000000000000000000000000000".to_owned()),
        to: raw
            .to_address
            .clone()
            .unwrap_or_else(|| "0x0000000000000000000000000000000000000000".to_owned()),
        asset: "ERC20".to_owned(),
        asset_address: raw.token_address.clone(),
        value: raw.amount.clone(),
        tx_hash: raw.tx_hash.clone(),
        block_number: raw.block_number,
        timestamp: raw.timestamp,
        gas_used: None,
        contract: Some(raw.token_address.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kafka::RawErc20Event;

    #[test]
    fn test_raw_erc20_to_normalized() {
        let raw = RawErc20Event {
            event_id: "id-1".to_owned(),
            chain_id: 10,
            chain_name: "Optimism".to_owned(),
            tx_hash: "0xabc".to_owned(),
            block_number: 100,
            log_index: 0,
            from_address: Some("0xfrom".to_owned()),
            to_address: Some("0xto".to_owned()),
            amount: "1000000".to_owned(),
            timestamp: 1700000000,
            event_type: "transfer".to_owned(),
            token_address: "0xtoken".to_owned(),
        };
        let action = raw_erc20_to_normalized(&raw);
        assert_eq!(action.action_id, "id-1");
        assert_eq!(action.chain, "optimism");
        assert_eq!(action.r#type, NormalizedActionType::Transfer);
        assert_eq!(action.from, "0xfrom");
        assert_eq!(action.to, "0xto");
        assert_eq!(action.asset, "ERC20");
        assert_eq!(action.value, "1000000");
        assert_eq!(action.tx_hash, "0xabc");
        assert_eq!(action.block_number, 100);
    }
}
