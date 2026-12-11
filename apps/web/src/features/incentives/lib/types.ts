/**
 * Hand-mirrored from `crates/incentives/src/report/artifact.rs`, and — for the
 * program types at the end — from `crates/incentives/src/economics/rollup.rs`,
 * `crates/incentives/src/program.rs` and `apps/incentives-api/src/lib.rs`.
 *
 * Numbers arrive as decimal strings, not JS numbers, and stay strings until the
 * moment they are formatted. A `f64` cannot hold
 * `0.3867975143314419642687341588` and this reader has no business rounding a
 * value the engine took care to keep exact.
 */

/** What a reported number can bear. Never drop this when showing the value. */
export type Bound = "exact" | "upper" | "lower" | "unknown";

export type Finality = "final" | "provisional";

export type AccountScope = "whole_account" | "campaign_venue";

export type Source =
  | { kind: "trusted_merkl"; snapshot: string }
  | { kind: "chain_state"; chain_id: number; block: number }
  | { kind: "reconstructed"; chain_id: number; from_block: number; to_block: number }
  | { kind: string; [key: string]: unknown };

export interface Lineage {
  sources: Source[];
}

/** One reported number, inseparable from its bound and provenance. */
export interface MetricRow {
  value: string;
  bound: Bound;
  lineage: Lineage;
}

export interface Coverage {
  recipients_total: number;
  recipients_measured: number;
  reward_share_measured: string;
  scope: AccountScope;
}

export interface Concentration {
  recipients: number;
  top_n: number;
  top_n_share: string;
  hhi: string;
  recipients_to_half: number;
}

export interface RiskConcentration {
  threshold: string;
  measured: number;
  thin: number;
  thin_reward_share: string;
  min_health_factor: string | null;
  median_health_factor: string | null;
}

export type RefusalReason =
  | "unsupported_campaign_type"
  | "non_monotonic_scoring"
  | "tvl_scope_mismatch"
  | "eligibility_list_present"
  | "forwarded_position"
  | "spend_unreconciled"
  | "reward_set_incomplete"
  | "unpriced_asset"
  | "equity_non_positive"
  | "unknown_chain"
  | "insufficient_finality"
  | "state_read_failed"
  | "insufficient_coverage";

export type RefusalSubject =
  | { kind: "campaign"; campaign_id: string }
  | { kind: "recipient"; address: string }
  | { kind: "asset"; address: string }
  | { kind: "chain"; chain_id: number };

export interface Refusal {
  reason: RefusalReason;
  subject: RefusalSubject | null;
  details: string | null;
}

export interface AnalysisWindow {
  start: number;
  end: number;
  finality: Finality;
}

export interface CampaignSummary {
  campaign_id: string;
  opportunity_id: string;
  kind: string;
  name: string;
  advertised_apr: string | null;
  native_apr: string | null;
  reward_token: string | null;
  finality: Finality;
  eligibility_gated: boolean;
  forwarding_enabled: boolean;
}

export interface RunPins {
  campaign_id: string;
  compute_chain_id: number;
  distribution_chain_id: number;
  window: AnalysisWindow;
  metric_version: number;
  adapter_version: number;
  merkl_snapshots: string[];
  state_blocks: number[];
  params_digest: string;
}

export interface RecipientRow {
  address: string;
  reward_share: string;
  campaign_gross: MetricRow | null;
  account_gross: string | null;
  account_debt: string | null;
  leverage: string | null;
  health_factor?: string | null;
  independent_capital: MetricRow | null;
  refusals: Refusal[];
}

export interface CampaignReport {
  run_id: string;
  pins: RunPins;
  campaign: CampaignSummary;
  metrics: Record<string, MetricRow>;
  coverage: Coverage;
  concentration?: Concentration | null;
  risk?: RiskConcentration | null;
  recipients: RecipientRow[];
  refusals: Refusal[];
  output_hash: string;
}

/** Capital structure behind a run's measured positions. */
export interface CapitalComposition {
  recipients: number;
  gross: string;
  equity: string;
  borrowed: string;
  borrowed_share: string;
  expansion_multiple: string | null;
  equity_at_risk: string | null;
  equity_at_risk_share: string | null;
  /** Coverage-scaled spend per dollar of gross position. `cost_per_position × expansion_multiple = cost`. */
  cost_per_position?: string | null;
  cost_per_position_bound?: Bound;
  equity_bound: Bound;
  borrowed_bound: Bound;
}

export interface WindowComparison {
  baseline: string;
  during: string;
  post: string;
  during_vs_baseline: string | null;
  retained_vs_during: string | null;
  absent_in_baseline: boolean;
}

export interface CohortWindows {
  baseline: AnalysisWindow;
  campaign: AnalysisWindow;
  post: AnalysisWindow;
}

export interface CohortRecipient {
  address: string;
  reward_share: string;
  balance: WindowComparison;
  anchor_verified: boolean;
  anchor_checks: number;
  /** Direct position reads behind the row (sampled-state runs only). */
  reads?: number;
}

