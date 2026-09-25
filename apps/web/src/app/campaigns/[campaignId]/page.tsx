import Link from "next/link";
import { notFound } from "next/navigation";
import { api, ApiUnavailable } from "@/lib/api";
import { METRIC_KEYS, type RunDetail, type RunSummary } from "@/lib/types";
import {
  chainName,
  healthFactor,
  percent,
  shortHash,
  usd,
  utcDate,
  venueLabel,
  windowDays,
} from "@/lib/format";
import { liquidationExposure, tallyBands, BANDS } from "@/lib/behavior";
import { TopBar } from "@/components/shell/TopBar";
import { Metric, MetricFromRow, MetricGroup } from "@/components/ui/Metric";
import { Insight, InsightList, N } from "@/components/ui/Insight";
import {
  ChartCard,
  Chip,
  EmptyState,
  Note,
  PageHeader,
  Section,
} from "@/components/ui/Card";
import { ConcentrationCurve } from "@/components/charts/ConcentrationCurve";
import { LeverageScatter } from "@/components/charts/LeverageScatter";
import { Distribution } from "@/components/charts/Distribution";
import { CompositionBar } from "@/components/charts/CompositionBar";
import { Refusals } from "@/components/ui/Refusals";
import { RecipientTable } from "@/components/tables/RecipientTable";
import { WindowStrip } from "@/components/charts/WindowStrip";

export const dynamic = "force-dynamic";

const THIN = 1.05;

