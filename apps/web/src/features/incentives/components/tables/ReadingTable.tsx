"use client";

import Link from "next/link";
import type { MetricRow, RunSummary } from "@/features/incentives/lib/types";
import { METRIC_KEYS } from "@/features/incentives/lib/types";
import {
  boundPrefix,
  multiple,
  percent,
  usd,
  utcDate,
  venueLabel,
} from "@/features/incentives/lib/format";
import { DataTable, type Column } from "./DataTable";

function bounded(row: MetricRow | undefined, format: (value: string) => string) {
  if (!row) return <span style={{ color: "var(--text-3)" }}>withheld</span>;
  return (
    <>
      <span className="bound-mark">{boundPrefix(row.bound)}</span>
      {format(row.value)}
    </>
  );
}

function sortable(row: MetricRow | undefined): number | null {
  const n = row ? Number(row.value) : NaN;
  return Number.isFinite(n) ? n : null;
}

/** The runs a program's figures were summed from, one per opportunity. */
export function ReadingTable({ runs, base }: { runs: RunSummary[]; base: string }) {
  const columns: Column<RunSummary>[] = [
    {
      key: "name",
      label: "Campaign",
      render: (run) => (
        <Link href={`${base}/campaigns/${encodeURIComponent(run.campaign.campaign_id)}`}>
          {run.campaign.name}
        </Link>
      ),
    },
    {
      key: "venue",
      label: "Venue",
      render: (run) => venueLabel(run.campaign.kind),
    },
    {
      key: "window",
      label: "Window",
      render: (run) => `${utcDate(run.window.start)} → ${utcDate(run.window.end)}`,
    },
    {
      key: "spend",
      label: "Spend / yr",
      align: "right",
      sortValue: (run) => sortable(run.metrics[METRIC_KEYS.spend]),
      render: (run) => bounded(run.metrics[METRIC_KEYS.spend], usd),
    },
    {
      key: "equity",
      label: "Measured equity",
      align: "right",
      sortValue: (run) => sortable(run.metrics[METRIC_KEYS.capital]),
      render: (run) => bounded(run.metrics[METRIC_KEYS.capital], usd),
    },
    {
      key: "expansion",
      label: "Expansion",
      align: "right",
      sortValue: (run) => (run.composition?.expansion_multiple ? Number(run.composition.expansion_multiple) : null),
      render: (run) =>
        run.composition?.expansion_multiple ? (
          <>
            <span className="bound-mark">{boundPrefix(run.composition.borrowed_bound)}</span>
            {multiple(run.composition.expansion_multiple, 2)}
          </>
        ) : (
          <span style={{ color: "var(--text-3)" }}>withheld</span>
        ),
    },
    {
      key: "cost",
      label: "Cost of capital",
      align: "right",
      sortValue: (run) => sortable(run.metrics[METRIC_KEYS.cost]),
      render: (run) => bounded(run.metrics[METRIC_KEYS.cost], (v) => percent(v, 1)),
    },
  ];

  return (
    <DataTable
      rows={runs}
      columns={columns}
      rowKey={(run) => run.run_id}
      initialSort="spend"
      pageSize={50}
    />
  );
}