/** `run/cohort.rs::CohortMethod`. Absent on a report means transfer reconstruction. */
export type CohortMethod = "transfer_reconstruction" | "sampled_state";

/** `positions/venue.rs::VenuePosition`. */
export type VenuePosition =
  | { kind: "aave_reserve_token"; token: string; decimals?: number }
  | {
      kind: "morpho_market";
      market: string;
      role: "collateral" | "supply" | "borrow";
      decimals?: number;
    };

/** `run/cohort.rs::ConcurrentIncentive` — a sibling campaign paying during a comparison window. */
export interface ConcurrentIncentive {
  campaign_id: string;
  window: "baseline" | "post";
  start: number;
  end: number;
}

export interface CohortReport {
  run_id: string;
  campaign_id: string;
  chain_id: number;
  windows: CohortWindows;
  retention_is_final: boolean;
  retention_horizon_seconds: number;
  recipients: CohortRecipient[];
  recipients_measured: number;
  absent_in_baseline: number;
  weighted_retention: string | null;
  weighted_retention_trusts_merkl: boolean;
  /** Absent means exact (a reconstruction). */
  weighted_retention_bound?: Bound;
  method?: CohortMethod;
  samples_per_window?: number;
  position?: VenuePosition;
  reward_share_measured?: string;
  concurrent_incentives?: ConcurrentIncentive[];
  refusals: Refusal[];
  output_hash: string;
  stored_at?: number | null;
}

/** `run/cohort.rs::RetentionSummary` — what a program report cites per campaign. */
export interface RetentionSummary {
  cohort_run_id: string;
  weighted_retention: string | null;
  bound: Bound;
  method: CohortMethod;
  samples_per_window?: number;
  position?: VenuePosition;
  recipients_measured: number;
  reward_share_measured?: string;
  retention_is_final: boolean;
  retention_horizon_seconds: number;
  post_window_end: number;
  post_window_incentivized: boolean;
  baseline_window_incentivized: boolean;
  concurrent_incentives: ConcurrentIncentive[];
}

export interface CohortResponse {
  campaign_id: string;
  runs: CohortReport[];
  retention_horizon_seconds: number;
  /** Why there is nothing to show. Absent when runs are present and final. */
  unavailable_because: string | null;
}

export interface Integrity {
  hash_matches: boolean;
  recomputed_hash: string | null;
  trusts_merkl: boolean;
}

export type RunDetail = CampaignReport & {
  integrity: Integrity;
  composition?: CapitalComposition | null;
};

export interface RunSummary {
  run_id: string;
  output_hash: string;
  campaign: CampaignSummary;
  compute_chain_id: number;
  distribution_chain_id: number;
  window: AnalysisWindow;
  metric_version: number;
  adapter_version: number;
  metrics: Record<string, MetricRow>;
  coverage: Coverage;
  concentration?: Concentration | null;
  risk?: RiskConcentration | null;
  stored_at?: number | null;
  recipient_count: number;
  composition?: CapitalComposition | null;
  refusal_reasons: RefusalReason[];
  refusal_count: number;
  trusts_merkl: boolean;
}

export interface CampaignGroup {
  campaign_id: string;
  name: string;
  kind: string;
  compute_chain_id: number;
  run_count: number;
  latest: RunSummary;
  run_ids: string[];
}

export interface Overview {
  runs: number;
  campaigns: number;
  chains: number[];
  kinds: string[];
  campaigns_with_cost: number;
  campaigns_with_concentration: number;
  campaigns_with_risk: number;
  annualized_spend_usd: string | null;
  annualized_spend_campaigns: number;
  refusal_reasons: Record<string, number>;
}

// ------------------------------------------------------------- programs

/** A sponsor's program, without its key hash. `program.rs::ProgramInfo`. */
export type Audience = "sponsor" | "platform";

export interface ProgramInfo {
  slug: string;
  name: string;
  opportunity_ids: string[];
  audience?: Audience;
}

/** `rollup.rs::ProgramRollup` — a program's latest closed window per opportunity, summed. */
export interface ProgramRollup {
  readings: number;
  open: number;
  window: AnalysisWindow | null;
  annualized_spend_usd: MetricRow | null;
  spend_readings: number;
  independent_capital_usd: MetricRow | null;
  capital_readings: number;
  effective_cost_of_capital: MetricRow | null;
  cost_readings: number;
  gross_usd: string | null;
  expansion_multiple: MetricRow | null;
  composition_readings: number;
  capital_scope_mixed: boolean;
}

/** One opportunity in the field. Identity is null for other programs under a sponsor's scope. */
export interface BenchmarkRow {
  member: boolean;
  campaign_id: string | null;
  name: string | null;
  kind: string;
  compute_chain_id: number;
  window: AnalysisWindow;
  annualized_spend_usd: MetricRow | null;
  independent_capital_usd: MetricRow | null;
  effective_cost_of_capital: MetricRow | null;
  expansion_multiple: string | null;
}

