import Link from "next/link";
import { api, ApiUnavailable } from "@/features/incentives/lib/api";
import type { CampaignGroup } from "@/features/incentives/lib/types";
import { boundPrefix, percent, utcDate } from "@/features/incentives/lib/format";
import { TopBar } from "@/features/incentives/components/shell/TopBar";
import { EmptyState, Note, PageHeader, Section } from "@/features/incentives/components/ui/Card";

export const dynamic = "force-dynamic";

export default async function CohortsPage() {
  let groups: CampaignGroup[];
  try {
    groups = await api.campaigns();
  } catch (error) {
    const detail = error instanceof ApiUnavailable ? error.detail : String(error);
    return (
      <>
        <TopBar crumbs={[{ label: "Persistence" }]} />
        <div className="content">
          <EmptyState title="The run store is not answering">
            <p className="empty-body">{detail}</p>
          </EmptyState>
        </div>
      </>
    );
  }

  // One request for every campaign's cohort availability. Asking per campaign
  // meant re-scanning the whole store once per campaign to answer a question
  // about all of them.
  let byCampaign: Record<string, Awaited<ReturnType<typeof api.cohorts>>> = {};
  try {
    byCampaign = await api.allCohorts();
  } catch {
    byCampaign = {};
  }
  const withRuns = groups
    .map((group) => ({ group, cohorts: byCampaign[group.campaign_id] }))
    .filter((entry) => entry.cohorts && entry.cohorts.runs.length > 0);

  return (
    <>
      <TopBar crumbs={[{ label: "Persistence" }]} />
      <div className="content">
        <PageHeader
          eyebrow="Baseline → campaign → post"
          title="Did the capital stay?"
          sub="The measurement that separates capital a campaign created from capital it rented for the duration of the rewards."
        />

        {withRuns.length === 0 ? (
          <>
            <EmptyState title="No campaign has a measurable post-incentive window yet">
              <p className="empty-body">
                Retention is read <strong>48 hours after a campaign ends</strong>.
                Every one of the {groups.length} campaigns in the store has an
                analysis window that runs to the current chain tip — so the post
                window is zero-length, and a retained-capital figure computed over
                it would move with every block.
              </p>
              <p className="empty-body">
                This page stays empty rather than showing a flat line or a
                projection. A campaign that has not ended has not retained
                anything yet, and drawing a curve would assert exactly what the
                measurement cannot support.
              </p>
            </EmptyState>

            <Section
              title="What it takes to fill this page"
              note="Two conditions, both outside the reader's control."
            >
              <div className="grid-2">
                <div className="card">
                  <div className="card-body">
                    <p
                      style={{
                        fontSize: 12.5,
                        fontWeight: 600,
                        margin: "0 0 6px",
                      }}
                    >
                      1. The campaign has to end
                    </p>
                    <p
                      style={{
                        fontSize: 12,
                        color: "var(--text-2)",
                        margin: 0,
                        lineHeight: 1.6,
                      }}
                    >
                      Plus the 48-hour horizon. The earliest window end in the
                      store is{" "}
                      {utcDate(
                        Math.min(...groups.map((g) => g.latest.window.end)),
                      )}
                      , and all of them are clamped to the chain tip.
                    </p>
                  </div>
                </div>
                <div className="card">
                  <div className="card-body">
                    <p
                      style={{
                        fontSize: 12.5,
                        fontWeight: 600,
                        margin: "0 0 6px",
                      }}
                    >
                      2. A cohort run has to be produced
                    </p>
                    <p
                      style={{
                        fontSize: 12,
                        color: "var(--text-2)",
                        margin: 0,
                        lineHeight: 1.6,
                      }}
                    >
                      <span className="code">incentives cohort --campaign …</span>{" "}
                      measures each recipient across all three windows. Token-holding
                      campaigns are rebuilt from transfer logs and anchored against
                      independent chain reads; Aave supply and Morpho collateral,
                      supply and borrow positions are read on chain at evenly spaced
                      points in each window.
                    </p>
                  </div>
                </div>
              </div>
            </Section>

            <Section title="Why this is the metric that matters">
              <Note>
                Cost per dollar of <em>independent</em> capital is a better unit
                than cost per dollar of TVL. Cost per dollar of{" "}
                <strong>retained</strong> independent capital is better still —
                it is the only one that distinguishes a campaign that acquired
                capital from one that rented it. Until a post window exists, this
                product reports the first two and says plainly that it cannot
                report the third.
              </Note>
            </Section>
          </>
        ) : (
          <Section title="Campaigns with a cohort reading">
            <div className="grid-2">
              {withRuns.map((entry) => (
                <div className="card" key={entry.group.campaign_id}>
                  <div className="card-body">
                    <Link
                      href={`/incentives/campaigns/${encodeURIComponent(entry.group.campaign_id)}`}
                    >
                      {entry.group.name}
                    </Link>
                    <p
                      style={{
                        fontSize: 12,
                        color: "var(--text-3)",
                        margin: "6px 0 0",
                      }}
                    >
                      {entry.cohorts!.runs.length} cohort run
                      {entry.cohorts!.runs.length === 1 ? "" : "s"}
                      {entry.cohorts!.unavailable_because
                        ? ` · ${entry.cohorts!.unavailable_because}`
                        : ""}
                    </p>
                    {(() => {
                      const cited = entry.cohorts!.runs.find(
                        (run) =>
                          run.retention_is_final &&
                          run.recipients_measured > 0 &&
                          run.weighted_retention,
                      );
                      if (!cited?.weighted_retention) return null;
                      const continued = (cited.concurrent_incentives ?? []).some(
                        (item) => item.window === "post",
                      );
                      return (
                        <p style={{ fontSize: 14, margin: "8px 0 0" }}>
                          <span className="num" style={{ fontWeight: 600 }}>
                            <span className="bound-mark">
                              {boundPrefix(cited.weighted_retention_bound ?? "exact")}
                            </span>
                            {percent(cited.weighted_retention, 1)}
                          </span>{" "}
                          retained
                          {continued && (
                            <span style={{ color: "var(--text-3)" }}>
                              {" "}
                              · incentives continued through the post window
                            </span>
                          )}
                        </p>
                      );
                    })()}
                  </div>
                </div>
              ))}
            </div>
          </Section>
        )}
      </div>
    </>
  );
}
