import { notFound } from "next/navigation";
import { ApiUnavailable } from "@/features/incentives/lib/api";
import { programAccess } from "@/features/incentives/lib/program-access";
import type { PlatformResponse, ProgramView, Rank } from "@/features/incentives/lib/types";
import { multiple, percent, usd, utcDate } from "@/features/incentives/lib/format";
import { MetricFromRow, MetricGroup } from "@/features/incentives/components/ui/Metric";
import { Note, PageHeader, Section } from "@/features/incentives/components/ui/Card";
import { BenchmarkChart } from "@/features/incentives/components/charts/BenchmarkChart";
import { ReadingTable } from "@/features/incentives/components/tables/ReadingTable";
import { ProgramFindings } from "@/features/incentives/views/ProgramFindings";
import { PlatformReport } from "@/features/incentives/views/PlatformReport";

export const dynamic = "force-dynamic";

function rankCopy(rank: Rank | null): string | undefined {
  if (!rank || rank.of < 2) return undefined;
  if (rank.rank === 1) return `The cheapest of ${rank.of} priced programs.`;
  if (rank.rank === rank.of) return `The most expensive of ${rank.of} priced programs.`;
  return `${rank.rank} of ${rank.of} priced programs, cheapest first.`;
}

export default async function ProgramReport({
  params,
}: {
  params: Promise<{ program: string }>;
}) {
  const { program: slug } = await params;
  const { client, base } = await programAccess(slug);

  // A key opens exactly one of the two views: the API answers 404 to a
  // sponsor key on the platform route and to a platform key on every other.
  let view: ProgramView;
  try {
    view = await client.program(slug);
  } catch (error) {
    if (!(error instanceof ApiUnavailable && error.notFound)) throw error;
    let platform: PlatformResponse;
    try {
      platform = await client.platform(slug);
    } catch (inner) {
      if (inner instanceof ApiUnavailable && inner.notFound) notFound();
      throw inner;
    }
    return <PlatformReport data={platform} />;
  }

  const { program, rollup, readings, open, benchmark } = view;
  const field = benchmark.rows.length;
  const unpriced = field - benchmark.priced;

  return (
    <div className="content">
      <PageHeader
        eyebrow={
          rollup.window
            ? `Completed windows · ${utcDate(rollup.window.start)} → ${utcDate(rollup.window.end)}`
            : "No completed window yet"
        }
        title={`${program.name}: what the incentives bought`}
        sub={
          <>
            We reconstructed {rollup.readings} completed incentive window
            {rollup.readings === 1 ? "" : "s"} for {program.name} from on-chain positions
            and compared {rollup.readings === 1 ? "it" : "them"} with the same measurement
            across {field} incentive program{field === 1 ? "" : "s"}. Each campaign is
            measured on its most recent completed window.
          </>
        }
      />

      <MetricGroup>
        <MetricFromRow
          label="Annualized spend"
          row={rollup.annualized_spend_usd ?? undefined}
          format={usd}
          lead
          context={`Across ${rollup.spend_readings} of ${rollup.readings} campaigns.`}
          withheldNote="No opportunity in this program published a spend figure."
        />
        <MetricFromRow
          label="Measured equity"
          row={rollup.independent_capital_usd ?? undefined}
          format={usd}
          context="The capital underneath the rewarded positions, net of debt."
          withheldNote={
            rollup.capital_scope_mixed
              ? "The campaigns measure capital on different bases, which cannot be summed."
              : "Too little of the reward set could be measured to report equity."
          }
        />
        <MetricFromRow
          label="Balance-sheet expansion"
          row={rollup.expansion_multiple ?? undefined}
          format={(value) => multiple(value, 2)}
          context={
            rollup.gross_usd
              ? `${usd(rollup.gross_usd)} of rewarded positions stand on that equity.`
              : undefined
          }
          withheldNote="Too little of the reward set could be measured to separate equity from debt."
        />
        <MetricFromRow
          label="Cost of capital"
          row={rollup.effective_cost_of_capital ?? undefined}
          format={(value) => percent(value, 1)}
          context={rankCopy(benchmark.program_rank) ?? "Annualized spend per dollar of measured equity."}
          withheldNote="Too little of the reward set could be measured to report a cost."
        />
      </MetricGroup>

      {readings.length > 0 && (
        <Section
          title="What the spend bought"
          note="The questions an incentive budget turns on, answered for each campaign."
        >
          <ProgramFindings readings={readings} base={base} retention={view.retention ?? {}} />
        </Section>
      )}

      <Section
        title="Against the field"
        note={`Cost of capital across every incentive program we measure with a completed window. Other programs are anonymized to their venue.${
          unpriced > 0
            ? ` ${unpriced} more publish no cost figure — their coverage or scoring did not support one — and are not drawn.`
            : ""
        }`}
      >
        <div className="card">
          <div className="card-body">
            <BenchmarkChart
              rows={benchmark.rows}
              programCost={rollup.effective_cost_of_capital}
            />
          </div>
        </div>
      </Section>

      <Section
        title="Campaigns measured"
        note="The campaigns behind these figures. Each opens to the full breakdown: who was paid, on what leverage, and how close to liquidation."
      >
        <ReadingTable runs={readings} base={base} />
      </Section>

      {open.length > 0 && (
        <Section
          title="Campaigns still running"
          note="These campaigns have no completed window yet, so they are not in the figures above; their numbers will settle once the window closes."
        >
          <ReadingTable runs={open} base={base} />
        </Section>
      )}

      <Section title="How to read this report">
        <Note>
          A figure prefixed <strong>≥</strong> is a floor, <strong>≤</strong> a ceiling, and{" "}
          <strong>~</strong> means the direction of error is not established; unprefixed figures
          are exact. A figure the data cannot support is withheld with its reason rather than
          estimated. Measured equity is each rewarded position&rsquo;s share of its account&rsquo;s
          equity; expansion is rewarded position over that equity; cost of capital is annualized
          spend over it. Figures are summed only across opportunities that published them, and
          each count is stated.
        </Note>
      </Section>
    </div>
  );
}
