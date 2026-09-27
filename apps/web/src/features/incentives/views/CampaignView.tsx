import { METRIC_KEYS, type CohortResponse, type RunDetail, type RunSummary } from "@/features/incentives/lib/types";
import {
  chainName,
  healthFactor,
  percent,
  usd,
  utcDate,
  venueLabel,
  windowDays,
} from "@/features/incentives/lib/format";
import { liquidationExposure, tallyBands, BANDS } from "@/features/incentives/lib/behavior";
import { TopBar, type Crumb } from "@/features/incentives/components/shell/TopBar";
import { Metric, MetricFromRow, MetricGroup } from "@/features/incentives/components/ui/Metric";
import { Insight, InsightList, N } from "@/features/incentives/components/ui/Insight";
import {
  ChartCard,
  Chip,
  EmptyState,
  PageHeader,
  Section,
} from "@/features/incentives/components/ui/Card";
import { ConcentrationCurve } from "@/features/incentives/components/charts/ConcentrationCurve";
import { LeverageScatter } from "@/features/incentives/components/charts/LeverageScatter";
import { Distribution } from "@/features/incentives/components/charts/Distribution";
import { CompositionBar } from "@/features/incentives/components/charts/CompositionBar";
import { Refusals } from "@/features/incentives/components/ui/Refusals";
import { RecipientTable } from "@/features/incentives/components/tables/RecipientTable";
import { WindowStrip } from "@/features/incentives/components/charts/WindowStrip";

const THIN = 1.05;

/**
 * One campaign's latest sealed reading, rendered.
 *
 * Shared by the operator explorer (`/incentives/campaigns/[id]`) and a
 * program's drill-down (`<program>.paralens.ai/campaigns/[id]`). Only the
 * audience differs: operators see the CLI that would produce a missing
 * measurement, sponsors see only what exists.
 */
export function CampaignView({
  runs,
  run,
  cohorts,
  crumbs,
  audience,
}: {
  /** Every stored run of this campaign, newest first. */
  runs: RunSummary[];
  /** The full artifact of `runs[0]`. */
  run: RunDetail;
  cohorts: CohortResponse;
  crumbs: Crumb[];
  audience: "operator" | "sponsor";
}) {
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

  // The reciprocal of the published cost, so the two can never disagree. Cost
  // scales spend by coverage to match the measured cohort; dividing capital by
  // the unscaled spend described a different population.
  const capitalPerDollar =
    cost && Number(cost.value) > 0 ? 1 / Number(cost.value) : null;

  const bands = tallyBands(run.recipients);
  // The sealed risk block is the one figure both this page and the program
  // overview read; recomputing it here divided by all rewards rather than the
  // measured ones and disagreed with the overview.
  const exposure = liquidationExposure(run.recipients, THIN);
  const thinShare = risk?.thin_reward_share ?? String(exposure.thinRewardShare);
  const thinCount = risk?.thin ?? exposure.thin;
  const thinMeasured = risk?.measured ?? exposure.measured;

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
        crumbs={[...crumbs, { label: campaign.name }]}
        right={
          <>
            <Chip>{chainName(pins.compute_chain_id)}</Chip>
            <Chip tone={campaign.finality === "final" ? "ok" : "warn"}>
              {campaign.finality === "final" ? "Completed window" : "Window in progress"}
            </Chip>
            {audience === "operator" && (
              <Chip
                tone={run.integrity.hash_matches ? "ok" : "risk"}
                title="The report hash is recomputed on every read and compared against the sealed one."
              >
                {run.integrity.hash_matches ? "Seal intact" : "Seal broken"}
              </Chip>
            )}
          </>
        }
      />

      <div className="content">
        <PageHeader
          eyebrow={`${venueLabel(campaign.kind)} · ${utcDate(
            pins.window.start,
          )} → ${utcDate(pins.window.end)} · ${days}d window`}
          title={campaign.name}
          sub={
            <>
              {audience === "operator" &&
                `${runs.length} sealed reading${runs.length === 1 ? "" : "s"} of this campaign. `}
              {campaign.eligibility_gated &&
                "Only eligible addresses can earn, so measured positions are a lower bound. "}
              {campaign.forwarding_enabled &&
                "Rewards can be forwarded, so some recipients hold no readable position."}
            </>
          }
        />

        {/* The verdict: what the money bought, in one line of arithmetic. */}
        <Section
          title="At a glance"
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
              label="Measured equity"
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
                    {composition.cost_per_position && (
                      <Metric
                        label="Cost per dollar of position"
                        value={percent(composition.cost_per_position, 2)}
                        bound={composition.cost_per_position_bound ?? "unknown"}
                        context="the same spend over the gross position, not the equity"
                      />
                    )}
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
                <div className="table-scroll">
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
                </div>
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
            operator={audience === "operator"}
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
                    {exposure.medianBuffer.toFixed(1)}% · {thinCount} of{" "}
                    {thinMeasured} measured positions below {THIN}, holding{" "}
                    {percent(thinShare, 1)} of the measured reward weight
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
          title="Key findings"
          note="What the figures above add up to."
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
                  )}. A small move in collateral price against debt reaches it all at once — for a stablecoin loop, a depeg rather than a market move.`}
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
          note={`${run.recipients.length} rewarded addresses. Expand a row for the full position.`}
        >
          <RecipientTable recipients={run.recipients} thinThreshold={THIN} />
        </Section>

        {run.refusals.length > 0 && (
          <Section
            title="What this report does not measure"
            note={`${run.refusals.length} figure${
              run.refusals.length === 1 ? " is" : "s are"
            } withheld rather than estimated, with the reason for each.`}
          >
            <div className="card">
              <div className="card-body">
                <Refusals refusals={run.refusals} showDetails={audience === "operator"} />
              </div>
            </div>
          </Section>
        )}

      </div>
    </>
  );
}
