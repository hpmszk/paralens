use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::process;

use alloy_primitives::{Address, B256};
use anyhow::{anyhow, bail, Context, Result};
use hex;
use paralens::enrichment::{enrich, ChainSpecTag, EnrichedTransfer};
use paralens::profile::cosmetic_tag_reader;
use paralens::reconstruction::attribution::{AttributedTransaction, CallType, DataQuality};
use paralens::reconstruction::{AssetId, ChainId, ChainnodesProvider, ReconstructionOutput};
use paralens::value_flow::{
    build_tvfg, classify_l3_transaction, tx_context_from_attribution, ChainSpec,
    ClassificationStatus, L3ClassificationReport, Role, TransactionValueFlow, UnknownReason,
};
use paralens::{process_transaction_full, ExecutionOutcome};

#[tokio::main]
async fn main() {
    if let Err(err) = run_cli().await {
        eprintln!("error: {err:#}");
        eprintln!();
        process::exit(1);
    }
}

async fn run_cli() -> Result<()> {
    dotenvy::dotenv().ok();

    let args = Args::parse(env::args().skip(1))?;
    let provider = ChainnodesProvider::from_env(args.chain_id)
        .context("failed to initialize Chainnodes provider")?;
    let output = run_current_engine(&provider, args.tx_hash, args.chain_id).await?;
    output.print();
    Ok(())
}

async fn run_current_engine(
    provider: &ChainnodesProvider,
    tx_hash: B256,
    chain_id: ChainId,
) -> Result<EngineRunOutput> {
    let (reconstruction, attribution) = process_transaction_full(provider, tx_hash)
        .await
        .map_err(|err| {
            let message = format!("{err:#}");
            if message.contains("empty trace response") {
                anyhow!(
                    "trace provider returned an empty trace response for {tx_hash:#x}; if this is an ERC-4337 UserOperation hash, pass the containing bundle transaction hash instead (UserOperation hash resolution requires an indexer)"
                )
            } else {
                anyhow!(err)
            }
        })?;
    let enriched_transfers = enrich(&reconstruction.transfers, &attribution, None)?;
    let tx_ctx = tx_context_from_attribution(&attribution, chain_id.as_u64());
    let chain_spec = ChainSpec::default();
    let tvfg = build_tvfg(&enriched_transfers, &tx_ctx, &chain_spec).with_context(|| {
        "L3 TVFG build failed (invariant violation, AA context, or malformed enrichment)"
    })?;
    let l3_classification = classify_l3_transaction(&attribution, &enriched_transfers, &tvfg);
    Ok(EngineRunOutput {
        tx_hash,
        chain_id,
        reconstruction,
        attribution,
        enriched_transfers,
        tvfg,
        l3_classification,
    })
}

struct EngineRunOutput {
    tx_hash: B256,
    chain_id: ChainId,
    reconstruction: ReconstructionOutput,
    attribution: AttributedTransaction,
    enriched_transfers: Vec<EnrichedTransfer>,
    tvfg: TransactionValueFlow,
    l3_classification: L3ClassificationReport,
}

