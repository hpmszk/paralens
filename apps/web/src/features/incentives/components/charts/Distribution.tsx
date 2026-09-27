"use client";

import { useMemo } from "react";
import {
  BOX,
  DATA,
  EMPHASIS,
  Legend,
  Tooltip,
  TooltipRow,
  plotArea,
  useTooltip,
} from "./primitives";

interface Bin {
  from: number;
  to: number;
  count: number;
  weight: number;
  belowThreshold: boolean;
}

/**
 * Where a cohort's positions sit on some measured scale.
 *
 * Built for the liquidation-buffer question: a median alone hides whether the
 * cohort is clustered just above the boundary or spread comfortably away from
 * it, and those are different purchases. Bars below the threshold take the
 * emphasis hue and are also named in the legend, so the distinction survives
 * without colour.
 */
export function Distribution({
  values,
  weights,
  threshold,
  bins = 18,
  unit = "",
  height = 200,
  clampMax,
}: {
  values: number[];
  weights?: number[];
  threshold?: number;
  bins?: number;
  unit?: string;
  height?: number;
  /** Cap the axis so one far outlier does not flatten the rest. */
  clampMax?: number;
}) {
  const tip = useTooltip<Bin>();

  const { binned, min, max, clamped } = useMemo(() => {
    const clean = values.filter((value) => Number.isFinite(value));
    if (!clean.length) {
      return { binned: [] as Bin[], min: 0, max: 0, clamped: 0 };
    }
    const lo = Math.min(...clean);
    const rawHi = Math.max(...clean);
    const hi = clampMax != null ? Math.min(rawHi, clampMax) : rawHi;
    const span = hi - lo || 1;
    const width = span / bins;
    const clampedCount = clean.filter((value) => value > hi).length;

    const out: Bin[] = Array.from({ length: bins }, (_, index) => ({
      from: lo + index * width,
      to: lo + (index + 1) * width,
      count: 0,
      weight: 0,
      belowThreshold: threshold != null && lo + (index + 0.5) * width < threshold,
    }));

    clean.forEach((value, index) => {
      const capped = Math.min(value, hi);
      const slot = Math.min(Math.floor((capped - lo) / width), bins - 1);
      out[slot].count += 1;
      out[slot].weight += weights?.[index] ?? 0;
    });

    return { binned: out, min: lo, max: hi, clamped: clampedCount };
  }, [values, weights, threshold, bins, clampMax]);

  if (!binned.length) return null;

  const box = { ...BOX, height };
  const { w, h } = plotArea(box);
  const maxCount = Math.max(...binned.map((bin) => bin.count), 1);
  // 2px surface gap between adjacent bars, per the mark spec.
  const barWidth = w / bins - 2;
  // Counted from the values, not the bars: a bar straddling the threshold is
  // shaded by its midpoint, and counting bars would disagree with the footer.
  const belowCount =
    threshold == null
      ? 0
      : values.filter((value) => Number.isFinite(value) && value < threshold).length;

  return (
    <div className="chart-holder" ref={tip.ref}>
      <svg
        className="chart-svg"
        viewBox={`0 0 ${box.width} ${box.height}`}
        role="img"
        aria-label={`Distribution of ${values.length} values from ${min.toFixed(2)} to ${max.toFixed(2)}${
          threshold ? `, with ${belowCount} below ${threshold}` : ""
        }.`}
      >
        {[0, 0.5, 1].map((fraction) => (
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
              {Math.round(fraction * maxCount)}
            </text>
          </g>
        ))}

        {binned.map((bin, index) => {
          const barHeight = (bin.count / maxCount) * h;
          const x = box.left + index * (w / bins) + 1;
          return (
            <g key={index}>
              <rect
                x={x}
                y={box.top + h - barHeight}
                width={Math.max(barWidth, 1)}
                height={Math.max(barHeight, bin.count > 0 ? 2 : 0)}
                rx={2}
                fill={bin.belowThreshold ? EMPHASIS : DATA}
                opacity={bin.count > 0 ? 0.85 : 0}
              />
              <rect
                x={x}
                y={box.top}
                width={Math.max(barWidth, 1)}
                height={h}
                fill="transparent"
                onMouseMove={(event) => tip.show(event, bin)}
                onMouseLeave={tip.hide}
              />
            </g>
          );
        })}

        {threshold != null && threshold > min && threshold < max && (
          <>
            <line
              className="ref-line"
              x1={box.left + ((threshold - min) / (max - min)) * w}
              y1={box.top}
              x2={box.left + ((threshold - min) / (max - min)) * w}
              y2={box.top + h}
            />
            <text
              className="axis-title"
              x={box.left + ((threshold - min) / (max - min)) * w + 4}
              y={box.top + 9}
            >
              {threshold}
            </text>
          </>
        )}

        <text className="axis-label" x={box.left} y={box.height - 6}>
          {min.toFixed(min < 10 ? 2 : 0)}
          {unit}
        </text>
        <text
          className="axis-label"
          x={box.left + w}
          y={box.height - 6}
          textAnchor="end"
        >
          {max.toFixed(max < 10 ? 2 : 0)}
          {unit}
          {clamped > 0 ? "+" : ""}
        </text>
      </svg>

      {tip.state && tip.state.datum.count > 0 && (
        <Tooltip x={tip.state.x} y={tip.state.y} hostWidth={box.width}>
          <TooltipRow
            label="Range"
            value={`${tip.state.datum.from.toFixed(2)}–${tip.state.datum.to.toFixed(2)}${unit}`}
          />
          <TooltipRow label="Positions" value={tip.state.datum.count} />
        </Tooltip>
      )}

      <Legend
        items={[
          { label: "Positions", color: DATA },
          ...(threshold != null && belowCount > 0
            ? [{ label: `Below ${threshold} (${belowCount})`, color: EMPHASIS }]
            : []),
        ]}
      />
      {clamped > 0 && (
        <p className="card-question" style={{ marginTop: 6 }}>
          {clamped} position{clamped === 1 ? "" : "s"} above {max.toFixed(1)}
          {unit} folded into the last bin, so the bulk of the distribution stays
          legible.
        </p>
      )}
    </div>
  );
}
