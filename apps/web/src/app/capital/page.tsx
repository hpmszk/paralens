import Link from "next/link";
import { api, ApiUnavailable } from "@/lib/api";
import { METRIC_KEYS, type CapitalComposition, type CampaignGroup } from "@/lib/types";
import { percent, usd, venueLabel } from "@/lib/format";
import { TopBar } from "@/components/shell/TopBar";
import { Metric, MetricGroup } from "@/components/ui/Metric";
import {
  ChartCard,
  EmptyState,
  Note,
  PageHeader,
  Section,
} from "@/components/ui/Card";
import { CompositionBar } from "@/components/charts/CompositionBar";

export const dynamic = "force-dynamic";

interface Entry {
  group: CampaignGroup;
  composition: CapitalComposition;
}

export default async function CapitalPage() {
  let groups: CampaignGroup[];
  try {
    groups = await api.campaigns();
  } catch (error) {
    const detail = error instanceof ApiUnavailable ? error.detail : String(error);
    return (
      <>
        <TopBar crumbs={[{ label: "Capital" }]} />
        <div className="content">
          <EmptyState title="The run store is not answering">
            <p className="empty-body">{detail}</p>
          </EmptyState>
        </div>
      </>
    );
  }

  // Composition needs the recipient rows, which only the detail endpoint
  // carries — and only campaigns clearing the coverage floor have one at all.
  const candidates = groups.filter(
    (group) => Number(group.latest.coverage.reward_share_measured) >= 0.5,
  );
  const details = await Promise.all(
    candidates.map(async (group) => {
      try {
        const run = await api.run(group.latest.run_id);
        return run.composition ? { group, composition: run.composition } : null;
      } catch {
        return null;
      }
    }),
  );
  const entries = details.filter((entry): entry is Entry => entry !== null);

  const totalGross = entries.reduce((s, e) => s + Number(e.composition.gross), 0);
  const totalEquity = entries.reduce((s, e) => s + Number(e.composition.equity), 0);
  const totalBorrowed = totalGross - totalEquity;
  const withheld = groups.length - entries.length;

  return (
    <>
      <TopBar crumbs={[{ label: "Capital" }]} />
      <div className="content">
        <PageHeader
          eyebrow="Capital quality"
          title="What kind of capital did the spend attract?"
          sub="A position financed by debt is balance-sheet expansion, not capital formation. Both read as TVL; only one is capital the protocol acquired."
        />

        {entries.length === 0 ? (
          <EmptyState title="No campaign clears the coverage floor">
            <p className="empty-body">
              Capital composition is summed over recipients whose positions could
              be read. Below 50% of rewards covered, that sum describes the
              readable tail rather than the program, so none is published.
            </p>
          </EmptyState>
        ) : (
          <>
            <MetricGroup>
              <Metric
                label="Measured position"
                value={usd(String(totalGross))}
                lead
                context={`across ${entries.length} campaigns clearing the coverage floor`}
              />
              <Metric
                label="Independent capital"
                value={usd(String(totalEquity))}
                bound="upper"
                context={
                  <>
                    <strong>
                      {percent(String(totalEquity / totalGross), 1)}
                    </strong>{" "}
                    of the headline position
                  </>
                }
              />
              <Metric
                label="Financed by debt"
                value={usd(String(totalBorrowed))}
                bound="lower"
                context={
                  <>
                    <strong>
                      {percent(String(totalBorrowed / totalGross), 1)}
                    </strong>{" "}
                    — the recursion can only be greater
                  </>
                }
              />
              <Metric
                label="Expansion multiple"
                value={`${(totalGross / totalEquity).toFixed(2)}×`}
                bound="lower"
                context="$1 of equity presents as this much position"
              />
            </MetricGroup>

            <Section
              title="By campaign"
              note="Sorted by how much of the headline position is financed by debt."
            >
              <div className="grid-2">
                {[...entries]
                  .sort(
                    (a, b) =>
                      Number(b.composition.borrowed_share) -
                      Number(a.composition.borrowed_share),
                  )
                  .map(({ group, composition }) => (
                    <ChartCard
                      key={group.campaign_id}
                      title={group.name}
                      question={`${venueLabel(group.kind)} · ${usd(
                        group.latest.metrics[METRIC_KEYS.spend]?.value ?? null,
                      )}/yr`}
                      action={
                        <Link
                          href={`/campaigns/${encodeURIComponent(group.campaign_id)}`}
                          className="control"
                        >
                          Analyse
                        </Link>
                      }
                      footer={
                        composition.equity_at_risk_share ? (
                          <>
                            {percent(composition.equity_at_risk_share, 1)} of this
                            equity sits in positions below a 1.05 health factor.
                          </>
                        ) : (
                          <>
                            No health factor was reported for this cohort — absence
                            is not safety.
                          </>
                        )
                      }
                    >
                      <CompositionBar
                        composition={composition}
                        showLegend={false}
                      />
                      <div style={{ marginTop: 14 }}>
                        <MetricGroup>
                          <Metric
                            label="Expansion"
                            value={
                              composition.expansion_multiple
                                ? `${Number(composition.expansion_multiple).toFixed(2)}×`
                                : "—"
                            }
                            bound={composition.borrowed_bound}
                          />
                          <Metric
                            label="Recipients measured"
                            value={composition.recipients}
                          />
                        </MetricGroup>
                      </div>
                    </ChartCard>
                  ))}
              </div>
            </Section>
          </>
        )}

        <Section title="What is not here">
          <Note>
            <strong>
              {withheld} of {groups.length} campaigns publish no composition.
            </strong>{" "}
            Each is below the 50% reward-coverage floor, so the sum of readable
            positions would describe the tail rather than the program. Equity is
            an upper bound throughout — it may itself be borrowed somewhere these
            reads cannot see — which makes every debt-financed share on this page
            a lower bound.
          </Note>
        </Section>
      </div>
    </>
  );
}
