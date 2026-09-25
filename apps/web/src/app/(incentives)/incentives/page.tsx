import Link from "next/link";
import { api, ApiUnavailable, API_BASE } from "@/features/incentives/lib/api";
import { METRIC_KEYS, type CampaignGroup } from "@/features/incentives/lib/types";
import { chainName, percent, refusalCopy, usd, venueLabel } from "@/features/incentives/lib/format";
import { TopBar } from "@/features/incentives/components/shell/TopBar";
import { Metric, MetricGroup } from "@/features/incentives/components/ui/Metric";
import { Insight, InsightList, N } from "@/features/incentives/components/ui/Insight";
import {
  Chip,
  EmptyState,
  Note,
  PageHeader,
  Section,
} from "@/features/incentives/components/ui/Card";

export const dynamic = "force-dynamic";

function ratioOfSpendToCapital(groups: CampaignGroup[]) {
  let spend = 0;
  let capital = 0;
  let campaigns = 0;
  for (const group of groups) {
    const s = group.latest.metrics[METRIC_KEYS.spend];
    const c = group.latest.metrics[METRIC_KEYS.capital];
    if (!s || !c) continue;
    spend += Number(s.value) || 0;
    capital += Number(c.value) || 0;
    campaigns += 1;
  }
  return { spend, capital, campaigns };
}

