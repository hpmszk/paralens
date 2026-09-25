"use client";

import type { BenchmarkRow, MetricRow } from "@/features/incentives/lib/types";
import { boundPrefix, multiple, percent, usd, venueLabel } from "@/features/incentives/lib/format";
import { DATA, EMPHASIS, Legend, Tooltip, TooltipRow, ticks, useTooltip } from "./primitives";

const ROW = 26;
const LABEL_W = 210;
const WIDTH = 720;
const RIGHT = 56;
const TOP = 26;
const AXIS = 26;

function withBound(row: MetricRow | null, format: (value: string) => string) {
  if (!row) return "withheld";
  return `${boundPrefix(row.bound)}${format(row.value)}`;
}

/**
 * Where a program's cost of capital sits in the field.
 *
 * One row per opportunity that publishes a cost, ranked cheapest first, on one
 * shared axis from zero — a bar, because the question is magnitude. The
 * program's own opportunities take the annotation hue and carry their names;
 * everyone else is the data hue and is named by venue only. The program's
 * summed figure is the single reference line. Identity is never colour alone:
 * member rows are also named, and the line is labelled.
 */
export function BenchmarkChart({
  rows,
  programCost,
}: {
  rows: BenchmarkRow[];
  programCost: MetricRow | null;
}) {
  const tip = useTooltip<BenchmarkRow>();
  const priced = rows.filter((row) => row.effective_cost_of_capital);
  if (!priced.length) return null;

  const values = priced.map((row) => Number(row.effective_cost_of_capital!.value));
  const program = programCost ? Number(programCost.value) : null;
  // Round ticks; the last is at or above the largest value, and the scale is
  // taken from it so no bar escapes the axis.
  const axis = ticks(Math.max(...values, program ?? 0), 5);
  const max = axis[axis.length - 1] || 1;
  const plotW = WIDTH - LABEL_W - RIGHT;
  const height = TOP + priced.length * ROW + AXIS;
  const x = (value: number) => LABEL_W + (value / max) * plotW;

  let other = 0;
  const label = (row: BenchmarkRow) =>
    row.member && row.name ? row.name : `${venueLabel(row.kind)} · program ${++other}`;
  const labels = priced.map(label);

  return (
    <div className="chart-holder" ref={tip.ref}>
      <svg
        className="chart-svg"
        viewBox={`0 0 ${WIDTH} ${height}`}
        role="img"
        aria-label={`Cost of capital across ${priced.length} programs, cheapest first${
          program != null ? `; this program's combined figure is ${percent(programCost!.value, 1)}` : ""
        }.`}
      >
        {axis.map((tick) => (
          <g key={tick}>
            <line
              className="grid-line"
              x1={x(tick)}
              x2={x(tick)}
              y1={TOP}
              y2={TOP + priced.length * ROW}
            />
            <text
              className="axis-label"
              x={x(tick)}
              y={height - 8}
              textAnchor="middle"
            >
              {percent(String(tick), 0)}
            </text>
          </g>
        ))}

        {priced.map((row, index) => {
          const value = values[index];
          const y = TOP + index * ROW;
          const barH = ROW - 10;
          return (
            <g key={`${row.kind}-${index}`}>
              <text
                className="axis-label"
                x={LABEL_W - 10}
                y={y + ROW / 2 + 3}
                textAnchor="end"
                style={row.member ? { fill: "var(--text)" } : undefined}
              >
                {labels[index].length > 34 ? `${labels[index].slice(0, 33)}…` : labels[index]}
              </text>
              <rect
                x={LABEL_W}
                y={y + 5}
                width={Math.max(x(value) - LABEL_W, 2)}
                height={barH}
                rx={2}
                fill={row.member ? EMPHASIS : DATA}
                opacity={row.member ? 1 : 0.8}
              />
              <text className="axis-label" x={x(value) + 6} y={y + ROW / 2 + 3}>
                {withBound(row.effective_cost_of_capital, (v) => percent(v, 1))}
              </text>
              <rect
                x={0}
                y={y}
                width={WIDTH}
                height={ROW}
                fill="transparent"
                onMouseMove={(event) => tip.show(event, row)}
                onMouseLeave={tip.hide}
              />
            </g>
          );
        })}

        {program != null && (
          <>
            <line
              className="ref-line"
              x1={x(program)}
              x2={x(program)}
              y1={TOP - 8}
              y2={TOP + priced.length * ROW}
            />
            <text
              className="axis-title"
              x={x(program)}
              y={TOP - 12}
              textAnchor={x(program) > WIDTH - 140 ? "end" : "middle"}
            >
              Your program, combined: {withBound(programCost, (v) => percent(v, 1))}
            </text>
          </>
        )}
      </svg>

      {tip.state && (
        <Tooltip x={tip.state.x} y={tip.state.y} hostWidth={WIDTH}>
          <TooltipRow
            label={tip.state.datum.member ? "Yours" : "Program"}
            value={tip.state.datum.name ?? venueLabel(tip.state.datum.kind)}
          />
          <TooltipRow
            label="Cost of capital"
            value={withBound(tip.state.datum.effective_cost_of_capital, (v) => percent(v, 1))}
          />
          <TooltipRow
            label="Annualized spend"
            value={withBound(tip.state.datum.annualized_spend_usd, usd)}
          />
          <TooltipRow
            label="Measured equity"
            value={withBound(tip.state.datum.independent_capital_usd, usd)}
          />
          <TooltipRow
            label="Expansion"
            value={
              tip.state.datum.expansion_multiple
                ? multiple(tip.state.datum.expansion_multiple, 2)
                : "withheld"
            }
          />
        </Tooltip>
      )}

      <Legend
        items={[
          { label: "Your opportunities", color: EMPHASIS },
          { label: "Other programs (anonymized)", color: DATA },
        ]}
      />
    </div>
  );
}
