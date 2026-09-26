import Link from "next/link";
import type { AnalysisWindow, CohortResponse } from "@/features/incentives/lib/types";
import { percent, usd, utcDate } from "@/features/incentives/lib/format";
import { DATA } from "./primitives";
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
  const usable = cohorts.runs.find((run) => run.retention_is_final);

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

  const phases = [
    { label: "Baseline", key: "baseline" as const },
    { label: "Campaign", key: "during" as const },
    { label: "Post", key: "post" as const },
  ];

  // Reward-weighted cohort totals across the three windows.
  const totals = phases.map((phase) => {
    const sum = usable.recipients.reduce(
      (acc, recipient) => acc + (Number(recipient.balance[phase.key]) || 0),
      0,
    );
    return { ...phase, value: sum };
  });
  const peak = Math.max(...totals.map((t) => t.value), 1);

  return (
    <div className="card">
      <div className="card-body">
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(3, 1fr)",
            gap: 12,
            alignItems: "end",
            height: 150,
          }}
        >
          {totals.map((phase) => (
            <div key={phase.label} style={{ textAlign: "center" }}>
              <div
                className="num"
                style={{ fontSize: 13, fontWeight: 600, marginBottom: 6 }}
              >
                {usd(String(phase.value))}
              </div>
              <div
                style={{
                  height: Math.max((phase.value / peak) * 96, 3),
                  background: DATA,
                  borderRadius: "3px 3px 0 0",
                  opacity: phase.key === "post" ? 0.55 : 0.85,
                }}
              />
              <div
                style={{
                  fontSize: 11,
                  color: "var(--text-3)",
                  marginTop: 6,
                  paddingTop: 6,
                  borderTop: "1px solid var(--border)",
                }}
              >
                {phase.label}
              </div>
            </div>
          ))}
        </div>

        <div style={{ marginTop: 16, display: "flex", gap: 24, flexWrap: "wrap" }}>
          {usable.weighted_retention && (
            <div>
              <div style={{ fontSize: 11, color: "var(--text-3)" }}>
                Reward-weighted retention
              </div>
              <div
                className="num"
                style={{ fontSize: 20, fontWeight: 600, letterSpacing: "-0.02em" }}
              >
                {percent(usable.weighted_retention, 1)}
              </div>
            </div>
          )}
          <div>
            <div style={{ fontSize: 11, color: "var(--text-3)" }}>
              Absent before the campaign
            </div>
            <div
              className="num"
              style={{ fontSize: 20, fontWeight: 600, letterSpacing: "-0.02em" }}
            >
              {usable.absent_in_baseline} of {usable.recipients_measured}
            </div>
          </div>
        </div>

        <p
          style={{
            fontSize: 11.5,
            color: "var(--text-3)",
            margin: "12px 0 0",
            lineHeight: 1.6,
            maxWidth: "74ch",
          }}
        >
          These are measurements against a baseline, not claims about cause.
          Nothing here controls for what else happened in those intervals.
          {usable.weighted_retention_trusts_merkl &&
            " The aggregate is weighted by Merkl's reward amounts, so it describes that distribution and does not verify it."}
        </p>
      </div>
    </div>
  );
}
