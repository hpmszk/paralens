#!/usr/bin/env node
// trim-protocol-intel.mjs — refresh the bundled sample from a real
// protocol_intel.json, trimmed so the fallback demo stays small (~≤300KB)
// while showing real markets, liquidations, findings and cohorts.
//
// Usage:
//   node scripts/trim-protocol-intel.mjs <path/to/protocol_intel.json> \
//     [db/samples/protocol_intel.sample.json]

import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const MARKETS_KEPT = 50;
const LIQUIDATORS_KEPT = 10;
const SMART_MONEY_KEPT = 10;
const TOP_MOVERS_KEPT = 3;
const DAILY_KEPT = 30;

const [src, dst = "db/samples/protocol_intel.sample.json"] = process.argv.slice(2);
if (!src) {
  console.error("usage: trim-protocol-intel.mjs <protocol_intel.json> [out.sample.json]");
  process.exit(1);
}

const report = JSON.parse(readFileSync(resolve(src), "utf8"));

// Markets: top N by activity; drop the per-day series (not rendered) and cap
// top_movers. Keep ordering — the Rust side already sorts by actions_total.
report.markets = (report.markets ?? []).slice(0, MARKETS_KEPT).map((m) => {
  const { daily_withdraw, ...kept } = m;
  return { ...kept, top_movers: (m.top_movers ?? []).slice(0, TOP_MOVERS_KEPT) };
});
const keptIds = new Set(report.markets.map((m) => m.market_id));

// Risk: exit-pressure list only for markets the sample still carries.
if (report.risk?.exit_pressure_markets) {
  report.risk.exit_pressure_markets = report.risk.exit_pressure_markets.filter((id) =>
    keptIds.has(id),
  );
}

// Liquidations: cap the leaderboard and per-market tallies.
if (report.liquidations) {
  report.liquidations.by_liquidator = (report.liquidations.by_liquidator ?? []).slice(
    0,
    LIQUIDATORS_KEPT,
  );
  report.liquidations.by_market = (report.liquidations.by_market ?? []).filter(([id]) =>
    keptIds.has(id),
  );
}

// Legacy ranking: small taste only.
report.smart_money = (report.smart_money ?? []).slice(0, SMART_MONEY_KEPT);

// Usage: recent daily activity only.
if (report.usage?.daily) {
  report.usage.daily = report.usage.daily.slice(-DAILY_KEPT);
}

// Findings, deviations, users (top wallets + cohorts) ship whole — they are
// the product. data_quality ships whole — honesty is the moat.

const out = JSON.stringify(report, null, 1);
writeFileSync(resolve(dst), out);
console.error(
  `trimmed ${src} → ${dst}: ${report.markets.length} market(s), ` +
    `${report.findings?.length ?? 0} finding(s), ${(out.length / 1024).toFixed(0)}KB`,
);