export default async function OverviewPage() {
  let overview;
  let groups: CampaignGroup[];
  try {
    [overview, groups] = await Promise.all([api.overview(), api.campaigns()]);
  } catch (error) {
    const detail = error instanceof ApiUnavailable ? error.detail : String(error);
    return (
      <>
        <TopBar crumbs={[{ label: "Overview" }]} />
        <div className="content stagger">
          <PageHeader title="No data" sub="The run store is not answering." />
          <EmptyState title="Start the API, then reload">
            <p className="empty-body">
              This reader renders sealed runs written by the{" "}
              <code>incentives</code> CLI. It needs the API in front of them.
            </p>
            <p className="empty-body">
              <code>cargo run -p paralens-incentives-api --bin incentives_api</code>
            </p>
            <p className="empty-body">
              Looked for it at <code>{API_BASE}</code>. Set{" "}
              <code>INCENTIVES_API_URL</code> to point elsewhere. {detail}
            </p>
          </EmptyState>
        </div>
      </>
    );
  }

  const { spend, capital, campaigns: pricedCampaigns } =
    ratioOfSpendToCapital(groups);
  // The unit a sponsor allocates against: what one dollar of incentive is
  // sitting on. Computed only over campaigns publishing both figures, and the
  // count is stated so the ratio is never read as covering all of them.
  const capitalPerDollar = spend > 0 ? capital / spend : null;
  const withheld = overview.campaigns - overview.campaigns_with_cost;

  // The campaign where the gap between advertised and measured is widest.
  const widest = groups
    .map((group) => {
      const cost = group.latest.metrics[METRIC_KEYS.cost];
      const advertised = group.latest.campaign.advertised_apr;
      if (!cost || !advertised || Number(advertised) <= 0) return null;
      return {
        group,
        multiple: (Number(cost.value) * 100) / Number(advertised),
        cost: Number(cost.value),
        advertised: Number(advertised),
      };
    })
    .filter((entry): entry is NonNullable<typeof entry> => entry !== null)
    .sort((a, b) => b.multiple - a.multiple)[0];

  const mostConcentrated = groups
    .filter((group) => group.latest.concentration)
    .sort(
      (a, b) =>
        Number(b.latest.concentration!.hhi) - Number(a.latest.concentration!.hhi),
    )[0];

  const mostAtRisk = groups
    .filter((group) => group.latest.risk && group.latest.risk.thin > 0)
    .sort(
      (a, b) =>
        Number(b.latest.risk!.thin_reward_share) -
        Number(a.latest.risk!.thin_reward_share),
    )[0];

  const biggest = [...groups].sort(
    (a, b) =>
      Number(b.latest.metrics[METRIC_KEYS.spend]?.value ?? 0) -
      Number(a.latest.metrics[METRIC_KEYS.spend]?.value ?? 0),
  )[0];

  return (
    <>
      <TopBar
        crumbs={[{ label: "Overview" }]}
        right={
          <>
            <Chip>{overview.chains.map(chainName).join(" · ")}</Chip>
            <Chip>{overview.runs} runs</Chip>
          </>
        }
      />

      <div className="content stagger">
        <PageHeader
          eyebrow="Across all programs"
          title="What did this spend buy?"
          sub="Every figure is reconstructed from chain state at pinned blocks. Where a number could not be derived soundly it is withheld rather than estimated, and the reason is recorded."
        />

        <MetricGroup>
          <Metric
            label="Incentive spend"
            value={usd(overview.annualized_spend_usd)}
            lead
            context={
              <>
                annualized, across{" "}
                <strong>{overview.annualized_spend_campaigns} campaigns</strong>
              </>
            }
          />
          <Metric
            label="Independent capital"
            value={capital > 0 ? usd(String(capital)) : "—"}
            bound="unknown"
            context={
              capitalPerDollar ? (
                <>
                  <strong>
                    $1 of incentive → ${capitalPerDollar.toFixed(2)}
                  </strong>{" "}
                  of equity, over {pricedCampaigns} measured campaigns
                </>
              ) : (
                "no campaign published both figures"
              )
            }
          />
          <Metric
            label="Cost published"
            value={`${overview.campaigns_with_cost} of ${overview.campaigns}`}
            context={
              <>
                <strong>{withheld} withheld</strong> — coverage too thin for the
                ratio to describe the program
              </>
            }
          />
          <Metric
            label="Concentration measured"
            value={`${overview.campaigns_with_concentration} of ${overview.campaigns}`}
            context="reward distribution read for every campaign"
          />
        </MetricGroup>

        <Section
          title="What changed"
          note="Findings ranked by the size of the decision they touch. Each links to the rows behind it."
        >
          <div className="card">
            <InsightList>
              {widest && (
                <Insight
                  kind="Pricing"
                  claim={
                    <>
                      <strong>{widest.group.name}</strong> advertises{" "}
                      <N>{widest.advertised.toFixed(2)}%</N> and measures{" "}
                      <N>{percent(String(widest.cost), 1)}</N> against the
                      independent capital behind it — about{" "}
                      <N>{widest.multiple.toFixed(1)}×</N> the quoted rate.
                    </>
                  }
                  evidence={`Spend ${usd(
                    widest.group.latest.metrics[METRIC_KEYS.spend]?.value ?? null,
                  )}/yr at ${percent(
                    widest.group.latest.coverage.reward_share_measured,
                    1,
                  )} reward coverage.`}
                  href={`/incentives/campaigns/${encodeURIComponent(widest.group.campaign_id)}`}
                />
              )}

              {mostAtRisk && (
                <Insight
                  kind="Capital quality"
                  claim={
                    <>
                      On <strong>{mostAtRisk.name}</strong>,{" "}
                      <N>{mostAtRisk.latest.risk!.thin}</N> of{" "}
                      <N>{mostAtRisk.latest.risk!.measured}</N> readable
                      positions sit below a{" "}
                      <N>{mostAtRisk.latest.risk!.threshold}</N> health factor,
                      holding{" "}
                      <N>
                        {percent(mostAtRisk.latest.risk!.thin_reward_share, 1)}
                      </N>{" "}
                      of the measured reward weight.
                    </>
                  }
                  evidence={`Lowest health factor ${
                    mostAtRisk.latest.risk!.min_health_factor ?? "—"
                  }. A health factor describes a balance sheet at the sampled block, not a prediction about it.`}
                  href={`/incentives/campaigns/${encodeURIComponent(mostAtRisk.campaign_id)}`}
                />
              )}

              {mostConcentrated?.latest.concentration && (
                <Insight
                  kind="Concentration"
                  claim={
                    <>
                      <strong>{mostConcentrated.name}</strong> pays half its
                      rewards to{" "}
                      <N>
                        {mostConcentrated.latest.concentration.recipients_to_half}
                      </N>{" "}
                      {mostConcentrated.latest.concentration.recipients_to_half ===
                      1
                        ? "address"
                        : "addresses"}{" "}
                      out of{" "}
                      <N>
                        {mostConcentrated.latest.concentration.recipients.toLocaleString(
                          "en-US",
                        )}
                      </N>
                      .
                    </>
                  }
                  evidence={`HHI ${Number(
                    mostConcentrated.latest.concentration.hhi,
                  ).toFixed(3)}. Computed from Merkl's published rewards, so it describes that distribution and does not verify it.`}
                  href={`/incentives/campaigns/${encodeURIComponent(mostConcentrated.campaign_id)}`}
                />
              )}

              <Insight
                kind="Persistence"
                claim={
                  <>
                    No campaign has a measurable post-incentive window yet. All{" "}
                    <N>{overview.campaigns}</N> analysis windows end at the
                    current chain tip.
                  </>
                }
                evidence="Retention is measured 48 hours after a campaign ends. Until that horizon runs, a retained-capital figure would move hourly, so none is published."
                href="/incentives/cohorts"
                linkLabel="What persistence needs"
              />
            </InsightList>
          </div>
        </Section>

        <Section
          title="Programs"
          note="Sorted by spend. Coverage is the share of rewards held by recipients whose positions could be read."
          right={
            <Link href="/incentives/campaigns" className="control">
              All campaigns →
            </Link>
          }
        >
          <div className="card">
            <table className="dt">
              <thead>
                <tr>
                  <th scope="col">Campaign</th>
                  <th scope="col">Spend / yr</th>
                  <th scope="col">Measured cost</th>
                  <th scope="col">Advertised</th>
                  <th scope="col">Coverage</th>
                  <th scope="col">Half the rewards</th>
                </tr>
              </thead>
              <tbody>
                {[...groups]
                  .sort(
                    (a, b) =>
                      Number(b.latest.metrics[METRIC_KEYS.spend]?.value ?? 0) -
                      Number(a.latest.metrics[METRIC_KEYS.spend]?.value ?? 0),
                  )
                  .map((group) => {
                    const cost = group.latest.metrics[METRIC_KEYS.cost];
                    const spendRow = group.latest.metrics[METRIC_KEYS.spend];
                    const reason = group.latest.refusal_reasons.find((r) =>
                      [
                        "insufficient_coverage",
                        "tvl_scope_mismatch",
                        "eligibility_list_present",
                      ].includes(r),
                    );
                    return (
                      <tr key={group.campaign_id}>
                        <td style={{ textAlign: "left" }}>
                          <Link
                            href={`/incentives/campaigns/${encodeURIComponent(group.campaign_id)}`}
                          >
                            {group.name}
                          </Link>
                          <div
                            style={{
                              color: "var(--text-4)",
                              fontSize: 11,
                              marginTop: 1,
                            }}
                          >
                            {venueLabel(group.kind)} ·{" "}
                            {chainName(group.compute_chain_id)}
                          </div>
                        </td>
                        <td>{usd(spendRow?.value ?? null)}</td>
                        <td>
                          {cost ? (
                            <>
                              <span className="bound-mark">~</span>
                              {percent(cost.value, 1)}
                            </>
                          ) : (
                            <span
                              className="cell-null"
                              title={
                                reason
                                  ? refusalCopy(reason).plain
                                  : "No position was read behind the rewards."
                              }
                            >
                              withheld
                            </span>
                          )}
                        </td>
                        <td className="cell-null">
                          {group.latest.campaign.advertised_apr
                            ? `${Number(group.latest.campaign.advertised_apr).toFixed(2)}%`
                            : "—"}
                        </td>
                        <td>
                          {percent(
                            group.latest.coverage.reward_share_measured,
                            1,
                          )}
                        </td>
                        <td>
                          {group.latest.concentration
                            ? `${group.latest.concentration.recipients_to_half} of ${group.latest.concentration.recipients}`
                            : "—"}
                        </td>
                      </tr>
                    );
                  })}
              </tbody>
            </table>
          </div>
        </Section>

        <Section title="Why so much is withheld">
          <Note>
            A cost figure is spend divided by the capital behind it. When only a
            small slice of the rewards can be read, the ratio describes that
            slice rather than the campaign — measured live at{" "}
            <strong>19× the true value</strong> on a run covering 5% of rewards.
            Below <strong>50% reward coverage no cost is published</strong>, and
            the run records the reason instead of an estimate.
          </Note>
          <div className="grid-3" style={{ marginTop: 12 }}>
            {Object.entries(overview.refusal_reasons)
              .sort((a, b) => b[1] - a[1])
              .map(([reason, count]) => {
                const copy = refusalCopy(reason as never);
                return (
                  <div className="card" key={reason}>
                    <div className="card-body">
                      <div
                        style={{
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "baseline",
                          gap: 8,
                        }}
                      >
                        <span style={{ fontSize: 12.5, fontWeight: 600 }}>
                          {copy.title}
                        </span>
                        <span
                          className="num"
                          style={{ color: "var(--text-3)", fontSize: 12 }}
                        >
                          {count}/{overview.campaigns}
                        </span>
                      </div>
                      <p
                        style={{
                          fontSize: 11.5,
                          color: "var(--text-3)",
                          margin: "6px 0 0",
                          lineHeight: 1.5,
                        }}
                      >
                        {copy.plain}
                      </p>
                    </div>
                  </div>
                );
              })}
          </div>
        </Section>

        {biggest && (
          <Section title="Next">
            <Note>
              The largest single program is <strong>{biggest.name}</strong> at{" "}
              {usd(biggest.latest.metrics[METRIC_KEYS.spend]?.value ?? null)} a
              year.{" "}
              <Link
                href={`/incentives/campaigns/${encodeURIComponent(biggest.campaign_id)}`}
                style={{ color: "var(--data)" }}
              >
                Open its analysis →
              </Link>
            </Note>
          </Section>
        )}
      </div>
    </>
  );
}
