"use client";

import { useCallback, useRef, useState } from "react";

/*
 * The two chart hues of the shared design system (src/styles/geist.css), as
 * values because SVG attributes cannot read CSS variables in every renderer.
 * Validated against #000 and #0a0a0a: lightness inside the dark band, chroma
 * above the gray floor, contrast >= 3:1, and colour-vision separation
 * ΔE 32.0 protan / 28.8 tritan against a target of 8.
 *
 * Re-run the dataviz validator before changing either value.
 */
export const DATA = "#0070f3";
export const EMPHASIS = "#d97706";

export interface Box {
  width: number;
  height: number;
  top: number;
  right: number;
  bottom: number;
  left: number;
}

export const BOX: Box = {
  width: 640,
  height: 220,
  top: 12,
  right: 14,
  bottom: 28,
  left: 46,
};

export function plotArea(box: Box) {
  return {
    w: box.width - box.left - box.right,
    h: box.height - box.top - box.bottom,
  };
}

/**
 * Nice round tick values spanning [0, max].
 *
 * The last tick is guaranteed to be **at or above** `max`. Charts derive their
 * scale from the final tick, so a list that stopped short of the data plotted
 * every point past it outside the axes — the largest position in a cohort, which
 * is exactly the one a reader is looking for, escaping the chart entirely.
 */
export function ticks(max: number, count = 4): number[] {
  if (!Number.isFinite(max) || max <= 0) return [0, 1];
  const raw = max / count;
  const magnitude = 10 ** Math.floor(Math.log10(raw));
  const step =
    [1, 2, 2.5, 5, 10].map((m) => m * magnitude).find((c) => c >= raw) ??
    magnitude * 10;
  // Step count rounded up, so the axis always reaches the data.
  const steps = Math.max(1, Math.ceil(max / step - 1e-9));
  return Array.from({ length: steps + 1 }, (_, index) => index * step);
}

/**
 * Tooltip anchored to the pointer inside a chart.
 *
 * Kept in one place so every chart's hover behaves identically: charts in this
 * product are read by comparing them, and a tooltip that appeared on one side
 * here and the other side there would cost the reader attention for nothing.
 */
export function useTooltip<T>() {
  const ref = useRef<HTMLDivElement | null>(null);
  const [state, setState] = useState<{ x: number; y: number; datum: T } | null>(
    null,
  );

  const show = useCallback((event: React.MouseEvent, datum: T) => {
    const host = ref.current?.getBoundingClientRect();
    if (!host) return;
    setState({
      x: event.clientX - host.left,
      y: event.clientY - host.top,
      datum,
    });
  }, []);

  const hide = useCallback(() => setState(null), []);

  return { ref, state, show, hide };
}

export function Tooltip({
  x,
  y,
  hostWidth,
  children,
}: {
  x: number;
  y: number;
  hostWidth: number;
  children: React.ReactNode;
}) {
  // Flip before the tooltip would leave the card rather than letting it clip.
  const flip = x > hostWidth - 150;
  return (
    <div
      className="tooltip"
      style={{
        left: flip ? undefined : x + 12,
        right: flip ? hostWidth - x + 12 : undefined,
        top: y - 10,
      }}
    >
      {children}
    </div>
  );
}

export function TooltipRow({
  label,
  value,
}: {
  label: string;
  value: React.ReactNode;
}) {
  return (
    <div style={{ display: "flex", gap: 10, justifyContent: "space-between" }}>
      <span className="tooltip-key">{label}</span>
      <span className="tooltip-val">{value}</span>
    </div>
  );
}

export function Legend({
  items,
}: {
  items: { label: string; color: string; texture?: boolean }[];
}) {
  return (
    <div className="legend">
      {items.map((item) => (
        <span className="legend-item" key={item.label}>
          <span
            className="legend-swatch"
            style={{
              background: item.color,
              backgroundImage: item.texture
                ? "repeating-linear-gradient(45deg, rgba(0,0,0,.5) 0 2px, transparent 2px 4px)"
                : undefined,
            }}
            aria-hidden
          />
          {item.label}
        </span>
      ))}
    </div>
  );
}

/**
 * The 45° fill that marks borrowed capital.
 *
 * Texture rather than colour alone: the borrowed segment must stay separable
 * for colour-vision-deficient readers, in print, and in forced-colours mode,
 * and a hatch survives all three where a second hue does not.
 */
export function HatchDef({ id, color }: { id: string; color: string }) {
  return (
    <defs>
      <pattern
        id={id}
        patternUnits="userSpaceOnUse"
        width="6"
        height="6"
        patternTransform="rotate(45)"
      >
        <rect width="6" height="6" fill={color} opacity="0.32" />
        <line x1="0" y1="0" x2="0" y2="6" stroke={color} strokeWidth="2.4" />
      </pattern>
    </defs>
  );
}
