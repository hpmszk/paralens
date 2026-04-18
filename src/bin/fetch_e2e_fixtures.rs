//! Fetch E2E test fixtures from HyperSync for 10 curated mainnet addresses.
//!
//! Each address is chosen to produce transactions covering specific semantic strategies.
//! Fetches a configurable number of recent transactions per address and writes them
//! as replay-compatible JSON fixtures.
//!
//! Usage:
//!   cargo run --bin fetch_e2e_fixtures
//!   cargo run --bin fetch_e2e_fixtures -- --per-address 5 --output tests/fixtures/e2e/txs.json
//!   cargo run --bin fetch_e2e_fixtures -- --from-block 19000000 --to-block 19100000
//!
//! Requires ENVIO_API_TOKEN. Optional: HYPERSYNC_URL.

use alloy_primitives::U256;
use hypersync_client::Client;
use paralens::engine::RawTransaction;
use paralens::ingest;
use paralens::query::wallet_enrichment_query;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const DEFAULT_PER_ADDRESS: usize = 5;
const DEFAULT_FROM_BLOCK: u64 = 19_000_000;
const DEFAULT_TO_BLOCK: u64 = 19_500_000;

/// Curated mainnet addresses and why they were chosen.
///
/// Address selection criteria:
///   - Each address produces transactions that exercise distinct SCORE v2 scorers
///   - Addresses are EOAs (not contracts) so they appear as tx.from (= initiator)
///   - Collectively they cover all 14 SemanticStrategy variants + edge cases
struct TestAddress {
    address: &'static str,
    label: &'static str,
    expected_strategies: &'static [&'static str],
}

const TEST_ADDRESSES: &[TestAddress] = &[
    // 1. Aave V3 flash loan arbitrage bot — produces FlashLoanArbitrage, FlashLoanLiquidation
    TestAddress {
        address: "0x56178a0d5F301bAf6CF3e1Cd53d9863437345Bf9",
        label: "flashloan_arb_bot",
        expected_strategies: &["FlashLoanArbitrage", "FlashLoanLiquidation"],
    },
    // 2. MEV searcher (Wintermute/Jito-style) — produces Arbitrage (own capital, multi-exchange cycles)
    TestAddress {
        address: "0x9799b475dEC92Bd99bbdd943013325C36157f383",
        label: "mev_arb_searcher",
        expected_strategies: &["Arbitrage"],
    },
    // 3. Aave V2/V3 liquidation bot — produces Liquidation (own capital + burn + exchange)
    TestAddress {
        address: "0xAe2Fc483527B8EF99EB5D9B44875F005ba1FaE13",
        label: "liquidation_bot",
        expected_strategies: &["Liquidation", "FlashLoanLiquidation"],
    },
    // 4. Active Uniswap V3 LP manager — produces LiquidityProvision, LiquidityRemoval
    TestAddress {
        address: "0x741AA7CFB2c7bF2A1E7D4dA2e3Df6a56cA4131F3",
        label: "lp_manager",
        expected_strategies: &["LiquidityProvision", "LiquidityRemoval"],
    },
    // 5. WETH deposit/withdraw power user — produces Wrap, Unwrap
    TestAddress {
        address: "0x2fEb1512183545f48f6b9C5b4EbfCaF49CfCa6F3",
        label: "weth_wrapper",
        expected_strategies: &["Wrap", "Unwrap"],
    },
    // 6. Aave borrower/repayer — produces Borrow, Repay (mint + no exchange)
    TestAddress {
        address: "0x030bA81f1c18d280636F32af80b9AAd02Cf0854e",
        label: "aave_borrower",
        expected_strategies: &["Borrow", "Repay"],
    },
    // 7. 1inch/Paraswap power user — produces SpotTrade (single-venue swaps)
    TestAddress {
        address: "0xDef171Fe48CF0115B1d80b88dc8eAB59176FEe57",
        label: "dex_aggregator_user",
        expected_strategies: &["SpotTrade"],
    },
    // 8. Flash loan leverage user (Aave/dYdX) — produces FlashLoanLeverage, LeverageLoop
    TestAddress {
        address: "0xA69babEF1cA67A37Ffaf7a485DfFF3382056e78C",
        label: "flash_leverage_user",
        expected_strategies: &["FlashLoanLeverage", "LeverageLoop"],
    },
    // 9. Binance hot wallet — produces OneSidedOutflow (large token transfers out, no exchange)
    TestAddress {
        address: "0x28C6c06298d514Db089934071355E5743bf21d60",
        label: "cex_hot_wallet",
        expected_strategies: &["OneSidedOutflow"],
    },
    // 10. Uniswap SwapRouter02 user (multi-hop) — produces SpotTrade with multi-exchange topology
    TestAddress {
        address: "0x3fC91A3afd70395Cd496C647d5a6CC9D4B2b7FAD",
        label: "multihop_swapper",
        expected_strategies: &["SpotTrade", "Arbitrage"],
    },
];

