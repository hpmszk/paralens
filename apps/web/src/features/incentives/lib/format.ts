import type { Bound, RefusalReason, Source } from "./types";

/**
 * Formatting rules for a reader whose whole argument is that a number's
 * precision is a claim about what was measured.
 *
 * Everything here takes a decimal string and returns a display string. Values
 * are parsed to `number` only at the point of rendering, never for storage or
 * comparison of exact quantities.
 */

/** Compact USD: $25.2M, $640K, $1,240. */
export function usd(value: string | null | undefined): string {
  if (value == null) return "—";
  const n = Number(value);
  if (!Number.isFinite(n)) return "—";
  const sign = n < 0 ? "-" : "";
  const abs = Math.abs(n);
  if (abs >= 1e9) return `${sign}$${(abs / 1e9).toFixed(2)}B`;
  if (abs >= 1e6) return `${sign}$${(abs / 1e6).toFixed(1)}M`;
  if (abs >= 1e3) return `${sign}$${Math.round(abs / 1e3)}K`;
  return `${sign}$${abs.toFixed(0)}`;
}

/** Full USD with separators, for the detail view and tooltips. */
export function usdExact(value: string | null | undefined): string {
  if (value == null) return "—";
  const n = Number(value);
  if (!Number.isFinite(n)) return "—";
  return n.toLocaleString("en-US", {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: 2,
  });
}

/** A decimal fraction as a percentage. `0.3868` → `38.68%`. */
export function percent(
  value: string | null | undefined,
  places = 2,
): string {
  if (value == null) return "—";
  const n = Number(value);
  if (!Number.isFinite(n)) return "—";
  return `${(n * 100).toFixed(places)}%`;
}

/** An APR that Merkl already reports in percent units. */
export function aprPercent(value: string | null | undefined, places = 2): string {
  if (value == null) return "—";
  const n = Number(value);
  if (!Number.isFinite(n)) return "—";
  return `${n.toFixed(places)}%`;
}

/** A leverage multiple. `10.83` → `10.8×`. */
export function multiple(value: string | null | undefined, places = 1): string {
  if (value == null) return "—";
  const n = Number(value);
  if (!Number.isFinite(n)) return "—";
  return `${n.toFixed(places)}×`;
}

/** A health factor, kept at four places — 1.0051 and 1.05 are different facts. */
export function healthFactor(value: string | null | undefined): string {
  if (value == null) return "—";
  const n = Number(value);
  if (!Number.isFinite(n)) return "—";
  return n >= 100 ? "≥100" : n.toFixed(4);
}

/**
 * The prefix that states a bound.
 *
 * Not decoration: a cost of capital reported as a lower bound and one reported
 * exactly are different claims, and a reader that printed both as `3.21%` would
 * be flattening the distinction the engine exists to preserve.
 */
export function boundPrefix(bound: Bound): string {
  switch (bound) {
    case "lower":
      return "≥";
    case "upper":
      return "≤";
    case "unknown":
      return "~";
    case "exact":
      return "";
  }
}

export function boundLabel(bound: Bound): string {
  switch (bound) {
    case "lower":
      return "Lower bound — the true value is at least this";
    case "upper":
      return "Upper bound — the true value is at most this";
    case "unknown":
      return "Bound unknown — the direction of error is not established";
    case "exact":
      return "Exact";
  }
}

