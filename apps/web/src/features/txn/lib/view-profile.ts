import type { TxReport } from "@/features/txn/lib/types/tx-report";

export type ViewProfileKind = "trading" | "defi" | "movement" | "approval" | "deploy" | "reverted" | "complex";

export type ViewProfile = {
  kind: ViewProfileKind;
  title: string;
  accent: "purple" | "lime" | "danger" | "warning" | "neutral";
  primaryViz:
    | "token-flow"
    | "position-effects"
    | "movement-lanes"
    | "approval-split"
    | "deploy-card"
    | "revert-card"
    | "motif-constellation";
  lead: string;
  sectionOrder: string[];
};

const trading = new Set([
  "Swap",
  "AggregatedSwap",
  "StructuralExchangeOnly",
  "CyclicExchange",
  "DexLimitOrderPlacement",
  "Arbitrage",
  "AtomicArbitrage",
  "FlashFundedArbitrage",
  "LiquidationArbitrage",
  "MevBundle",
]);

const defi = new Set([
  "LiquidityProvision",
  "LiquidityRemoval",
  "LendingDeposit",
  "LendingWithdraw",
  "Borrow",
  "Repay",
  "Liquidation",
  "LeveragedPositionOpen",
  "LeveragedPositionClose",
  "LoanRefinanced",
]);

const movement = new Set([
  "SimpleTransfer",
  "BatchTransfer",
  "BridgeDeposit",
  "BridgeOutLocal",
  "BridgeInLocal",
  "TreasurySweep",
  "NativeWrapOnly",
  "NativeUnwrapOnly",
]);

const approval = new Set(["ApprovalOnly", "ApprovalAndAction"]);

export function resolveViewProfile(report: TxReport): ViewProfile {
  const intent = report.classification.intent_kind;

  if (report.execution.reverted || intent === "TransactionReverted") {
    return {
      kind: "reverted",
      title: "Reverted execution",
      accent: "danger",
      primaryViz: "revert-card",
      lead: "The transaction did not complete successfully, so execution details and gas spend take priority over value-flow summaries.",
      sectionOrder: ["execution", "attribution", "motifs", "advanced"],
    };
  }

  if (trading.has(intent)) {
    return {
      kind: "trading",
      title: "Trading route",
      accent: report.classification.confidence === "High" ? "lime" : "purple",
      primaryViz: "token-flow",
      lead: "ParaLens found a value-exchange pattern. The primary view separates tokens entering and leaving the economic actor.",
      sectionOrder: ["flow", "economics", "motifs", "inventory", "advanced"],
    };
  }

  if (defi.has(intent)) {
    return {
      kind: "defi",
      title: "Position change",
      accent: "purple",
      primaryViz: "position-effects",
      lead: "This transaction changes a DeFi position, so position effects and protocol motifs are surfaced ahead of raw transfers.",
      sectionOrder: ["positions", "economics", "motifs", "inventory", "advanced"],
    };
  }

  if (movement.has(intent)) {
    return {
      kind: "movement",
      title: "Asset movement",
      accent: "neutral",
      primaryViz: "movement-lanes",
      lead: "The transaction is best understood as movement of value between subjects rather than a strategy execution.",
      sectionOrder: ["movement", "attribution", "inventory", "advanced"],
    };
  }

  if (approval.has(intent)) {
    return {
      kind: "approval",
      title: "Approval flow",
      accent: "warning",
      primaryViz: "approval-split",
      lead: "Approval semantics are highlighted because the important action may be permissioning rather than immediate value movement.",
      sectionOrder: ["approval", "warnings", "motifs", "advanced"],
    };
  }

  if (intent === "ContractDeployment") {
    return {
      kind: "deploy",
      title: "Contract deployment",
      accent: "purple",
      primaryViz: "deploy-card",
      lead: "The transaction created code on-chain, so deployment context and reconstruction depth matter most.",
      sectionOrder: ["deployment", "execution", "advanced"],
    };
  }

  return {
    kind: "complex",
    title: "Complex interaction",
    accent: "purple",
    primaryViz: "motif-constellation",
    lead: "The transaction has meaningful structure, but the clearest explanation comes from motifs, scopes, and attribution rather than one headline flow.",
    sectionOrder: ["motifs", "economics", "inventory", "advanced"],
  };
}

export function accentClass(accent: ViewProfile["accent"], target: "text" | "bg" | "border" = "text") {
  const table = {
    purple: { text: "text-pl-purple", bg: "bg-pl-purple/15", border: "border-pl-purple/40" },
    lime: { text: "text-pl-lime", bg: "bg-pl-lime/15", border: "border-pl-lime/40" },
    danger: { text: "text-pl-danger", bg: "bg-pl-danger/15", border: "border-pl-danger/40" },
    warning: { text: "text-pl-warning", bg: "bg-pl-warning/15", border: "border-pl-warning/40" },
    neutral: { text: "text-pl-muted", bg: "bg-white/10", border: "border-white/15" },
  } as const;
  return table[accent][target];
}