#[derive(Serialize)]
struct FixtureEntry {
    address_label: String,
    address: String,
    expected_strategies: Vec<String>,
    tx: ReplayTxOut,
}

#[derive(Serialize)]
struct ReplayTxOut {
    hash: String,
    block_number: u64,
    tx_index: u32,
    from: String,
    to: Option<String>,
    value: String,
    gas_used: String,
    effective_gas_price: String,
    base_fee: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    miner: Option<String>,
    status: u8,
    logs: Vec<ReplayLogOut>,
    traces: Vec<ReplayTraceOut>,
}

#[derive(Serialize)]
struct ReplayLogOut {
    address: String,
    topics: Vec<String>,
    data: String,
    log_index: u32,
}

#[derive(Serialize)]
struct ReplayTraceOut {
    from: String,
    to: Option<String>,
    value: String,
    trace_address: Vec<u32>,
    error: Option<String>,
    trace_type: Option<String>,
    call_type: Option<String>,
    created_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reward_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refund_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    balance: Option<String>,
}

fn to_hex_32(b: &[u8; 32]) -> String {
    format!("0x{}", hex::encode(b))
}

fn to_hex_20(b: &[u8; 20]) -> String {
    format!("0x{}", hex::encode(b))
}

fn u256_hex(u: &U256) -> String {
    if *u == U256::ZERO {
        return "0".to_string();
    }
    format!("0x{:x}", u)
}