impl EngineRunOutput {
    fn print(&self) {
        const WIDTH: usize = 78;

        println!("{}", "═".repeat(WIDTH));
        println!(" PARALENS — transaction report");
        println!("{}", "═".repeat(WIDTH));
        println!();
        println!("  Transaction  {:#x}", self.tx_hash);
        println!(
            "  Chain        {} (chain_id={})",
            chain_label(self.chain_id),
            self.chain_id.as_u64()
        );
        println!("  Trace source {:?}", self.attribution.provider_id);
        println!(
            "  Data quality {}",
            format_data_quality(self.attribution.data_quality)
        );
        println!();

        println!("{}", "─".repeat(WIDTH));
        println!(" L3 Classification gates");
        println!("{}", "─".repeat(WIDTH));
        let report = &self.l3_classification;
        let attr = &report.attribution;
        println!("  status              {}", format_status(report.status));
        println!("  tx_signer           {}", short_addr(attr.tx_signer));
        println!(
            "  economic_initiator  {}  ({:?})",
            attr.economic_initiator
                .map(short_addr)
                .unwrap_or_else(|| "unknown".to_string()),
            attr.confidence
        );
        println!(
            "  operator            {}",
            attr.operator
                .map(short_addr)
                .unwrap_or_else(|| "none".to_string())
        );
        println!(
            "  gas_payer           {}",
            attr.gas_payer
                .map(short_addr)
                .unwrap_or_else(|| "unknown".to_string())
        );
        if !attr.user_operations.is_empty() {
            println!("  user_operations     {}", attr.user_operations.len());
            for op in &attr.user_operations {
                println!(
                    "    log={} sender={} paymaster={} user_op_hash={:#x}",
                    op.log_index,
                    short_addr(op.sender),
                    op.paymaster
                        .map(short_addr)
                        .unwrap_or_else(|| "none".to_string()),
                    op.user_op_hash
                );
            }
        }
        if !report.intents.is_empty() {
            println!("  intents");
            for intent in &report.intents {
                println!(
                    "    {:?} status={} confidence={:?} evidence={} unknown=[{}]",
                    intent.kind,
                    format_status(intent.status),
                    intent.confidence,
                    intent.evidence_refs.len(),
                    format_unknown_reasons(&intent.unknown_reasons)
                );
            }
        }
        println!(
            "  unknown_reasons     [{}]",
            format_unknown_reasons(&report.unknown_reasons)
        );
        println!();

        println!("{}", "─".repeat(WIDTH));
        println!(" Execution");
        println!("{}", "─".repeat(WIDTH));
        match &self.reconstruction.outcome {
            ExecutionOutcome::Success { gas_used } => {
                println!("  Status       success");
                println!("  Gas used     {gas_used}");
            }
            ExecutionOutcome::Reverted { gas_used } => {
                println!("  Status       reverted (no movements / transfers on chain)");
                println!("  Gas used     {gas_used}");
            }
        }
        let g = &self.reconstruction.gas;
        println!("  Gas accounting");
        println!(
            "    gas_used × priority_fee_per_gas → proposer_reward  {}",
            g.proposer_reward
        );
        println!(
            "    gas_used × base_fee (if any)    → burned_base_fee {}",
            g.burned_base_fee
        );
        println!("    total_cost (payer)                {}", g.total_cost());
        if let Some(bf) = g.base_fee {
            println!("    base_fee_per_gas                  {bf}");
        }
        println!(
            "    priority_fee_per_gas              {}",
            g.priority_fee_per_gas
        );
        println!();

        println!("{}", "─".repeat(WIDTH));
        println!(
            " Attribution ({} frames, {} receipt logs, {} native/value legs)",
            self.attribution.frames.len(),
            self.attribution.attributed_logs.len(),
            self.attribution.attributed_transfers.len()
        );
        println!("{}", "─".repeat(WIDTH));
        if self.attribution.frames.is_empty() {
            println!("  (no frames)");
        } else {
            println!(
                "  {:>4} {:>5} {:<12} {:>6} {:>14} {:>14} {:>24} {:>10}",
                "idx", "depth", "call", "child", "from", "to", "value", "gas_used",
            );
            for frame in &self.attribution.frames {
                let to_s = frame.to.map(short_addr).unwrap_or_else(|| "—".to_string());
                let err = frame
                    .error
                    .as_ref()
                    .map(|e| format!(" | error={e}"))
                    .unwrap_or_default();
                println!(
                    "  {:>4} {:>5} {:<12} {:>6} {:>14} {:>14} {:>24} {:>10}{}",
                    frame.frame_index,
                    frame.depth,
                    format_call_type(frame.call_type),
                    frame.child_ordinal,
                    short_addr(frame.from),
                    to_s,
                    frame.value,
                    frame.gas_used,
                    err,
                );
            }
        }
        if !self.attribution.attributed_transfers.is_empty() {
            println!();
            println!("  Native / call-value legs (attributed):");
            for t in &self.attribution.attributed_transfers {
                println!(
                    "    frame={}  {} → {}  amount={}  {:?}",
                    t.frame_index,
                    short_addr(t.from),
                    short_addr(t.to),
                    t.value,
                    t.kind
                );
            }
        }
        println!();

        let log_preview_cap = 12usize;
        if !self.attribution.attributed_logs.is_empty() {
            println!("{}", "─".repeat(WIDTH));
            println!(
                " Receipt logs (showing first {} of {})",
                log_preview_cap.min(self.attribution.attributed_logs.len()),
                self.attribution.attributed_logs.len()
            );
            println!("{}", "─".repeat(WIDTH));
            for log in self
                .attribution
                .attributed_logs
                .iter()
                .take(log_preview_cap)
            {
                let t0 = log
                    .topics
                    .first()
                    .map(|t| format!("{t:#x}"))
                    .unwrap_or_else(|| "—".to_string());
                println!(
                    "  log_index={}  frame={}  contract={}  topic0={}",
                    log.log_index,
                    log.frame_index,
                    short_addr(log.address),
                    t0
                );
            }
            if self.attribution.attributed_logs.len() > log_preview_cap {
                println!(
                    "  … {} more logs",
                    self.attribution.attributed_logs.len() - log_preview_cap
                );
            }
            println!();
        }

        println!("{}", "─".repeat(WIDTH));
        println!(
            " Movements (canonical L1 ledger, n={})",
            self.reconstruction.movements.len()
        );
        println!("{}", "─".repeat(WIDTH));
        if self.reconstruction.movements.is_empty() {
            println!("  (none — expected for reverted txs or no value motion)");
        } else {
            let cap = 80usize;
            for m in self.reconstruction.movements.iter().take(cap) {
                println!(
                    "  id={}  ex={}  frame={:?}  {} → {}  {}  amount={}  {:?} / {:?}",
                    m.movement_id,
                    m.execution_index,
                    m.frame_index,
                    short_addr(m.from),
                    short_addr(m.to),
                    format_asset(m.asset),
                    m.amount,
                    m.movement_source,
                    m.origin
                );
            }
            if self.reconstruction.movements.len() > cap {
                println!(
                    "  … {} more movements",
                    self.reconstruction.movements.len() - cap
                );
            }
        }
        println!();

        println!("{}", "─".repeat(WIDTH));
        println!(
            " Transfers + L2 enrichment (n_transfers={}, n_enriched={})",
            self.reconstruction.transfers.len(),
            self.enriched_transfers.len()
        );
        println!("{}", "─".repeat(WIDTH));
        if self.reconstruction.transfers.is_empty() {
            println!("  (none)");
        } else {
            let tag_reader = cosmetic_tag_reader();
            for (transfer, enriched) in self
                .reconstruction
                .transfers
                .iter()
                .zip(self.enriched_transfers.iter())
            {
                let cosmetic = enriched.hints.for_cosmetic_tags(tag_reader);
                let hints = if cosmetic.is_empty() {
                    "—".to_string()
                } else {
                    cosmetic
                        .iter()
                        .map(|h| format!("{:?}@{:.2}", h.kind, h.confidence))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let sighash = enriched
                    .sighash
                    .map(|b| format!("0x{}", hex::encode(b)))
                    .unwrap_or_else(|| "—".to_string());
                let topic0 = enriched
                    .event_signature
                    .map(|s| format!("{s:#x}"))
                    .unwrap_or_else(|| "—".to_string());
                let tags = if enriched.chain_spec_tags.is_empty() {
                    "—".to_string()
                } else {
                    enriched
                        .chain_spec_tags
                        .iter()
                        .map(|t| format_chain_spec_tag(*t))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                println!(
                    "  transfer_id={}  ex_idx={}  frame={:?}  log_idx={:?}",
                    transfer.transfer_id,
                    transfer.execution_index,
                    transfer.frame_index,
                    transfer.log_index
                );
                println!(
                    "    movement_source={:?}  origin_uncertain={}  host_trace_depth={}",
                    transfer.movement_source, transfer.origin_uncertain, transfer.host_trace_depth
                );
                println!(
                    "    ledger  {} → {}  {}  {}",
                    short_addr(transfer.from),
                    short_addr(transfer.to),
                    format_asset(transfer.asset),
                    transfer.amount
                );
                println!(
                    "    L2      call_type={:?}  caller={}  storage_owner (proxy/delegate seat)={}",
                    enriched.call_type,
                    short_addr(enriched.caller),
                    short_addr(enriched.storage_owner)
                );
                println!(
                    "    raw_endpoints  {} → {}",
                    short_addr(enriched.raw_from),
                    short_addr(enriched.raw_to)
                );
                println!(
                    "    sighash={}  event_topic0={}  chain_spec_tags=[{}]",
                    sighash, topic0, tags
                );
                println!(
                    "    transfer_ref={}  cosmetic_hints: {}",
                    enriched.transfer_ref.0, hints
                );
                println!();
            }
        }

        println!("{}", "─".repeat(WIDTH));
        println!(" L3 TVFG (transaction value flow graph)");
        println!("{}", "─".repeat(WIDTH));
        println!("  builder_version    {}", self.tvfg.builder_version);
        println!(
            "  graph              {} nodes, {} edges",
            self.tvfg.nodes.len(),
            self.tvfg.edges.len()
        );
        let actor_addr = self.tvfg.nodes[&self.tvfg.actor].canonical_address;
        println!(
            "  actor (graph seat) node {} @ {}",
            self.tvfg.actor,
            short_addr(actor_addr)
        );
        println!(
            "  gas_payer          node {} @ {}",
            self.tvfg.gas_payer,
            short_addr(self.tvfg.nodes[&self.tvfg.gas_payer].canonical_address)
        );
        match self.tvfg.operator {
            Some(op) => println!(
                "  operator (4337)    node {} @ {}",
                op,
                short_addr(self.tvfg.nodes[&op].canonical_address)
            ),
            None => println!("  operator (4337)    none"),
        }
        if !self.tvfg.total_minted.is_empty() || !self.tvfg.total_burned.is_empty() {
            println!("  total_minted (logical)   {:?}", self.tvfg.total_minted);
            println!("  total_burned (logical)   {:?}", self.tvfg.total_burned);
        }

        println!();
        println!("  Nodes (id → address, roles, net Δ lanes):");
        for (&nid, node) in &self.tvfg.nodes {
            let roles = format_roles(&node.roles);
            let delta_summary = summarize_delta(&node.delta);
            println!(
                "    {:>5}  {}  roles=[{}]  {}",
                nid,
                short_addr(node.canonical_address),
                roles,
                delta_summary
            );
        }

        if !self.tvfg.identity_annotations.is_empty() {
            println!();
            println!("  Identity annotations (wrapped native, etc.):");
            for ann in &self.tvfg.identity_annotations {
                println!(
                    "    wrapper_node={}  kind={:?}  gross_amount={}  native_lane={:#x}..  wrapped_lane={:#x}..",
                    ann.wrapper_node,
                    ann.kind,
                    ann.gross_amount,
                    ann.native_lane,
                    ann.wrapped_lane
                );
            }
        }

        let mut role_hist: BTreeMap<&'static str, usize> = BTreeMap::new();
        for (role, label) in [
            (Role::Actor, "Actor"),
            (Role::Counterparty, "Counterparty"),
            (Role::Source, "Source"),
            (Role::Sink, "Sink"),
            (Role::Conduit, "Conduit"),
            (Role::Identity, "Identity"),
        ] {
            let c = self
                .tvfg
                .nodes
                .values()
                .filter(|n| n.roles.contains(&role))
                .count();
            if c > 0 {
                role_hist.insert(label, c);
            }
        }
        println!();
        println!("  Role histogram: {}", format_role_hist(&role_hist));

        let edge_cap = 40usize;
        println!();
        println!("  Edges (ledger spine, first {edge_cap}):");
        for edge in self.tvfg.edges.iter().take(edge_cap) {
            let from_a = self.tvfg.nodes[&edge.from].canonical_address;
            let to_a = self.tvfg.nodes[&edge.to].canonical_address;
            let tags = if edge.chain_spec_tags.is_empty() {
                "—".to_string()
            } else {
                edge.chain_spec_tags
                    .iter()
                    .map(|t| format_chain_spec_tag(*t))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            println!(
                "    fi={}  ref={}  {} → {}  asset={:#x}..  amt={}  mint={} burn={}  kind={:?}/{:?}  tags=[{}]  storage_host={}",
                edge.frame_index,
                edge.transfer_ref.0,
                short_addr(from_a),
                short_addr(to_a),
                edge.asset,
                edge.amount,
                edge.mint,
                edge.burn,
                edge.asset_kind,
                edge.edge_kind,
                tags,
                short_addr(edge.evm_storage_host)
            );
        }
        if self.tvfg.edges.len() > edge_cap {
            println!("    … {} more edges", self.tvfg.edges.len() - edge_cap);
        }

        let spine_ok = self.tvfg.edges.len() == self.enriched_transfers.len();
        println!();
        println!(
            "  Check I-T2 (TVFG edge count vs enrichment): {}  (edges={}  enriched={})",
            if spine_ok { "OK" } else { "FAIL" },
            self.tvfg.edges.len(),
            self.enriched_transfers.len()
        );
        println!();
        println!("{}", "═".repeat(WIDTH));
    }
}

fn summarize_delta(delta: &std::collections::BTreeMap<B256, alloy_primitives::I256>) -> String {
    if delta.is_empty() {
        return "Δ=∅".to_string();
    }
    let mut s = String::from("Δ=");
    for (i, (lane, v)) in delta.iter().filter(|(_, v)| !v.is_zero()).enumerate() {
        if i > 0 {
            s.push_str("; ");
        }
        let _ = write!(s, "{:#x}..={}", lane, v);
    }
    if s == "Δ=" {
        "Δ=(all zero)".to_string()
    } else {
        s
    }
}

fn format_roles(roles: &std::collections::BTreeSet<Role>) -> String {
    roles
        .iter()
        .map(|r| format!("{r:?}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn format_chain_spec_tag(t: ChainSpecTag) -> &'static str {
    match t {
        ChainSpecTag::WrappedNativeDeposit => "WrappedNativeDeposit",
        ChainSpecTag::WrappedNativeWithdraw => "WrappedNativeWithdraw",
        ChainSpecTag::EntryPointHandleOps => "EntryPointHandleOps",
        ChainSpecTag::MulticallAggregate => "MulticallAggregate",
        ChainSpecTag::Permit2SignatureTransfer => "Permit2SignatureTransfer",
    }
}

fn format_data_quality(q: DataQuality) -> &'static str {
    match q {
        DataQuality::Canonical => "canonical",
        DataQuality::Degraded => "degraded",
        DataQuality::ValidationRequired => "validation_required",
        DataQuality::Unavailable => "unavailable",
    }
}

fn chain_label(id: ChainId) -> &'static str {
    match id {
        ChainId::Ethereum => "ethereum",
        ChainId::Base => "base",
        ChainId::Arbitrum => "arbitrum",
        ChainId::Optimism => "optimism",
        ChainId::Polygon => "polygon",
        ChainId::Other(_) => "other",
    }
}

fn short_addr(address: Address) -> String {
    let full = format!("{address:#x}");
    if full.len() <= 14 {
        return full;
    }
    format!("{}..{}", &full[..8], &full[full.len() - 6..])
}

fn format_call_type(call_type: CallType) -> &'static str {
    match call_type {
        CallType::Call => "CALL",
        CallType::StaticCall => "STATICCALL",
        CallType::DelegateCall => "DELEGATECALL",
        CallType::CallCode => "CALLCODE",
        CallType::Create => "CREATE",
        CallType::Create2 => "CREATE2",
        CallType::SelfDestruct => "SELFDESTRUCT",
        CallType::TopLevel => "TOPLEVEL",
    }
}

fn format_asset(asset: AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(addr) => format!("ERC20({})", short_addr(addr)),
        AssetId::Nft(addr, token_id) => format!("NFT({}, {})", short_addr(addr), token_id),
        AssetId::Erc1155(addr, token_id) => format!("ERC1155({}, {})", short_addr(addr), token_id),
    }
}

#[derive(Debug)]
struct Args {
    tx_hash: B256,
    chain_id: ChainId,
}

impl Args {
    fn parse<I>(mut args: I) -> Result<Self>
    where
        I: Iterator<Item = String>,
    {
        let mut tx_hash = None;
        let mut chain_id = ChainId::Ethereum;

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--chain" => {
                    let value = args
                        .next()
                        .context("--chain requires a value, e.g. --chain ethereum or --chain 1")?;
                    chain_id = parse_chain_id(&value)?;
                }
                _ if arg.starts_with("--chain=") => {
                    let value = arg
                        .split_once('=')
                        .map(|(_, value)| value)
                        .unwrap_or_default();
                    chain_id = parse_chain_id(value)?;
                }
                _ if arg.starts_with('-') => bail!("unknown flag `{arg}`"),
                _ => {
                    if tx_hash
                        .replace(arg.parse().context("invalid transaction hash")?)
                        .is_some()
                    {
                        bail!("only one transaction hash may be provided");
                    }
                }
            }
        }

        let tx_hash = tx_hash.context("missing transaction hash")?;
        Ok(Self { tx_hash, chain_id })
    }
}

