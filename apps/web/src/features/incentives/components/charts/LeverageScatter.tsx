"use client";

import { useMemo } from "react";
import type { RecipientRow } from "@/features/incentives/lib/types";
import { healthFactor, multiple, percent, shortAddress, usd } from "@/features/incentives/lib/format";
import {
  BOX,
  DATA,
  EMPHASIS,
  Legend,
  Tooltip,
  TooltipRow,
  plotArea,
  ticks,
  useTooltip,
} from "./primitives";

interface Dot {
  address: string;
  rewardShare: number;
  leverage: number;
  capital: number;
  healthFactor: number | null;
  thin: boolean;
}

/**
 * Does the money go to the levered positions?
 *
 * Reward share against leverage, sized by the independent capital behind each
 * position. The pattern to look for is up-and-to-the-right: if the largest
 * recipients are also the most levered, the program is paying most for the
 * positions carrying least of their own capital.
 *
 * Points below the liquidation threshold are marked in the emphasis hue *and*
 * given a ring, so the distinction is never colour alone.
 */
export function LeverageScatter({
  recipients,
  thinThreshold,
  height = 240,
}: {
  recipients: RecipientRow[];
  thinThreshold: number;
  height?: number;
}) {
  const tip = useTooltip<Dot>();

  const dots = useMemo<Dot[]>(
    () =>
      recipients
        .filter((row) => row.leverage != null)
        .map((row) => {
          const hf = row.health_factor ? Number(row.health_factor) : null;
          return {
            address: row.address,
            rewardShare: Number(row.reward_share) || 0,
            leverage: Number(row.leverage) || 0,
            capital: Number(row.independent_capital?.value ?? 0),
            healthFactor: hf,
            thin: hf != null && Number.isFinite(hf) && hf < thinThreshold,
          };
        })
        .filter((dot) => Number.isFinite(dot.leverage) && dot.leverage > 0),
    [recipients, thinThreshold],
  );

  if (dots.length < 2) return null;

  const box = { ...BOX, height };
  const { w, h } = plotArea(box);
  const maxLeverage = Math.max(...dots.map((d) => d.leverage));
  const maxShare = Math.max(...dots.map((d) => d.rewardShare));
  const maxCapital = Math.max(...dots.map((d) => d.capital), 1);

  const xTicks = ticks(maxLeverage, 4);
  const yTicks = ticks(maxShare, 4);
  const xMax = xTicks[xTicks.length - 1] || 1;
  const yMax = yTicks[yTicks.length - 1] || 1;

  const x = (value: number) => box.left + (value / xMax) * w;
  const y = (value: number) => box.top + h - (value / yMax) * h;
  // Area-proportional, floored at 8px per the mark spec so small dots stay
  // hoverable and visible.
  const r = (capital: number) =>
    4 + Math.sqrt(Math.max(capital, 0) / maxCapital) * 9;

  const thinCount = dots.filter((d) => d.thin).length;

  return (
    <div className="chart-holder" ref={tip.ref}>
      <svg
        className="chart-svg"
        viewBox={`0 0 ${box.width} ${box.height}`}
        role="img"
        aria-label={`Reward share against leverage for ${dots.length} measured recipients, sized by independent capital.`}
      >
        {yTicks.map((tick) => (
          <g key={`y${tick}`}>
            <line
              className="grid-line"
              x1={box.left}
              x2={box.left + w}
              y1={y(tick)}
              y2={y(tick)}
            />
            <text
              className="axis-label"
              x={box.left - 7}
              y={y(tick) + 3}
              textAnchor="end"
            >
              {(tick * 100).toFixed(tick < 0.1 ? 1 : 0)}%
            </text>
          </g>
        ))}

        {xTicks.map((tick) => (
          <text
            key={`x${tick}`}
            className="axis-label"
            x={x(tick)}
            y={box.top + h + 14}
            textAnchor="middle"
          >
            {tick.toFixed(tick < 10 ? 1 : 0)}×
          </text>
        ))}

        <text className="axis-title" x={box.left} y={box.height - 4}>
          leverage →
        </text>
        <text
          className="axis-title"
          transform={`rotate(-90 12 ${box.top + h / 2})`}
          x={12}
          y={box.top + h / 2}
          textAnchor="middle"
        >
          reward share
        </text>

        {dots.map((dot) => (
          <circle
            key={dot.address}
            cx={x(dot.leverage)}
            cy={y(dot.rewardShare)}
            r={r(dot.capital)}
            fill={dot.thin ? EMPHASIS : DATA}
            fillOpacity={0.42}
            stroke={dot.thin ? EMPHASIS : DATA}
            strokeWidth={dot.thin ? 2 : 1.2}
            // A 2px surface ring keeps overlapping marks separable.
            paintOrder="stroke"
            onMouseMove={(event) => tip.show(event, dot)}
            onMouseLeave={tip.hide}
            style={{ cursor: "crosshair" }}
          />
        ))}
      </svg>

      {tip.state && (
        <Tooltip x={tip.state.x} y={tip.state.y} hostWidth={box.width}>
          <div style={{ marginBottom: 3 }} className="mono">
            {shortAddress(tip.state.datum.address)}
          </div>
          <TooltipRow
            label="Reward share"
            value={percent(String(tip.state.datum.rewardShare), 2)}
          />
          <TooltipRow
            label="Leverage"
            value={multiple(String(tip.state.datum.leverage))}
          />
          <TooltipRow
            label="Independent capital"
            value={usd(String(tip.state.datum.capital))}
          />
          <TooltipRow
            label="Health factor"
            value={
              tip.state.datum.healthFactor == null
                ? "unread"
                : healthFactor(String(tip.state.datum.healthFactor))
            }
          />
        </Tooltip>
      )}

      <Legend
        items={[
          { label: "Measured position", color: DATA },
          ...(thinCount > 0
            ? [
                {
                  label: `Below ${thinThreshold} health factor (${thinCount})`,
                  color: EMPHASIS,
                },
              ]
            : []),
        ]}
      />
    </div>
  );
}