fn raw_to_replay(raw: &RawTransaction) -> ReplayTxOut {
    ReplayTxOut {
        hash: to_hex_32(&raw.hash.0),
        block_number: raw.block_number,
        tx_index: raw.tx_index,
        from: to_hex_20(&raw.from.0),
        to: raw.to.as_ref().map(|a| to_hex_20(&a.0)),
        value: u256_hex(&raw.value),
        gas_used: u256_hex(&raw.gas_used),
        effective_gas_price: u256_hex(&raw.effective_gas_price),
        base_fee: raw.base_fee.as_ref().map(u256_hex),
        miner: raw.miner.as_ref().map(|a| to_hex_20(&a.0)),
        status: raw.status,
        logs: raw
            .logs
            .iter()
            .map(|l| ReplayLogOut {
                address: to_hex_20(&l.address.0),
                topics: l.topics.iter().map(|t| to_hex_32(t)).collect(),
                data: format!("0x{}", hex::encode(&l.data)),
                log_index: l.log_index,
            })
            .collect(),
        traces: raw
            .traces
            .iter()
            .map(|t| ReplayTraceOut {
                from: to_hex_20(&t.from.0),
                to: t.to.as_ref().map(|a| to_hex_20(&a.0)),
                value: u256_hex(&t.value),
                trace_address: t.trace_address.clone(),
                error: t.error.clone(),
                trace_type: t.trace_type.clone(),
                call_type: t.call_type.clone(),
                created_address: t.created_address.as_ref().map(|a| to_hex_20(&a.0)),
                author: t.author.as_ref().map(|a| to_hex_20(&a.0)),
                reward_type: t.reward_type.clone(),
                refund_address: t.refund_address.as_ref().map(|a| to_hex_20(&a.0)),
                balance: t.balance.as_ref().map(u256_hex),
            })
            .collect(),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    let mut args = std::env::args().skip(1);
    let mut per_address = DEFAULT_PER_ADDRESS;
    let mut output = PathBuf::from("tests/fixtures/e2e/txs.json");
    let mut from_block = DEFAULT_FROM_BLOCK;
    let mut to_block = DEFAULT_TO_BLOCK;

    while let Some(a) = args.next() {
        match a.as_str() {
            "--per-address" => {
                if let Some(n) = args.next().and_then(|s| s.parse().ok()) {
                    per_address = n;
                }
            }
            "--output" => {
                if let Some(p) = args.next() {
                    output = PathBuf::from(p);
                }
            }
            "--from-block" => {
                if let Some(n) = args.next().and_then(|s| s.parse().ok()) {
                    from_block = n;
                }
            }
            "--to-block" => {
                if let Some(n) = args.next().and_then(|s| s.parse().ok()) {
                    to_block = n;
                }
            }
            _ => {}
        }
    }

    eprintln!(
        "Fetching E2E fixtures: {} addresses x {} txs/addr, blocks [{}, {})",
        TEST_ADDRESSES.len(),
        per_address,
        from_block,
        to_block
    );

    let mut all_entries: Vec<FixtureEntry> = Vec::new();
    let mut strategy_coverage: HashMap<String, usize> = HashMap::new();

    for ta in TEST_ADDRESSES {
        eprintln!("\n--- {} ({})", ta.label, ta.address);

        let query =
            wallet_enrichment_query(vec![ta.address.to_string()], from_block, Some(to_block))?;

        let response = match client.get(&query).await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("  SKIP: fetch error: {}", e);
                continue;
            }
        };

        let hashes = ingest::transaction_hashes_from_response(&response);
        eprintln!("  found {} txs, taking up to {}", hashes.len(), per_address);

        let mut count = 0;
        for tx_hash in hashes.iter().take(per_address * 3) {
            if count >= per_address {
                break;
            }

            let bundle = match ingest::bundle_from_response(&response, tx_hash) {
                Some(b) => b,
                None => continue,
            };
            let raw = match ingest::raw_transaction_from_bundle(&bundle) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("  skip {}: boundary error: {}", tx_hash, e);
                    continue;
                }
            };

            if raw.status != 1 {
                continue;
            }

            let (_, _, _, transfers, _, _, semantic, _) =
                paralens::run_with_semantic(raw.clone(), None);
            if transfers.is_empty() {
                continue;
            }

            let strategy_name = semantic
                .semantic_strategy
                .map(|s| format!("{:?}", s))
                .unwrap_or_else(|| "None".to_string());

            eprintln!(
                "  [{}] {} -> {} (transfers={}, primitives={})",
                count + 1,
                tx_hash,
                strategy_name,
                transfers.len(),
                semantic.strategy_result.all_scores.len()
            );

            *strategy_coverage.entry(strategy_name).or_insert(0) += 1;

            all_entries.push(FixtureEntry {
                address_label: ta.label.to_string(),
                address: ta.address.to_string(),
                expected_strategies: ta
                    .expected_strategies
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
                tx: raw_to_replay(&raw),
            });
            count += 1;
        }

        if count == 0 {
            eprintln!("  WARNING: no valid transactions found for {}", ta.label);
        }
    }

    eprintln!("\n=== Strategy Coverage ===");
    let mut cov: Vec<_> = strategy_coverage.iter().collect();
    cov.sort_by(|a, b| b.1.cmp(a.1));
    for (strategy, count) in &cov {
        eprintln!("  {:<25} {}", strategy, count);
    }

    std::fs::create_dir_all(output.parent().unwrap_or(std::path::Path::new(".")))?;
    let f = std::fs::File::create(&output)?;
    serde_json::to_writer_pretty(f, &all_entries)?;
    eprintln!(
        "\nWrote {} fixture entries to {}",
        all_entries.len(),
        output.display()
    );

    Ok(())
}
