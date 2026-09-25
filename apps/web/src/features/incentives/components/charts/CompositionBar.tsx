"use client";

import type { CapitalComposition } from "@/features/incentives/lib/types";
import { boundPrefix, percent, usd } from "@/features/incentives/lib/format";
import { DATA, EMPHASIS, Legend } from "./primitives";

/**
 * What the headline position is actually made of.
 *
 * One bar, two segments: the equity behind the position and the portion
 * financed by debt. This is the product's central claim rendered as a single
 * shape — a campaign reporting a large position on a thin slice of equity shows
 * it immediately, with no axis to read.
 *
 * The borrowed segment is hatched as well as coloured, so it stays separable
 * without relying on hue.
 */
export function CompositionBar({
  composition,
  showLegend = true,
}: {
  composition: CapitalComposition;
  showLegend?: boolean;
}) {
  const gross = Number(composition.gross) || 0;
  const equity = Number(composition.equity) || 0;
  const borrowed = Number(composition.borrowed) || 0;
  if (gross <= 0) return null;

  const equityPct = (equity / gross) * 100;
  const borrowedPct = (borrowed / gross) * 100;

  return (
    <div>
      <div
        className="composition-bar"
        role="img"
        aria-label={`Of ${usd(composition.gross)} in measured positions, ${usd(
          composition.equity,
        )} is equity and ${usd(composition.borrowed)} is financed by debt.`}
      >
        <div
          className="composition-seg"
          style={{ width: `${equityPct}%`, background: DATA }}
          title={`Equity ${usd(composition.equity)}`}
        />
        <div
          className="composition-seg"
          style={{
            width: `${borrowedPct}%`,
            background: EMPHASIS,
            backgroundImage:
              "repeating-linear-gradient(45deg, rgba(0,0,0,.42) 0 3px, transparent 3px 6px)",
          }}
          title={`Debt-financed ${usd(composition.borrowed)}`}
        />
      </div>

      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          marginTop: 7,
          fontSize: 11.5,
          color: "var(--text-3)",
        }}
      >
        <span className="num">
          {usd(composition.equity)} equity ({percent(String(equity / gross), 1)})
        </span>
        <span className="num">
          <span className="bound-mark">
            {boundPrefix(composition.borrowed_bound)}
          </span>
          {usd(composition.borrowed)} debt-financed (
          {percent(composition.borrowed_share, 1)})
        </span>
      </div>

      {showLegend && (
        <Legend
          items={[
            { label: "Independent capital", color: DATA },
            { label: "Financed by debt", color: EMPHASIS, texture: true },
          ]}
        />
      )}
    </div>
  );
}
