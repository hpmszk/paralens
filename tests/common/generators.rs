//! Random transaction pattern generator for combinatorial and chaos testing.
//! Produces Vec<Transfer> that mix Mint, Burn, Exchange, RoundTrip, and nested flows.

use alloy_primitives::Address;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use rand::SeedableRng;

use paralens::engine::{movement_id_synthetic, AssetId, MovementSource, Transfer};

fn addr(id: u8) -> Address {
    let mut b = [0u8; 20];
    b[19] = id;
    Address::from(b)
}

/// Generate random transfers that combine multiple primitive patterns in one "transaction".
/// Uses fixed address/token pool so flows are consistent. Seed controls randomness.
pub fn generate_random_tx_pattern(
    seed: u64,
    tx_hash: [u8; 32],
    max_transfers: usize,
) -> Vec<Transfer> {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut transfers = Vec::with_capacity(max_transfers.min(256));
    let mut ix = 0u32;

    let zero = Address::ZERO;
    let users = [addr(1), addr(2), addr(3)];
    let contracts = [addr(10), addr(11), addr(12)];
    let tokens = [addr(0xa0), addr(0xb0), addr(0xc0)];

    let n_mint = rng.gen_range(0..=2);
    let n_burn = rng.gen_range(0..=2);
    let n_exchange = rng.gen_range(0..=2);
    let n_roundtrip = rng.gen_range(0..=2);
    let n_outflow = rng.gen_range(0..=2);

    for _ in 0..n_mint {
        let to = *users.choose(&mut rng).unwrap();
        let token = *tokens.choose(&mut rng).unwrap();
        let amount = rng.gen_range(1..=1000u64);
        transfers.push(Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, ix),
            from: zero,
            to,
            asset: AssetId::Erc20(token),
            amount: alloy_primitives::U256::from(amount),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        });
        ix += 1;
    }

    for _ in 0..n_burn {
        let from = *users.choose(&mut rng).unwrap();
        let token = *tokens.choose(&mut rng).unwrap();
        let amount = rng.gen_range(1..=500u64);
        transfers.push(Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, ix),
            from,
            to: zero,
            asset: AssetId::Erc20(token),
            amount: alloy_primitives::U256::from(amount),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        });
        ix += 1;
    }

    for _ in 0..n_exchange {
        let user = *users.choose(&mut rng).unwrap();
        let pool = *contracts.choose(&mut rng).unwrap();
        let (ta, tb) = (tokens[0], tokens[1]);
        let amt_a = rng.gen_range(1..=200u64);
        let amt_b = rng.gen_range(1..=400u64);
        transfers.push(Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, ix),
            from: user,
            to: pool,
            asset: AssetId::Erc20(ta),
            amount: alloy_primitives::U256::from(amt_a),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        });
        ix += 1;
        transfers.push(Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, ix),
            from: pool,
            to: user,
            asset: AssetId::Erc20(tb),
            amount: alloy_primitives::U256::from(amt_b),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        });
        ix += 1;
    }

    for _ in 0..n_roundtrip {
        let user = *users.choose(&mut rng).unwrap();
        let pool = *contracts.choose(&mut rng).unwrap();
        let token = *tokens.choose(&mut rng).unwrap();
        let amount = rng.gen_range(1..=1000u64);
        transfers.push(Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, ix),
            from: pool,
            to: user,
            asset: AssetId::Erc20(token),
            amount: alloy_primitives::U256::from(amount),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        });
        ix += 1;
        transfers.push(Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, ix),
            from: user,
            to: pool,
            asset: AssetId::Erc20(token),
            amount: alloy_primitives::U256::from(amount),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        });
        ix += 1;
    }

    for _ in 0..n_outflow {
        let from = *users.choose(&mut rng).unwrap();
        let to = *contracts.choose(&mut rng).unwrap();
        let token = *tokens.choose(&mut rng).unwrap();
        let amount = rng.gen_range(1..=300u64);
        transfers.push(Transfer {
            transfer_id: movement_id_synthetic(&tx_hash, ix),
            from,
            to,
            asset: AssetId::Erc20(token),
            amount: alloy_primitives::U256::from(amount),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        });
        ix += 1;
    }

    if transfers.len() > max_transfers {
        transfers.truncate(max_transfers);
    }
    transfers
}

/// Generate a single random transfer (for chaos/fuzz). Addresses and assets from small id space.
pub fn random_transfer(rng: &mut StdRng, tx_hash: [u8; 32], ix: u32) -> Transfer {
    let from = addr(rng.gen_range(0..=20));
    let to = addr(rng.gen_range(0..=20));
    let token = addr(rng.gen_range(0xa0..=0xaf));
    let amount = rng.gen_range(0..=10000u64);
    Transfer {
        transfer_id: movement_id_synthetic(&tx_hash, ix),
        from,
        to,
        asset: AssetId::Erc20(token),
        amount: alloy_primitives::U256::from(amount),
        execution_index: ix,
        call_depth: 0,
        log_index: None,
        trace_raw_index: None,
        movement_source: MovementSource::Trace,
        host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
    }
}
