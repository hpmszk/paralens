// Hand-mirrored from the Rust `ProtocolIntelReport` v2
// (paralens/crates/protocol/src/{report,markets,liquidations,enrich,vaults,usage,smart_money}.rs).
// Field names match serde output exactly; optional fields are omitted by the
// engine when absent — never defaulted to numbers.

export type RankedCount = { key: string; count: number; pct: number };

export type DailyActivity = { date: string; tx_count: number; top_intent: string };

export type ProtocolUsage = {
  total_txs: number;
  reverted_txs: number;
  unique_users: number;
  unique_actors: number;
  intents: RankedCount[];
  daily: DailyActivity[];
  top_tokens_in: RankedCount[];
  top_tokens_out: RankedCount[];
  net_usd_total?: number | null;
  priced_tx_pct: number;
};

export type MarketActionStat = { count: number; usd?: number };

export type MarketConcentration = {
  top1_withdraw_pct: number;
  top3_withdraw_pct: number;
  top5_withdraw_pct: number;
  top10_withdraw_pct: number;
  withdrawing_wallets: number;
};

export type WithdrawalVelocity = {
  last_day: number;
  trailing_mean: number;
  ratio: number;
  unit: "usd" | "actions";
};

export type MarketRollup = {
  market_id: string;
  label: string;
  label_confidence: "resolved" | "unresolved";
  actions_total: number;
  unique_users: number;
  actions: Record<string, MarketActionStat>;
  net_flow_usd?: number;
  usd_attributed_pct: number;
  concentration: MarketConcentration;
  withdrawal_velocity?: WithdrawalVelocity;
  trend: "growing" | "stable" | "cooling";
  top_movers: string[];
};

export type AllocationChange = {
  market_id: string;
  supplies: number;
  withdraws: number;
  delta_usd?: number;
  direction: "into" | "out_of" | "churn";
};

export type VaultRollup = {
  vault: string;
  name: string;
  actions_total: number;
  net_flow_usd?: number;
  allocation_changes: AllocationChange[];
  drivers: string[];
};

export type LiquidatorStat = {
  wallet: string;
  liquidations: number;
  markets: string[];
  seized_usd?: number;
  failed_attempts: number;
  revert_rate: number;
};

export type LiquidationForensics = {
  total: number;
  batch_embedded: number;
  failed_attempts: number;
  seized_usd_total?: number;
  by_liquidator: LiquidatorStat[];
  by_market: [string, number][];
  failed_cluster: boolean;
};

export type Cohort =
  | "liquidator_bot"
  | "revert_prone"
  | "curator_allocator"
  | "batch_integrator"
  | "whale_supplier"
  | "serial_borrower"
  | "one_shot"
  | "regular";

export type EnrichedUser = {
  wallet: string;
  cohort: Cohort;
  cohort_evidence: string[];
  tx_count: number;
  first_block: number;
  last_block: number;
  markets: string[];
  flow_usd?: number;
  realized_pnl_usd?: number;
  archetype?: string;
  archetype_confidence_pct?: number;
  unrealized_usd?: string;
  reconcile_status: "verified" | "drift" | "unverified";
  drifted_assets?: number;
  top_action: string;
};

export type UsersSection = {
  unique: number;
  cohorts: Record<string, number>;
  concentration_top1_pct: number;
  concentration_top10_pct: number;
  concentration_top25_pct: number;
  top_wallets: EnrichedUser[];
};

export type RiskSummary = {
  revert_rate: number;
  top_withdraw_velocity_ratio?: number;
  exit_pressure_markets: string[];
  failed_liquidation_cluster: boolean;
};

export type DataQuality = {
  priced_tx_pct: number;
  usd_attributed_action_pct: number;
  unresolved_markets: number;
  reconciled_wallets: number;
  caveats: string[];
};

export type SmartMoneyEntry = {
  wallet: string;
  tx_count: number;
  realized_pnl_usd?: number | null;
  net_usd?: number | null;
  first_block: number;
  last_block: number;
  top_intent: string;
  tags: string[];
};

export type ProtocolMeta = {
  id: string;
  name: string;
  chain_id: number;
  contract_count: number;
};

export type Deviation = {
  kind:
    | "withdrawal_velocity"
    | "concentration_jump"
    | "failed_liquidations"
    | "new_whale"
    | "curator_rotation"
    | string;
  subject: string;
  z?: number;
  observed: number;
  baseline_mean?: number;
  severity: "high" | "medium";
  message: string;
};

// ── Per-wallet behavioral profile (hand-mirrored from Rust `WalletProfile`
// in crates/protocol/src/profile.rs; served by /protocol/morpho/wallet/:addr) ──

export type DailyWalletActivity = { date: string; tx_count: number; flow_usd: number };

export type MarketStint = {
  market_id: string;
  label: string;
  first_date: string;
  last_date: string;
  supplies: number;
  withdraws: number;
  borrows: number;
  repays: number;
  liquidations: number;
  net_usd?: number;
};

export type ArchetypeCall = {
  archetype: string;
  /** 0–90 — the protocol-scoped view is never certain. */
  confidence_pct: number;
  evidence: string[];
};

export type WalletReconcileSummary = {
  status: "verified" | "drift" | string;
  drifted_assets: number;
  note: string;
};

export type WalletProfile = {
  wallet: string;
  cohort: Cohort;
  cohort_evidence: string[];
  archetype?: ArchetypeCall;
  tx_count: number;
  reverted_count: number;
  first_block: number;
  last_block: number;
  first_date: string;
  last_date: string;
  active_days: number;
  median_blocks_between_txs?: number;
  one_tx_per_block_pct: number;
  daily_activity: DailyWalletActivity[];
  episodes: number;
  top_episode_summary?: string;
  markets_touched: number;
  market_rotation: MarketStint[];
  intent_mix: RankedCount[];
  top_sequences: [string, number][];
  behavioral_tags: RankedCount[];
  batch_pct: number;
  on_behalf_distinct: number;
  flow_usd?: number;
  net_usd?: number;
  realized_pnl_usd?: number;
  top_counterparties: RankedCount[];
  reconcile?: WalletReconcileSummary;
  caveats: string[];
  /** Set by the frontend proxy when serving a degraded sample fallback. */
  _sample?: boolean;
};

export type Finding = {
  kind:
    | "flow_concentration"
    | "exit_dependence"
    | "failed_liquidations"
    | "withdrawal_velocity"
    | "exit_pressure"
    | "deviation"
    | string;
  severity: "high" | "medium" | "info";
  headline: string;
  /** Market id or wallet the statement is about, when it has one. */
  subject?: string;
  /** The numbers this rests on, including the priced-coverage caveat. */
  basis: string;
};

export type ProtocolIntelReport = {
  protocol: ProtocolMeta;
  observed_txs: number;
  markets: MarketRollup[];
  vaults: VaultRollup[];
  liquidations: LiquidationForensics;
  risk: RiskSummary;
  users: UsersSection;
  smart_money: SmartMoneyEntry[];
  deviations: Deviation[];
  /** Decision-language headlines, severity-ranked (schema ≥ findings-v1). */
  findings?: Finding[];
  usage: ProtocolUsage;
  data_quality: DataQuality;
  /** Set by the frontend proxy when serving the bundled sample. */
  _sample?: boolean;
};
