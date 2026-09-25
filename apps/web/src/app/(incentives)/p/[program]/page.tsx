import { notFound } from "next/navigation";
import { ApiUnavailable } from "@/features/incentives/lib/api";
import { programAccess } from "@/features/incentives/lib/program-access";
import type { ProgramView, Rank } from "@/features/incentives/lib/types";
import { multiple, percent, usd, utcDate } from "@/features/incentives/lib/format";
import { MetricFromRow, MetricGroup } from "@/features/incentives/components/ui/Metric";
import { Note, PageHeader, Section } from "@/features/incentives/components/ui/Card";
import { BenchmarkChart } from "@/features/incentives/components/charts/BenchmarkChart";
import { ReadingTable } from "@/features/incentives/components/tables/ReadingTable";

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

  let view: ProgramView;
  try {
    view = await client.program(slug);
  } catch (error) {
    if (error instanceof ApiUnavailable && error.notFound) notFound();
    throw error;
  }

  const { program, rollup, readings, open, benchmark } = view;
  const field = benchmark.rows.length;
  const unpriced = field - benchmark.priced;

  return (
    <div className="content stagger">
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
            {rollup.readings === 1 ? "" : "s"} for {program.name} from chain state and
            compared {rollup.readings === 1 ? "it" : "them"} against the same measurement
            across {field} program{field === 1 ? "" : "s"}. One reading per opportunity: its
            latest window that has closed.
          </>
        }
      />

      <MetricGroup>
        <MetricFromRow
          label="Annualized spend"
          row={rollup.annualized_spend_usd ?? undefined}
          format={usd}
          lead
          context={`Summed over ${rollup.spend_readings} of ${rollup.readings} opportunities.`}
          withheldNote="No opportunity in this program published a spend figure."
        />
        <MetricFromRow
          label="Measured equity"
          row={rollup.independent_capital_usd ?? undefined}
          format={usd}
          context="The capital underneath the rewarded positions, net of debt."
          withheldNote={
            rollup.capital_scope_mixed
              ? "Readings measured capital under different account scopes, which do not add."
              : "No reading measured enough of the reward set to publish equity."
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
          withheldNote="No reading carried a capital composition."
        />
        <MetricFromRow
          label="Cost of capital"
          row={rollup.effective_cost_of_capital ?? undefined}
          format={(value) => percent(value, 1)}
          context={rankCopy(benchmark.program_rank) ?? "Annualized spend per dollar of measured equity."}
          withheldNote="No reading cleared the coverage bar for a cost figure."
        />
      </MetricGroup>

      <Section
        title="Against the field"
        note={`Cost of capital for every program in the store with a closed window. Other programs are anonymized to their venue.${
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
        title="The readings"
        note="The sealed runs these figures were summed from. Each opens to its full reading: who was paid, on what leverage, how close to liquidation."
      >
        <ReadingTable runs={readings} base={base} />
      </Section>

      {open.length > 0 && (
        <Section
          title="Windows still open"
          note="These opportunities have no closed window yet, so they are not in the figures above: an open window's numbers move with every block."
        >
          <ReadingTable runs={open} base={base} />
        </Section>
      )}

      <Section title="What remains after incentives stop">
        <Note>
          <strong>Not measured yet.</strong> Retention compares each recipient&rsquo;s capital
          during a campaign against a post window that opens once the campaign has ended and a
          48-hour horizon has passed. That window has not closed for these campaigns, so a
          retained-capital figure would move with every block and is not drawn. It is the next
          measurement this report adds.
        </Note>
      </Section>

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