export interface Rank {
  rank: number;
  of: number;
}

export interface Benchmark {
  rows: BenchmarkRow[];
  priced: number;
  program_rank: Rank | null;
}

/** `GET /api/programs/:slug`. */
export interface ProgramView {
  program: ProgramInfo;
  rollup: ProgramRollup;
  readings: RunSummary[];
  open: RunSummary[];
  benchmark: Benchmark;
  /** Citable retention per reading's campaign id. */
  retention: Record<string, RetentionSummary>;
}

/** Metric keys the engine emits. */
export const METRIC_KEYS = {
  spend: "annualized_spend_usd",
  cost: "effective_cost_of_capital",
  capital: "independent_capital_usd",
  tvl: "twa_tvl_usd",
} as const;

// ------------------------------------------------------------- platform

/**
 * The distributor's view of a book of campaigns. Mirrors
 * `crates/incentives/src/economics/platform.rs` and `PlatformResponse` in
 * `apps/incentives-api/src/lib.rs`. Carries no campaign id, opportunity id or
 * campaign name by construction: rows are identified by type and chain only.
 */
export interface PlatformResponse {
  slug: string;
  name: string;
  view: PlatformView;
}

export interface PlatformView {
  opportunities_total: number;
  book: ProgramRollup;
  book_cost_per_position: string | null;
  book_cost_per_position_bound: Bound;
  book_cost_per_position_readings: number;
  shared_share_of_book: string | null;
  fees: FeeModel;
  rows: OpportunityRow[];
  concentration: { readings: number; half_by_three_or_fewer: number };
  shared_recipients: SharedRecipient[];
  shared_annual_usd: string | null;
  shared_min_share: string;
  steady_band: string;
  config: ConfigFinding[];
  verification: VerificationRow[];
  verification_totals: {
    runs: number;
    recipients_claimed: number;
    recipients_measured: number;
    agreed: number;
    explained: number;
    findings: number;
    slowest_seconds: number | null;
  };
  retention_totals: { measured: number; post_incentivized: number };
}

export interface FeeModel {
  source: string;
  base_rate: string;
  floor_rate: string;
  commitment_discount: string;
  commitment_threshold_usd: string;
  annual_fee_low_usd: string | null;
  annual_fee_high_usd: string | null;
  fee_per_10m_low_usd: string;
  fee_per_10m_high_usd: string;
  indicative_share: string;
  indicative_annual_low_usd: string | null;
  indicative_annual_high_usd: string | null;
}

export interface OpportunityRow {
  kind: string;
  compute_chain_id: number;
  window_start: number;
  window_end: number;
  annualized_spend_usd: MetricRow | null;
  gross_usd: string | null;
  gross_bound: Bound | null;
  equity_usd: MetricRow | null;
  expansion_multiple: string | null;
  expansion_bound: Bound | null;
  cost_per_equity: MetricRow | null;
  cost_per_position: string | null;
  cost_per_position_bound: Bound | null;
  /** Merkl's advertised APR, already in percent. */
  advertised_apr: string | null;
  recipients: number;
  recipients_to_half: number | null;
  top_n: number | null;
  top_n_share: string | null;
  coverage_share: string;
  config_reasons: RefusalReason[];
  retention: RetentionReading | null;
}

export interface RetentionReading {
  recipients_measured: number;
  reward_share_measured: string | null;
  weighted_retention: string | null;
  during_vs_baseline: string | null;
  post_vs_baseline: string | null;
  absent_in_baseline: number;
  steady_reward_share: string | null;
  bound: Bound;
  baseline_incentivized: boolean;
  post_incentivized: boolean;
}

export interface SharedRecipient {
  address: string;
  /** `[row index, share of that opportunity's rewards]`. */
  holdings: [number, string][];
  chains: number[];
  annual_usd: string;
}

export interface ConfigFinding {
  reason: RefusalReason;
  readings: number;
  of: number;
  details: string[];
}

export type DivergenceClass =
  | "within_tolerance"
  | "rebasing"
  | "reconstruction_failed"
  | "scoring_rule"
  | "eligibility"
  | "forwarding"
  | "window_alignment"
  | "computation_cadence"
  | "unexplained";

export interface VerificationRow {
  row: number | null;
  kind: string | null;
  chain_id: number;
  window_start: number;
  window_end: number;
  merkl_root: string;
  accrual_cutoff: number;
  tolerance: string;
  recipients_claimed: number;
  recipients_measured: number;
  findings: number;
  agreed: number;
  explained: number;
  wall_seconds: number | null;
  classes: Partial<Record<DivergenceClass, number>>;
  unexplained: UnexplainedDivergence[];
  output_hash: string;
}

export interface UnexplainedDivergence {
  address: string;
  claimed_share: string;
  derived_share: string | null;
  /** `(claimed − derived) / derived`; positive = paid more than reconstructed. */
  relative: string | null;
  /** The gap in USD over the verified window; bound unknown (`~`). */
  window_usd: string | null;
}