fn format_role_hist(hist: &BTreeMap<&'static str, usize>) -> String {
    hist.iter()
        .map(|(role, count)| format!("{role}={count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_status(status: ClassificationStatus) -> &'static str {
    match status {
        ClassificationStatus::Complete => "complete",
        ClassificationStatus::Partial => "partial",
        ClassificationStatus::Unknown => "unknown",
        ClassificationStatus::Unsupported => "unsupported",
    }
}

fn format_unknown_reasons(reasons: &[UnknownReason]) -> String {
    if reasons.is_empty() {
        return "—".to_string();
    }
    reasons
        .iter()
        .map(|reason| match reason {
            UnknownReason::NoSpecificIntentEvidence => "no_specific_intent_evidence",
            UnknownReason::EconomicInitiatorUnproven => "economic_initiator_unproven",
            UnknownReason::MultipleUserOperationsUnsupported => {
                "multiple_user_operations_unsupported"
            }
            UnknownReason::AccountAbstractionContextMissing => "aa_context_missing",
            UnknownReason::EventOnlyLedgerNoStateDiff => "event_only_ledger_no_state_diff",
            UnknownReason::ProtocolClassifierMissing => "protocol_classifier_missing",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_chain_id(value: &str) -> Result<ChainId> {
    let normalized = value.trim().to_ascii_lowercase();
    Ok(match normalized.as_str() {
        "ethereum" | "mainnet" | "eth" | "1" => ChainId::Ethereum,
        "base" | "8453" => ChainId::Base,
        "arbitrum" | "arb" | "42161" => ChainId::Arbitrum,
        "optimism" | "op" | "10" => ChainId::Optimism,
        "polygon" | "matic" | "137" => ChainId::Polygon,
        other => ChainId::Other(
            other
                .parse()
                .with_context(|| format!("unsupported chain id `{value}`"))?,
        ),
    })
}
