/**
 * Where a campaign stands against its retention window.
 *
 * The post window runs from the campaign's end for the retention horizon, and
 * is final once that time has passed — `CohortWindows::from_campaign` in
 * crates/incentives/src/cohort/windows.rs. Whether retention has been
 * *measured* is a separate fact (a final cohort run exists); this says only
 * whether it *could* be.
 */

/** Mirrors `RETENTION_HORIZON_SECONDS` in crates/incentives/src/cohort/windows.rs. */
export const RETENTION_HORIZON_SECONDS = 48 * 60 * 60;

export type PostPhase = "not_begun" | "open" | "closed";

export interface PostWindow {
  phase: PostPhase;
  /** Unix seconds: when the post window starts (the campaign's end). */
  opens: number;
  /** Unix seconds: when the post window closes and retention can be final. */
  closes: number;
}

export function postWindow(
  campaignEnd: number,
  horizonSeconds: number = RETENTION_HORIZON_SECONDS,
  nowSeconds: number = Math.floor(Date.now() / 1000),
): PostWindow {
  const closes = campaignEnd + horizonSeconds;
  const phase: PostPhase =
    nowSeconds < campaignEnd ? "not_begun" : nowSeconds < closes ? "open" : "closed";
  return { phase, opens: campaignEnd, closes };
}
