import { api, ApiUnavailable } from "@/features/incentives/lib/api";
import { METRIC_KEYS, type CampaignGroup } from "@/features/incentives/lib/types";
import { percent, usd, venueLabel } from "@/features/incentives/lib/format";
import { BANDS, tallyBands, liquidationExposure } from "@/features/incentives/lib/behavior";
import { TopBar } from "@/features/incentives/components/shell/TopBar";
import { Metric, MetricGroup } from "@/features/incentives/components/ui/Metric";
import {
  ChartCard,
  EmptyState,
  Note,
  PageHeader,
  Section,
} from "@/features/incentives/components/ui/Card";
import { RecipientTable } from "@/features/incentives/components/tables/RecipientTable";
import { Distribution } from "@/features/incentives/components/charts/Distribution";
import { CampaignPicker } from "@/features/incentives/components/ui/CampaignPicker";

export const dynamic = "force-dynamic";

const THIN = 1.05;

export default async function RecipientsPage({
  searchParams,
}: {
  searchParams: Promise<{ campaign?: string }>;
}) {
  const { campaign: selected } = await searchParams;

  let groups: CampaignGroup[];
  try {
    groups = await api.campaigns();
  } catch (error) {
    const detail = error instanceof ApiUnavailable ? error.detail : String(error);
    return (
      <>
        <TopBar crumbs={[{ label: "Recipients" }]} />
        <div className="content stagger">
          <EmptyState title="The run store is not answering">
            <p className="empty-body">{detail}</p>
          </EmptyState>
        </div>
      </>
    );
  }

  // Recipient rows live on the run detail, so this page reads one campaign at a
  // time rather than fetching every run to build a list nobody asked for.
  const withPositions = groups.filter(
    (group) => group.latest.coverage.recipients_measured > 0,
  );
  const pick =
    withPositions.find((group) => group.campaign_id === selected) ??
    [...withPositions].sort(
      (a, b) =>
        Number(b.latest.metrics[METRIC_KEYS.spend]?.value ?? 0) -
        Number(a.latest.metrics[METRIC_KEYS.spend]?.value ?? 0),
    )[0];

  if (!pick) {
    return (
      <>
        <TopBar crumbs={[{ label: "Recipients" }]} />
        <div className="content stagger">
          <PageHeader title="Recipients" />
          <EmptyState title="No campaign has a readable position">
            <p className="empty-body">
              Every campaign in the store reports zero recipients whose chain
              state could be read, so there is no behavior to describe.
            </p>
          </EmptyState>
        </div>
      </>
    );
  }

  const run = await api.run(pick.latest.run_id);
  const bands = tallyBands(run.recipients);
  const exposure = liquidationExposure(run.recipients, THIN);
  const leverageValues = run.recipients
    .filter((row) => row.leverage != null)
    .map((row) => Number(row.leverage))
    .filter(Number.isFinite);

  const recursive = bands.find((band) => band.kind === "recursive");

  return (
    <>
      <TopBar
        crumbs={[{ label: "Recipients" }, { label: pick.name }]}
        right={
          <CampaignPicker
            groups={withPositions}
            selected={pick.campaign_id}
            basePath="/incentives/recipients"
          />
        }
      />
      <div className="content stagger">
        <PageHeader
          eyebrow={`${venueLabel(pick.kind)} · ${run.recipients.length.toLocaleString(
            "en-US",
          )} rewarded addresses`}
          title="What did the recipients actually do?"
          sub="Bands are read from leverage at the sampled blocks. They describe capital structure, not intent — and an unread position is never counted as unlevered."
        />

        <MetricGroup>
          <Metric
            label="Rewarded addresses"
            value={run.recipients.length.toLocaleString("en-US")}
            lead
            context={`${run.coverage.recipients_measured} with a readable position`}
          />
          {recursive && (
            <Metric
              label="Recursive positions"
              value={recursive.recipients}
              context={
                <>
                  holding{" "}
                  <strong>{percent(String(recursive.rewardShare), 1)}</strong> of
                  the rewards
                </>
              }
            />
          )}
          <Metric
            label="Near liquidation"
            value={`${exposure.thin} of ${exposure.measured}`}
            context={
              <>
                holding{" "}
                <strong>{percent(String(exposure.thinRewardShare), 1)}</strong> of
                measured reward weight
              </>
            }
          />
          <Metric
            label="Median liquidation buffer"
            value={
              exposure.medianBuffer != null
                ? `${exposure.medianBuffer.toFixed(1)}%`
                : "—"
            }
            context="distance to the boundary, as a share of the position"
          />
        </MetricGroup>

        <Section
          title="Behavioral bands"
          note="Weighted by reward share, because a band holding two addresses and most of the money is the program."
        >
          <div className="grid-2">
            <ChartCard
              title="Cohort by capital structure"
              question="Where is the reward weight concentrated?"
              footer="Unread is not unlevered. A forwarded reward has no position at the recipient's own address, and this product will not infer one."
            >
              <table className="dt">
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
              <div
                style={{
                  marginTop: 12,
                  fontSize: 11.5,
                  color: "var(--text-3)",
                  lineHeight: 1.6,
                }}
              >
                {bands.map((band) => (
                  <div key={band.kind} style={{ marginBottom: 5 }}>
                    <strong style={{ color: "var(--text-2)" }}>
                      {BANDS[band.kind].label}
                    </strong>{" "}
                    — {BANDS[band.kind].meaning}
                  </div>
                ))}
              </div>
            </ChartCard>

            <ChartCard
              title="Leverage distribution"
              question="Is the looping concentrated in a few addresses or across the cohort?"
              footer="Leverage is account-wide gross over equity, so it is a property of the address rather than of the campaign position alone."
            >
              {leverageValues.length > 1 ? (
                <Distribution values={leverageValues} bins={18} unit="×" clampMax={15} />
              ) : (
                <p className="card-question">
                  Fewer than two readable leverage figures in this cohort.
                </p>
              )}
            </ChartCard>
          </div>
        </Section>

        <Section
          title="Ledger"
          note="Filter by band or search an address. Expand a row for the full reading behind it."
        >
          <RecipientTable recipients={run.recipients} thinThreshold={THIN} />
        </Section>

        <Section title="What these bands cannot say">
          <Note>
            These are single-window readings. <strong>New capital</strong>,{" "}
            <strong>persistent capital</strong> and{" "}
            <strong>capital that exited after rewards ended</strong> are
            statements about three windows, and a derive run observes one. They
            appear once a cohort run exists for this campaign — which needs the
            campaign to have ended.
          </Note>
        </Section>
      </div>
    </>
  );
}