export default async function CampaignAnalysis({
  params,
}: {
  params: Promise<{ campaignId: string }>;
}) {
  const { campaignId } = await params;
  const id = decodeURIComponent(campaignId);

  let runs: RunSummary[];
  let cohorts;
  try {
    [runs, cohorts] = await Promise.all([
      api.runs({ campaign: id }),
      api.cohorts(id),
    ]);
  } catch (error) {
    if (error instanceof ApiUnavailable) notFound();
    throw error;
  }
  if (!runs.length) notFound();

  let run: RunDetail;
  try {
    run = await api.run(runs[0].run_id);
  } catch {
    notFound();
  }

  const { campaign, coverage, concentration, risk, composition, pins } = run;
  const cost = run.metrics[METRIC_KEYS.cost];
  const spend = run.metrics[METRIC_KEYS.spend];
  const capital = run.metrics[METRIC_KEYS.capital];
  const advertised = campaign.advertised_apr;
  const days = windowDays(pins.window.start, pins.window.end);

  const costMultiple =
    cost && advertised && Number(advertised) > 0
      ? (Number(cost.value) * 100) / Number(advertised)
      : null;

  const capitalPerDollar =
    spend && capital && Number(spend.value) > 0
      ? Number(capital.value) / Number(spend.value)
      : null;

  const bands = tallyBands(run.recipients);
  const exposure = liquidationExposure(run.recipients, THIN);

  const leverageValues = run.recipients
    .filter((row) => row.leverage != null)
    .map((row) => Number(row.leverage))
    .filter((value) => Number.isFinite(value));

  const healthValues = run.recipients
    .filter((row) => row.health_factor != null)
    .map((row) => Number(row.health_factor))
    .filter((value) => Number.isFinite(value));

  return (
    <>
      <TopBar
        crumbs={[
          { label: "Campaigns", href: "/campaigns" },
          { label: campaign.name },
        ]}
        right={
          <>
            <Chip>{chainName(pins.compute_chain_id)}</Chip>
            <Chip tone={campaign.finality === "final" ? "ok" : "warn"}>
              {campaign.finality}
            </Chip>
            <Chip
              tone={run.integrity.hash_matches ? "ok" : "risk"}
              title="The report hash is recomputed on every read and compared against the sealed one."
            >
              {run.integrity.hash_matches ? "Seal intact" : "Seal broken"}
            </Chip>
          </>
        }
      />

      <div className="content stagger">
        <PageHeader
          eyebrow={`${venueLabel(campaign.kind)} · ${utcDate(
            pins.window.start,
          )} → ${utcDate(pins.window.end)} · ${days}d window`}
          title={campaign.name}
          sub={
            <>
              {runs.length} sealed reading{runs.length === 1 ? "" : "s"} of this
              campaign.{" "}
              {campaign.eligibility_gated &&
                "An eligibility hook gates who can earn, so derived positions are a lower bound. "}
              {campaign.forwarding_enabled &&
                "Rewards can be forwarded, so some recipients hold no readable position."}
            </>
          }
        />

        {/* The verdict: what the money bought, in one line of arithmetic. */}
        <Section
          title="The reading"
          note="Spend, the capital behind it, and what that makes the campaign cost."
        >
          <MetricGroup>
            <MetricFromRow
              label="Incentive spend"
              row={spend}
              format={usd}
              lead
              context={
                campaign.reward_token
                  ? `annualized, paid in ${campaign.reward_token}`
                  : "annualized"
              }
              withheldNote="Emission could not be established for this window."
            />
            <MetricFromRow
              label="Independent capital"
              row={capital}
              format={usd}
              context={
                capitalPerDollar ? (
                  <>
                    <strong>$1 of incentive → ${capitalPerDollar.toFixed(2)}</strong>{" "}
                    of equity
                  </>
                ) : (
                  "equity behind the rewarded positions"
                )
              }
              withheldNote="No equity could be attributed to the rewarded positions."
            />
            <MetricFromRow
              label="Effective cost of capital"
              row={cost}
              format={(value) => percent(value, 2)}
              context={
                costMultiple ? (
                  <>
                    advertised {Number(advertised).toFixed(2)}% —{" "}
                    <strong>{costMultiple.toFixed(1)}× the quoted rate</strong>
                  </>
                ) : advertised ? (
                  `advertised ${Number(advertised).toFixed(2)}%`
                ) : undefined
              }
              withheldNote={`Coverage is ${percent(
                coverage.reward_share_measured,
                1,
              )} — below the 50% floor, so this ratio would describe the tail rather than the program.`}
            />
            <Metric
              label="Reward coverage"
              value={percent(coverage.reward_share_measured, 1)}
              context={
                <>
                  positions read for{" "}
                  <strong>
                    {coverage.recipients_measured} of {coverage.recipients_total}
                  </strong>{" "}
                  recipients
                </>
              }
            />
          </MetricGroup>
        </Section>

        {/* Capital quality — the product's central claim. */}
        <Section
          title="What kind of capital was it?"
          note="A position financed by debt is balance-sheet expansion, not capital formation. The distinction is what a renewal decision turns on."
        >
          {composition ? (
            <div className="grid-2">
              <ChartCard
                title="Capital composition"
                question="How much of the headline position did the holders actually fund?"
                footer={
                  <>
                    Equity is an upper bound — it may itself be borrowed
                    somewhere this read cannot see — so the debt-financed share
                    is a lower one. The real recursion can only be greater.
                  </>
                }
              >
                <CompositionBar composition={composition} />
                <div style={{ marginTop: 18 }}>
                  <MetricGroup>
                    <Metric
                      label="Expansion multiple"
                      value={
                        composition.expansion_multiple
                          ? `${Number(composition.expansion_multiple).toFixed(2)}×`
                          : "—"
                      }
                      bound={composition.borrowed_bound}
                      context="$1 of equity presents as this much position"
                    />
                    <Metric
                      label="Debt-financed"
                      value={percent(composition.borrowed_share, 1)}
                      bound={composition.borrowed_bound}
                      context={`${usd(composition.borrowed)} of ${usd(
                        composition.gross,
                      )}`}
                    />
                  </MetricGroup>
                </div>
              </ChartCard>

              <ChartCard
                title="Behavior of the rewarded cohort"
                question="What did the recipients do with the position?"
                footer="Bands are read from leverage at the sampled blocks. Unread is not unlevered — a forwarded reward has no position at the recipient's own address."
              >
                <table className="dt" style={{ fontSize: 12.5 }}>
                  <thead>
                    <tr>
                      <th scope="col">Band</th>
                      <th scope="col">Addresses</th>
                      <th scope="col">Reward share</th>
                      <th scope="col">Equity</th>
                    </tr>
                  </thead>
                  <tbody>
                    {bands.map((band) => (
                      <tr key={band.kind}>
                        <td style={{ textAlign: "left" }}>
                          <span title={BANDS[band.kind].meaning}>
                            {BANDS[band.kind].label}
                          </span>
                        </td>
                        <td>{band.recipients}</td>
                        <td>{percent(String(band.rewardShare), 1)}</td>
                        <td>
                          {band.capital > 0 ? (
                            usd(String(band.capital))
                          ) : (
                            <span className="cell-null">—</span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </ChartCard>
            </div>
          ) : (
            <EmptyState title="Capital composition is withheld">
              <p className="empty-body">
                Positions were read for recipients holding{" "}
                {percent(coverage.reward_share_measured, 1)} of the rewards,
                below the 50% floor this product publishes against. A
                composition from that sample would describe the readable tail,
                not the program.
              </p>
            </EmptyState>
          )}
        </Section>

        {/* Baseline → Campaign → Post */}
        <Section
          title="Before, during, after"
          note="Whether the campaign created durable capital or rented it temporarily."
        >
          <WindowStrip
            campaignWindow={pins.window}
            cohorts={cohorts}
            campaignId={campaign.campaign_id}
          />
        </Section>

        <Section
          title="Who responded"
          note="Concentration is computed from Merkl's published rewards, so it describes that distribution and does not verify it."
        >
          <div className="grid-2">
            <ChartCard
              title="Reward concentration"
              question="How few addresses does this program actually pay?"
              footer={
                concentration ? (
                  <>
                    HHI {Number(concentration.hhi).toFixed(3)} ·{" "}
                    {concentration.recipients_to_half} of{" "}
                    {concentration.recipients.toLocaleString("en-US")}{" "}
                    {concentration.recipients_to_half === 1
                      ? "address holds"
                      : "addresses hold"}{" "}
                    half the rewards · top {concentration.top_n} hold{" "}
                    {percent(concentration.top_n_share, 1)}
                  </>
                ) : undefined
              }
            >
              <ConcentrationCurve recipients={run.recipients} />
            </ChartCard>

            <ChartCard
              title="Rewards against leverage"
              question="Is the money going to the positions carrying least of their own capital?"
              footer="Each mark is one measured recipient, sized by the independent capital behind it."
            >
              {leverageValues.length > 1 ? (
                <LeverageScatter recipients={run.recipients} thinThreshold={THIN} />
              ) : (
                <p className="card-question">
                  Fewer than two recipients had a readable leverage figure, so
                  there is no relationship to plot.
                </p>
              )}
            </ChartCard>
          </div>
        </Section>

        <Section
          title="Liquidation exposure"
          note="A health factor describes a balance sheet at the sampled block. Nothing here models price."
        >
          <div className="grid-2">
            <ChartCard
              title="Health factor distribution"
              question="Is the cohort clustered against the liquidation boundary or clear of it?"
              footer={
                exposure.medianBuffer != null ? (
                  <>
                    Median liquidation buffer{" "}
                    {exposure.medianBuffer.toFixed(1)}% · {exposure.thin} of{" "}
                    {exposure.measured} measured positions below {THIN}, holding{" "}
                    {percent(String(exposure.thinRewardShare), 1)} of the
                    measured reward weight
                  </>
                ) : undefined
              }
            >
              {healthValues.length > 1 ? (
                <Distribution
                  values={healthValues}
                  threshold={THIN}
                  clampMax={3}
                  bins={20}
                />
              ) : (
                <p className="card-question">
                  No measured recipient reported a health factor. Absence is not
                  safety — a venue-scoped reader does not expose one.
                </p>
              )}
            </ChartCard>

            <ChartCard
              title="Leverage distribution"
              question="How hard is the cohort looping?"
              footer="Leverage is gross divided by equity, read account-wide. It is a property of the address, not of the campaign position alone."
            >
              {leverageValues.length > 1 ? (
                <Distribution
                  values={leverageValues}
                  bins={18}
                  unit="×"
                  clampMax={15}
                />
              ) : (
                <p className="card-question">
                  Fewer than two readable leverage figures.
                </p>
              )}
            </ChartCard>
          </div>
        </Section>

        <Section
          title="What changed"
          note="The findings this reading supports, with the rows behind each."
        >
          <div className="card">
            <InsightList>
              {composition && (
                <Insight
                  kind="Capital quality"
                  claim={
                    <>
                      <N>{percent(composition.borrowed_share, 1)}</N> of the
                      measured position is financed by debt — {usd(composition.borrowed)}{" "}
                      of {usd(composition.gross)}.
                    </>
                  }
                  evidence={`One dollar of equity presents as ${Number(
                    composition.expansion_multiple ?? 0,
                  ).toFixed(2)} dollars of position, across ${
                    composition.recipients
                  } measured recipients.`}
                />
              )}
              {composition?.equity_at_risk_share && (
                <Insight
                  kind="Risk"
                  claim={
                    <>
                      <N>{percent(composition.equity_at_risk_share, 1)}</N> of
                      the measured equity sits in positions below a {THIN}{" "}
                      health factor.
                    </>
                  }
                  evidence={`${usd(
                    composition.equity_at_risk,
                  )} of equity, lowest health factor ${healthFactor(
                    risk?.min_health_factor ?? null,
                  )}. A small adverse move reaches it all at once.`}
                />
              )}
              {concentration && (
                <Insight
                  kind="Concentration"
                  claim={
                    <>
                      <N>{concentration.recipients_to_half}</N>{" "}
                      {concentration.recipients_to_half === 1
                        ? "address holds"
                        : "addresses hold"}{" "}
                      half the rewards, out of{" "}
                      <N>{concentration.recipients.toLocaleString("en-US")}</N>.
                    </>
                  }
                  evidence={`HHI ${Number(concentration.hhi).toFixed(
                    3,
                  )}. The top ${concentration.top_n} hold ${percent(
                    concentration.top_n_share,
                    1,
                  )}.`}
                />
              )}
            </InsightList>
          </div>
        </Section>

        <Section
          title="Recipients"
          note={`${run.recipients.length} rewarded addresses, aggregated per recipient rather than per reward row. Expand a row for its full reading.`}
        >
          <RecipientTable recipients={run.recipients} thinThreshold={THIN} />
        </Section>

        {run.refusals.length > 0 && (
          <Section
            title="What this reading withholds"
            note={`${run.refusals.length} campaign-level refusal${
              run.refusals.length === 1 ? "" : "s"
            }.`}
          >
            <div className="card">
              <div className="card-body">
                <Refusals refusals={run.refusals} />
              </div>
            </div>
          </Section>
        )}

        <Section title="How to reproduce this reading">
          <Note>
            Run <span className="code">{shortHash(run.run_id)}</span>, sealed to{" "}
            <span className="code">{shortHash(run.output_hash)}</span>, hash
            recomputed on read and{" "}
            {run.integrity.hash_matches ? "matching" : "NOT matching"}. Window{" "}
            {utcDate(pins.window.start)} → {utcDate(pins.window.end)}, chain
            state at {pins.state_blocks.length} pinned block
            {pins.state_blocks.length === 1 ? "" : "s"}, {pins.merkl_snapshots.length}{" "}
            Merkl snapshot{pins.merkl_snapshots.length === 1 ? "" : "s"}.{" "}
            {runs.length > 1 && (
              <Link
                href={`/campaigns/${encodeURIComponent(campaign.campaign_id)}/history`}
                style={{ color: "var(--data)" }}
              >
                Compare all {runs.length} readings →
              </Link>
            )}
          </Note>
        </Section>
      </div>
    </>
  );
}
