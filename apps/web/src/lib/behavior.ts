import type { RecipientRow } from "./types";

/**
 * Behavioral cohorts, derived from what a run actually measured.
 *
 * Deliberately limited to what chain state at the sampled blocks can support.
 * "New capital", "persistent capital" and "exited after rewards" are *not* here
 * — those are statements about three windows, and a derive run observes one. A
 * cohort run answers them, and this product shows them only once one exists.
 *
 * What a single window does support is capital *structure*: how much of a
 * position the holder funded themselves, and how close it sits to liquidation.
 */
export type BehaviorKind =
  | "recursive"
  | "levered"
  | "unlevered"
  | "unread";

export interface BehaviorBand {
  kind: BehaviorKind;
  label: string;
  /** What the band means, in the sponsor's terms. */
  meaning: string;
}

export const BANDS: Record<BehaviorKind, BehaviorBand> = {
  recursive: {
    kind: "recursive",
    label: "Recursive",
    meaning:
      "Supplied, borrowed against it and supplied again. Most of the position is the protocol's own balance sheet rather than capital brought in.",
  },
  levered: {
    kind: "levered",
    label: "Levered",
    meaning:
      "Borrowed against the position, but not looped hard. A meaningful share is still the holder's own capital.",
  },
  unlevered: {
    kind: "unlevered",
    label: "Unlevered",
    meaning:
      "Position funded by the holder's own capital, with little or no debt against it.",
  },
  unread: {
    kind: "unread",
    label: "Position unread",
    meaning:
      "No position could be read at this address — typically a vault holds it and the reward was forwarded. Unread is not unlevered.",
  },
};

/** Leverage at or above this reads as looping rather than ordinary borrowing. */
export const RECURSIVE_LEVERAGE = 5;
/** Below this, a position is effectively the holder's own capital. */
export const LEVERED_LEVERAGE = 1.5;

export function classify(row: RecipientRow): BehaviorKind {
  if (row.leverage == null) return "unread";
  const leverage = Number(row.leverage);
  if (!Number.isFinite(leverage)) return "unread";
  if (leverage >= RECURSIVE_LEVERAGE) return "recursive";
  if (leverage >= LEVERED_LEVERAGE) return "levered";
  return "unlevered";
}

export interface BandTally {
  kind: BehaviorKind;
  recipients: number;
  /** Share of the campaign's rewards this band holds. */
  rewardShare: number;
  /** Independent capital behind the band, where it was measured. */
  capital: number;
}

/**
 * Tally the cohort by band.
 *
 * Reward share is the weight that matters: a band holding two addresses and 70%
 * of the money is the program, and a count alone would bury that.
 */
export function tallyBands(recipients: RecipientRow[]): BandTally[] {
  const order: BehaviorKind[] = ["recursive", "levered", "unlevered", "unread"];
  const tally = new Map<BehaviorKind, BandTally>(
    order.map((kind) => [kind, { kind, recipients: 0, rewardShare: 0, capital: 0 }]),
  );

  for (const row of recipients) {
    const entry = tally.get(classify(row));
    if (!entry) continue;
    entry.recipients += 1;
    entry.rewardShare += Number(row.reward_share) || 0;
    entry.capital += Number(row.independent_capital?.value ?? 0);
  }

  return order.map((kind) => tally.get(kind)!).filter((band) => band.recipients > 0);
}

/** Positions within `threshold` of liquidation, and the reward weight they hold. */
export function liquidationExposure(
  recipients: RecipientRow[],
  threshold: number,
) {
  let thin = 0;
  let measured = 0;
  let thinRewardShare = 0;
  const buffers: number[] = [];

  for (const row of recipients) {
    if (row.health_factor == null) continue;
    const hf = Number(row.health_factor);
    if (!Number.isFinite(hf)) continue;
    measured += 1;
    // Distance to the liquidation boundary, as a share of the position.
    buffers.push((1 - 1 / hf) * 100);
    if (hf < threshold) {
      thin += 1;
      thinRewardShare += Number(row.reward_share) || 0;
    }
  }

  buffers.sort((a, b) => a - b);
  const median =
    buffers.length === 0
      ? null
      : buffers.length % 2
        ? buffers[(buffers.length - 1) / 2]
        : (buffers[buffers.length / 2 - 1] + buffers[buffers.length / 2]) / 2;

  return { thin, measured, thinRewardShare, medianBuffer: median };
}
