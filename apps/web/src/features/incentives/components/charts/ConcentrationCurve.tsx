"use client";

import { useMemo } from "react";
import type { RecipientRow } from "@/features/incentives/lib/types";
import { percent, shortAddress } from "@/features/incentives/lib/format";
import {
  BOX,
  DATA,
  Legend,
  Tooltip,
  TooltipRow,
  plotArea,
  useTooltip,
} from "./primitives";

interface Point {
  rank: number;
  cumulative: number;
  share: number;
  address: string;
}

/**
 * How concentrated a campaign's rewards are, as a Lorenz curve.
 *
 * Recipients sorted largest first, plotted as cumulative reward share against
 * the share of recipients holding it. The diagonal is perfectly even
 * distribution; the further the curve bows above it, the fewer addresses the
 * program actually paid. HHI states the same fact as a scalar — the curve says
 * *where* the concentration sits, which a single number cannot.
 */
export function ConcentrationCurve({
  recipients,
  height = 220,
}: {
  recipients: RecipientRow[];
  height?: number;
}) {
  const tip = useTooltip<Point>();

  const points = useMemo<Point[]>(() => {
    const sorted = [...recipients]
      .map((row) => ({
        address: row.address,
        share: Number(row.reward_share) || 0,
      }))
      .sort((a, b) => b.share - a.share);

    let running = 0;
    return sorted.map((row, index) => {
      running += row.share;
      return {
        rank: index + 1,
        cumulative: running,
        share: row.share,
        address: row.address,
      };
    });
  }, [recipients]);

  if (points.length < 2) return null;

  const box = { ...BOX, height };
  const { w, h } = plotArea(box);
  const total = points.length;
  const maxCumulative = Math.max(points[points.length - 1].cumulative, 1e-9);

  const x = (rank: number) => box.left + (rank / total) * w;
  const y = (cumulative: number) =>
    box.top + h - (cumulative / maxCumulative) * h;

  const path = points
    .map((point, index) =>
      `${index === 0 ? "M" : "L"}${x(point.rank).toFixed(2)},${y(point.cumulative).toFixed(2)}`,
    )
    .join(" ");

  const area = `${path} L${x(total).toFixed(2)},${(box.top + h).toFixed(2)} L${box.left},${(box.top + h).toFixed(2)} Z`;

  // The rank at which half the rewards have been paid out.
  const half = points.find((point) => point.cumulative >= maxCumulative / 2);

  return (
    <div className="chart-holder" ref={tip.ref}>
      <svg
        className="chart-svg"
        viewBox={`0 0 ${box.width} ${box.height}`}
        role="img"
        aria-label={`Cumulative reward share across ${total} recipients. ${
          half ? `${half.rank} addresses hold half the rewards.` : ""
        }`}
      >
        {[0, 0.25, 0.5, 0.75, 1].map((fraction) => (
          <g key={fraction}>
            <line
              className="grid-line"
              x1={box.left}
              x2={box.left + w}
              y1={box.top + h - fraction * h}
              y2={box.top + h - fraction * h}
            />
            <text
              className="axis-label"
              x={box.left - 7}
              y={box.top + h - fraction * h + 3}
              textAnchor="end"
            >
              {Math.round(fraction * 100)}%
            </text>
          </g>
        ))}

        {/* Perfectly even distribution, for reference. */}
        <line
          className="ref-line"
          x1={box.left}
          y1={box.top + h}
          x2={box.left + w}
          y2={box.top}
        />
        <text
          className="axis-title"
          x={box.left + w - 4}
          y={box.top + 12}
          textAnchor="end"
        >
          even distribution
        </text>

        <path d={area} fill={DATA} opacity={0.1} />
        <path d={path} fill="none" stroke={DATA} strokeWidth={2} />

        {half && (
          <>
            <line
              className="ref-line"
              x1={x(half.rank)}
              y1={box.top}
              x2={x(half.rank)}
              y2={box.top + h}
            />
            <circle cx={x(half.rank)} cy={y(half.cumulative)} r={4} fill={DATA} />
          </>
        )}

        <text
          className="axis-title"
          x={box.left}
          y={box.height - 6}
        >
          recipients, largest first
        </text>
        <text
          className="axis-label"
          x={box.left + w}
          y={box.height - 6}
          textAnchor="end"
        >
          {total.toLocaleString("en-US")}
        </text>

        {/* One wide hit target per point, so thin marks stay hoverable. */}
        {points.map((point) => (
          <rect
            key={point.rank}
            x={x(point.rank) - w / total / 2}
            y={box.top}
            width={Math.max(w / total, 3)}
            height={h}
            fill="transparent"
            onMouseMove={(event) => tip.show(event, point)}
            onMouseLeave={tip.hide}
          />
        ))}
      </svg>

      {tip.state && (
        <Tooltip x={tip.state.x} y={tip.state.y} hostWidth={box.width}>
          <TooltipRow
            label={`Top ${tip.state.datum.rank.toLocaleString("en-US")}`}
            value={percent(String(tip.state.datum.cumulative), 1)}
          />
          <TooltipRow
            label={shortAddress(tip.state.datum.address)}
            value={percent(String(tip.state.datum.share), 2)}
          />
        </Tooltip>
      )}

      <Legend items={[{ label: "Cumulative reward share", color: DATA }]} />
    </div>
  );
}
