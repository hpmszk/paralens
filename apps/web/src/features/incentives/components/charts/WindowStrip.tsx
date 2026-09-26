import Link from "next/link";
import type { AnalysisWindow, CohortResponse } from "@/features/incentives/lib/types";
import {
  boundLabel,
  boundPrefix,
  cohortMethodNote,
  multiple,
  percent,
  shortAddress,
  utcDate,
} from "@/features/incentives/lib/format";
import { postWindow } from "@/features/incentives/lib/retention";

/**
 * Baseline → campaign → post, as three measured quantities.
 *
 * This is the shape that separates capital a campaign *created* from capital it
 * *rented*, and it is deliberately not drawn until the measurement exists. The
 * post window only begins when a campaign ends, and retention is read 48 hours
 * after that — so for a campaign still at the chain tip there is no third
 * quantity, and inventing a flat line or a projection would assert exactly the
 * thing the product refuses to assert.
 */
export function WindowStrip({
  campaignWindow,
  cohorts,
  campaignId,
  operator = true,
}: {
  campaignWindow: AnalysisWindow;
  cohorts: CohortResponse;
  campaignId: string;
  /** Show how to produce a missing measurement (the CLI). Off for sponsors. */
  operator?: boolean;
}) {
  // Same rule as the API's `citable_cohort`: a final run that measured
  // someone. A provisional run moves by the hour; an empty one shows nothing.
  const usable = cohorts.runs.find(
    (run) => run.retention_is_final && run.recipients_measured > 0,
  );

  if (!usable) {
    const horizonHours = Math.round(cohorts.retention_horizon_seconds / 3600);
    // The post window's state comes from the calendar, not from whether a
    // measurement exists: a campaign that ended a week ago has a closed post
    // window even if nobody has measured it.
    const post = postWindow(campaignWindow.end, cohorts.retention_horizon_seconds);
    const postState =
      post.phase === "not_begun"
        ? "not yet begun"
        : post.phase === "open"
          ? `open until ${utcDate(post.closes)}`
          : `closed ${utcDate(post.closes)}`;
    return (
      <div className="card">
        <div className="card-body">
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(3, 1fr)",
              gap: 2,
              marginBottom: 14,
            }}
          >
            {[
              { label: "Baseline", state: "before the campaign" },
              { label: "Campaign", state: `${utcDate(campaignWindow.start)} → ${utcDate(campaignWindow.end)}` },
              { label: "Post", state: postState },
            ].map((phase, index) => (
              <div
                key={phase.label}
                style={{
                  padding: "12px 14px",
                  background: index === 1 ? "var(--surface-2)" : "transparent",
                  border: "1px solid var(--border)",
                  borderRadius: 4,
                  opacity: index === 2 && post.phase === "not_begun" ? 0.45 : 1,
                  borderStyle: index === 2 && post.phase !== "closed" ? "dashed" : "solid",
                }}
              >
                <div
                  style={{
                    fontSize: 11,
                    color: "var(--text-3)",
                    marginBottom: 4,
                  }}
                >
                  {phase.label}
                </div>
                <div style={{ fontSize: 12, color: "var(--text-2)" }}>
                  {phase.state}
                </div>
              </div>
            ))}
          </div>

          <p
            style={{
              fontSize: 12.5,
              color: "var(--text-2)",
              margin: 0,
              lineHeight: 1.6,
              maxWidth: "74ch",
            }}
          >
            <strong style={{ color: "var(--text)" }}>
              Retention is not measured for this campaign yet.
            </strong>{" "}
            {post.phase === "closed" ? (
              <>
                The post-campaign window closed on {utcDate(post.closes)}; the
                comparison of each recipient&rsquo;s capital during the campaign
                with their capital afterwards has not been produced for this
                campaign.
              </>
            ) : post.phase === "open" ? (
              <>
                The post-campaign window closes on {utcDate(post.closes)}.
                Retention compares each recipient&rsquo;s capital during the
                campaign with their capital over the {horizonHours} hours after
                it ends, and is measured once that window has closed.
              </>
            ) : (
              <>
                Retention compares each recipient&rsquo;s capital during the
                campaign with their capital over the {horizonHours} hours after
                it ends, and is measured once that window has closed.
              </>
            )}
            {operator && cohorts.unavailable_because && (
              <> {cohorts.unavailable_because}</>
            )}
          </p>

          {operator && (
            <p
              style={{
                fontSize: 11.5,
                color: "var(--text-3)",
                margin: "10px 0 0",
                lineHeight: 1.6,
              }}
            >
              Producing one:{" "}
              <span className="code">
                incentives cohort --campaign {campaignId.slice(0, 10)}…
              </span>{" "}
              reconstructs each recipient&rsquo;s balance across all three
              windows from transfer logs, anchored against independent chain
              reads.{" "}
              <Link href="/incentives/cohorts" style={{ color: "var(--data)" }}>
                What this needs →
              </Link>
            </p>
          )}
        </div>
      </div>
    );
  }

  const bound = usable.weighted_retention_bound ?? "exact";
  const postIncentivized = (usable.concurrent_incentives ?? []).find(
    (entry) => entry.window === "post",
  );
  const baselineIncentivized = (usable.concurrent_incentives ?? []).some(
    (entry) => entry.window === "baseline",
  );
  // The report carries each recipient's ratios, never a cross-recipient sum:
  // positions are in the token's base units, and adding them into a dollar
  // figure here would be a number the engine never computed.
  const rows = [...usable.recipients]
    .sort((a, b) => Number(b.reward_share) - Number(a.reward_share))
    .slice(0, 10);

  return (
    <div className="card">
      <div className="card-body">
        <div style={{ display: "flex", gap: 32, flexWrap: "wrap" }}>
          <div>
            <div style={{ fontSize: 13, color: "var(--text-2)" }}>Reward-weighted retention</div>
            <div className="num" style={{ fontSize: 28, fontWeight: 600, letterSpacing: "-0.04em" }}>
              {usable.weighted_retention ? (
                <>
                  <span className="bound-mark" title={boundLabel(bound)}>
                    {boundPrefix(bound)}
                  </span>
                  {percent(usable.weighted_retention, 1)}
                </>
              ) : (
                <span style={{ color: "var(--text-4)", fontSize: 20 }}>Withheld</span>
              )}
            </div>
            <div style={{ fontSize: 13, color: "var(--text-3)" }}>
              of campaign-period position still held {horizonHours(usable)} hours after it ended
            </div>
          </div>
          <div>
            <div style={{ fontSize: 13, color: "var(--text-2)" }}>Recipients measured</div>
            <div className="num" style={{ fontSize: 28, fontWeight: 600, letterSpacing: "-0.04em" }}>
              {usable.recipients_measured}
            </div>
            <div style={{ fontSize: 13, color: "var(--text-3)" }}>
              {usable.reward_share_measured
                ? `holding ${percent(usable.reward_share_measured, 1)} of all rewards`
                : "reward coverage not recorded"}
            </div>
          </div>
          <div>
            <div style={{ fontSize: 13, color: "var(--text-2)" }}>Absent before the campaign</div>
            <div className="num" style={{ fontSize: 28, fontWeight: 600, letterSpacing: "-0.04em" }}>
              {usable.absent_in_baseline} of {usable.recipients_measured}
            </div>
            <div style={{ fontSize: 13, color: "var(--text-3)" }}>held nothing in the baseline window</div>
          </div>
        </div>

        {postIncentivized && (
          <p className="note" style={{ marginTop: 16 }}>
            <strong>Incentives had not stopped.</strong> The next campaign on this opportunity
            was already paying during the post window (from {utcDate(postIncentivized.start)}), so
            this is capital that stayed while incentives continued — not yet what remains after they
            stop.
            {baselineIncentivized &&
              " The baseline window was also paid for by the previous campaign, so the before/during comparison is between two incentivized periods."}
          </p>
        )}

        {rows.length > 0 && (
          <div className="table-wrap" style={{ marginTop: 16, maxHeight: "none" }}>
            <table className="dt">
              <thead>
                <tr>
                  <th scope="col">Recipient</th>
                  <th scope="col">Share of cohort rewards</th>
                  <th scope="col">During vs before</th>
                  <th scope="col">Retained after</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={row.address}>
                    <td className="mono">{shortAddress(row.address)}</td>
                    <td>{percent(row.reward_share, 1)}</td>
                    <td>
                      {row.balance.during_vs_baseline
                        ? `${bound === "exact" ? "" : "~"}${multiple(row.balance.during_vs_baseline, 2)}`
                        : <span className="cell-null">absent before</span>}
                    </td>
                    <td>
                      {row.balance.retained_vs_during
                        ? `${bound === "exact" ? "" : "~"}${percent(row.balance.retained_vs_during, 1)}`
                        : <span className="cell-null">—</span>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        <p
          style={{
            fontSize: 13,
            color: "var(--text-3)",
            margin: "12px 0 0",
            lineHeight: 1.6,
            maxWidth: "80ch",
          }}
        >
          {cohortMethodNote(usable.method, usable.samples_per_window, usable.position)} These are
          measurements against a baseline, not claims about cause.
          {usable.weighted_retention_trusts_merkl &&
            " The aggregate is weighted by Merkl's reward amounts."}
        </p>
      </div>
    </div>
  );
}

function horizonHours(report: { retention_horizon_seconds: number }): number {
  return Math.round(report.retention_horizon_seconds / 3600);
}
