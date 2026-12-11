export type DisplayMoney = {
  text: string;
  available: boolean;
  reason?: string;
};

export type ChainInfo = {
  id: number;
  name: string;
};

export type TxInfo = {
  hash: string;
  block_number: number;
  signer: string;
  to?: string;
  etherscan_url: string;
};

export type ExecutionInfo = {
  outcome: string;
  reverted: boolean;
  gas_used: string;
  base_fee_per_gas?: string;
  priority_fee_per_gas: string;
  gas_cost_native: string;
  gas_cost_usd: DisplayMoney;
};

export type FragmentRow = {
  kind: string;
  status: string;
  confidence: string;
};

export type Classification = {
  intent_kind: string;
  intent_label: string;
  status: string;
  confidence: string;
  actor?: string;
  actor_matches_signer: boolean;
  matched_rule?: string;
  rule_version?: number;
  structural_proof: boolean;
  fragments: FragmentRow[];
};

export type RealizedPnlEntry = {
  beneficiary: string;
  asset_lane: string;
  asset_label: string;
  gross_amount: string;
};

export type RealizedPnlReport = {
  supported: boolean;
  basis?: string;
  gross_usd?: DisplayMoney;
  net_usd?: DisplayMoney;
  reason?: string;
  entries: RealizedPnlEntry[];
};

export type ValuationState = {
  snapshot_id?: string;
  priced_assets: number;
  total_assets: number;
  unpriced_assets: string[];
  refusals: string[];
};

export type Economics = {
  subject?: string;
  fee_usd: DisplayMoney;
  inflow_usd: DisplayMoney;
  net_usd_before_gas: DisplayMoney;
  net_usd_after_gas: DisplayMoney;
  token_in: string;
  token_out: string;
  structural_profit_usd: DisplayMoney;
  realized_pnl: RealizedPnlReport;
  valuation: ValuationState;
  warnings: string[];
};

export type InventoryDeltaRow = {
  subject: string;
  asset_lane: string;
  asset_label: string;
  direction: "Inflow" | "Outflow" | string;
  quantity: string;
  signed_quantity: string;
  usd: DisplayMoney;
  price_source?: string;
  price_confidence?: string;
};

export type PositionEffectRow = {
  subject?: string;
  effect: string;
  kind: string;
};

export type MotifRow = {
  id: number;
  kind: string;
  status: string;
  confidence: string;
  scope_id: number;
  actor?: string;
};

export type StepCounterparty = {
  address: string;
  label?: string;
};

export type StepAssetFlow = {
  asset_lane: string;
  asset_label: string;
  quantity: string;
  usd: DisplayMoney;
};

export type ExecutionStepRow = {
  index: number;
  kind: string;
  label: string;
  narrative: string;
  status: string;
  confidence: string;
  mechanism: boolean;
  actor?: string;
  protocol?: string;
  inputs: StepAssetFlow[];
  outputs: StepAssetFlow[];
  counterparties: StepCounterparty[];
  value_usd: DisplayMoney;
};

export type AttributionInfo = {
  tx_signer: string;
  authority_subject?: string;
  operating_subject?: string;
};

export type PipelineStats = {
  economic_movements: number;
  non_economic_movements: number;
  frames: number;
  logs: number;
  tvfg_nodes: number;
  tvfg_edges: number;
  scopes: number;
  primitives: number;
};

/** Mirrors `TxSeal` in crates/core/src/presentation/tx_report.rs. */
export type TxSeal = {
  /** Content id of the transaction and trace the report was derived from. */
  input_id: string;
  /** `paralens-core` version that produced the report. */
  engine: string;
  registry_snapshot: string;
  price_snapshot?: string;
  /** Content id of the report minus this field; re-derive to check it. */
  output_hash: string;
};

export type TxReport = {
  schema_version: number;
  chain: ChainInfo;
  tx: TxInfo;
  execution: ExecutionInfo;
  classification: Classification;
  economics: Economics;
  steps?: ExecutionStepRow[];
  inventory_deltas: InventoryDeltaRow[];
  position_effects: PositionEffectRow[];
  motifs: MotifRow[];
  attribution: AttributionInfo;
  pipeline_stats: PipelineStats;
  /** Absent on reports produced before sealing (old cache entries). */
  seal?: TxSeal;
};

export type ApiError = {
  error: string;
};