const REFUSAL_COPY: Record<RefusalReason, { title: string; plain: string }> = {
  unsupported_campaign_type: {
    title: "No reader for this campaign type",
    plain:
      "Nothing here can read positions on this venue yet, so no capital stands behind the rewards that this run can see.",
  },
  non_monotonic_scoring: {
    title: "Scoring is not proportional",
    plain:
      "Caps, boosts or eligibility hooks mean a recipient's share of rewards does not stand in for their share of contribution.",
  },
  tvl_scope_mismatch: {
    title: "Several campaigns share one pool",
    plain:
      "The pool's TVL belongs to more than one campaign over this window, so it is not this campaign's denominator.",
  },
  eligibility_list_present: {
    title: "Eligibility list in force",
    plain:
      "The campaign restricts who can earn, so its scored set is not the pool's holders and shares cannot be multiplied by pooled TVL.",
  },
  forwarded_position: {
    title: "Reward forwarded",
    plain:
      "The recipient earned through a vault that holds the position, so no position can be read at their own address.",
  },
  spend_unreconciled: {
    title: "Budget and emission disagree",
    plain:
      "Emission is dynamic, so spend is taken from what Merkl reported paying rather than from the budget cap.",
  },
  reward_set_incomplete: {
    title: "Recipient list truncated",
    plain:
      "Pagination cut the reward set, so shares normalized over what was seen would be inflated.",
  },
  unpriced_asset: {
    title: "Asset has no pinned price",
    plain: "No price was pinned for an asset in this position, so no USD figure follows.",
  },
  equity_non_positive: {
    title: "Equity is zero or negative",
    plain: "Leverage is undefined when there is no positive equity to divide by.",
  },
  unknown_chain: {
    title: "Wrong chain for this campaign",
    plain:
      "Positions were not read, because the chain they would have been read from is not the one this campaign computes on. Another chain's contracts would describe unrelated positions.",
  },
  insufficient_finality: {
    title: "Window has not settled",
    plain:
      "The campaign window sits too close to the chain tip for its figures to be final.",
  },
  state_read_failed: {
    title: "State read failed",
    plain: "A chain read did not return, so the position behind a reward is unknown.",
  },
  insufficient_coverage: {
    title: "Coverage below the bar",
    plain:
      "Measured recipients hold too small a share of the rewards for a cost figure to describe the campaign rather than its tail.",
  },
};

export function refusalCopy(reason: RefusalReason) {
  return (
    REFUSAL_COPY[reason] ?? {
      title: reason.replace(/_/g, " "),
      plain: "This metric was withheld.",
    }
  );
}

export function sourceLabel(source: Source): string {
  switch (source.kind) {
    case "trusted_merkl":
      return `Merkl snapshot ${shortHash(String(source.snapshot))}`;
    case "chain_state":
      return `Chain ${source.chain_id} state at block ${Number(
        source.block,
      ).toLocaleString("en-US")}`;
    case "reconstructed":
      return `Chain ${source.chain_id} events, blocks ${source.from_block}–${source.to_block}`;
    default:
      return source.kind.replace(/_/g, " ");
  }
}

/** `blake3:ce43996c…7572c51` — enough to recognize, short enough to scan. */
export function shortHash(hash: string, head = 8, tail = 6): string {
  const [scheme, digest] = hash.includes(":")
    ? [hash.slice(0, hash.indexOf(":")), hash.slice(hash.indexOf(":") + 1)]
    : ["", hash];
  if (digest.length <= head + tail) return hash;
  const body = `${digest.slice(0, head)}…${digest.slice(-tail)}`;
  return scheme ? `${scheme}:${body}` : body;
}

export function shortAddress(address: string): string {
  return address.length > 12
    ? `${address.slice(0, 6)}…${address.slice(-4)}`
    : address;
}

export function chainName(id: number): string {
  const names: Record<number, string> = {
    1: "Ethereum",
    8453: "Base",
    42161: "Arbitrum",
    10: "Optimism",
    137: "Polygon",
  };
  return names[id] ?? `Chain ${id}`;
}

export function utcDate(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toISOString().slice(0, 10);
}

export function utcDateTime(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toISOString().replace("T", " ").slice(0, 16);
}

export function windowDays(start: number, end: number): number {
  return Math.max(0, Math.round((end - start) / 86_400));
}

/** A campaign kind as a readable venue label. */
export function venueLabel(kind: string): string {
  const upper = kind.toUpperCase();
  if (upper.startsWith("AAVE_V4")) return "Aave V4";
  if (upper.startsWith("AAVE")) return "Aave";
  if (upper.startsWith("MORPHO")) return "Morpho";
  if (upper.startsWith("EULER")) return "Euler";
  if (upper.startsWith("DOLOMITE")) return "Dolomite";
  if (upper.startsWith("UNISWAP")) return "Uniswap";
  if (upper.startsWith("ERC20")) return "ERC-20 vault";
  return kind;
}
