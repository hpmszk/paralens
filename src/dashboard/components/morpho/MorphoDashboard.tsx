"use client";

import { useMemo } from "react";
import Link from "next/link";
import { AlertTriangle, Droplets, FlaskConical, ShieldCheck, Users2, Vault } from "lucide-react";
import { Topbar } from "@/dashboard/components/shell/Topbar";
import { useProtocolIntel } from "@/dashboard/lib/protocol-api";
import type {
  EnrichedUser,
  MarketRollup,
  ProtocolIntelReport,
} from "@/dashboard/lib/types/protocol-intel";

// ── formatting (display-grade) ───────────────────────────────────────────────

function usd(v: number | null | undefined): string {
  if (v === null || v === undefined) return "—";
  const abs = Math.abs(v);
  const s = abs >= 1_000_000 ? `$${(abs / 1_000_000).toFixed(1)}M` : abs >= 1_000 ? `$${(abs / 1_000).toFixed(0)}K` : `$${abs.toFixed(0)}`;
  return v < 0 ? `−${s}` : s;
}

function signedUsd(v: number | null | undefined): string {
  if (v === null || v === undefined) return "—";
  return v >= 0 ? `+${usd(v)}` : usd(v);
}

function short(addr: string, head = 6, tail = 4): string {
  if (addr.length <= head + tail + 2) return addr;
  return `${addr.slice(0, head + 2)}…${addr.slice(-tail)}`;
}

const COHORT_LABEL: Record<string, string> = {
  liquidator_bot: "Liquidator bot",
  revert_prone: "Revert-prone",
  curator_allocator: "Curator / allocator",
  batch_integrator: "Batch integrator",
  whale_supplier: "Whale supplier",
  serial_borrower: "Serial borrower",
  one_shot: "One-shot",
  regular: "Regular",
};

// ── sections ─────────────────────────────────────────────────────────────────

/** Decision-language headlines: the statements an allocator acts on. */
function Headlines({ report }: { report: ProtocolIntelReport }) {
  const findings = report.findings ?? [];
  if (findings.length === 0) return null;
  const tone = (severity: string) =>
    severity === "high"
      ? "border-pl-danger/40 text-pl-danger"
      : severity === "medium"
        ? "border-pl-warning/40 text-pl-warning"
        : "border-white/10 text-pl-muted";
  return (
    <section data-report-section className="grid gap-2">
      {findings.map((f, i) => (
        <div key={`${f.kind}-${f.subject ?? ""}-${i}`} className="card flex items-start gap-3 p-4">
          <span
            className={`mt-0.5 shrink-0 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wider ${tone(f.severity)}`}
          >
            {f.severity}
          </span>
          <div>
            <div className="text-sm font-medium leading-snug">{f.headline}</div>
            <div className="mt-0.5 text-xs text-pl-muted">{f.basis}</div>
          </div>
        </div>
      ))}
    </section>
  );
}

/** The reason a risk team opens the page: what is dangerous *right now*. */
function RiskFlags({ report }: { report: ProtocolIntelReport }) {
  const { risk, liquidations } = report;
  const flags: { key: string; label: string; detail: string }[] = [];
  if (risk.exit_pressure_markets.length > 0) {
    flags.push({
      key: "exit-pressure",
      label: "Exit pressure",
      detail: `${risk.exit_pressure_markets.length} market(s) cooling with a top-3-concentrated exit`,
    });
  }
  if (risk.failed_liquidation_cluster) {
    flags.push({
      key: "failed-liquidation-cluster",
      label: "Failed-liquidation cluster",
      detail: `${liquidations.failed_attempts} failed attempt(s) — collateral may not be clearing`,
    });
  }
  if ((risk.top_withdraw_velocity_ratio ?? 0) >= 3) {
    flags.push({
      key: "withdrawal-velocity",
      label: "Withdrawal velocity",
      detail: `${risk.top_withdraw_velocity_ratio!.toFixed(1)}× the in-window norm in at least one market`,
    });
  }
  for (const [i, d] of (report.deviations ?? []).entries()) {
    flags.push({
      key: `deviation-${d.kind}-${d.subject}-${i}`,
      label: `Baseline deviation · ${d.kind.replace(/_/g, " ")}`,
      detail: `${d.message}${d.z !== undefined ? ` (z = ${d.z.toFixed(1)})` : ""}`,
    });
  }

  if (flags.length === 0) {
    return (
      <section data-report-section className="card flex items-center gap-3 p-5">
        <ShieldCheck className="h-5 w-5 shrink-0 text-pl-lime" />
        <div>
          <div className="text-sm font-semibold">No high-severity risk flags in this window</div>
          <div className="text-xs text-pl-muted">
            Revert rate {(risk.revert_rate * 100).toFixed(1)}% · exit pressure, liquidation failures and
            withdrawal velocity are all inside normal bounds.
          </div>
        </div>
      </section>
    );
  }
  return (
    <section data-report-section className="card border-pl-danger/40 p-5">
      <div className="flex items-center gap-2 text-pl-danger">
        <AlertTriangle className="h-5 w-5" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Risk flags</h2>
      </div>
      <ul className="mt-3 grid gap-2">
        {flags.map((f) => (
          <li key={f.key} className="flex flex-wrap items-baseline gap-x-2 text-sm">
            <span className="font-semibold text-pl-danger">{f.label}:</span>
            <span className="text-pl-muted">{f.detail}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function TrendBadge({ trend }: { trend: MarketRollup["trend"] }) {
  const tone =
    trend === "cooling" ? "text-pl-danger border-pl-danger/40" : trend === "growing" ? "text-pl-lime border-pl-lime/40" : "text-pl-muted border-white/10";
  return <span className={`rounded border px-1.5 py-0.5 text-[11px] uppercase tracking-wider ${tone}`}>{trend}</span>;
}

function Markets({ markets }: { markets: MarketRollup[] }) {
  return (
    <section data-report-section className="card p-5">
      <div className="flex items-center gap-2">
        <Droplets className="h-4 w-4 text-pl-lime" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Markets</h2>
        <span className="text-xs text-pl-muted">{markets.length} attributed</span>
      </div>
      {markets.length === 0 ? (
        <p className="mt-3 text-sm text-pl-muted">
          No market-attributed activity in this feed — see the data-quality caveats below.
        </p>
      ) : (
        <div className="mt-3 overflow-x-auto">
          <table className="w-full min-w-[640px] text-left text-sm">
            <thead className="text-[11px] uppercase tracking-wider text-pl-muted">
              <tr>
                <th className="py-2 pr-4">Market</th>
                <th className="py-2 pr-4">Actions</th>
                <th className="py-2 pr-4">Users</th>
                <th className="py-2 pr-4">Net flow</th>
                <th className="py-2 pr-4">Top-1 exit</th>
                <th className="py-2">Trend</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-white/5">
              {markets.slice(0, 12).map((m) => (
                <tr key={m.market_id}>
                  <td className="py-2 pr-4 font-mono text-xs">
                    {m.label}
                    {m.label_confidence === "unresolved" && (
                      <span className="ml-1 text-pl-warning" title="Market id not yet resolved to loan/collateral/LLTV">
                        ⚠︎
                      </span>
                    )}
                  </td>
                  <td className="py-2 pr-4">{m.actions_total}</td>
                  <td className="py-2 pr-4">{m.unique_users}</td>
                  <td className="py-2 pr-4">{signedUsd(m.net_flow_usd)}</td>
                  <td className="py-2 pr-4">{m.concentration.top1_withdraw_pct.toFixed(0)}%</td>
                  <td className="py-2">
                    <TrendBadge trend={m.trend} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function Liquidations({ report }: { report: ProtocolIntelReport }) {
  const l = report.liquidations;
  return (
    <section data-report-section className="card p-5">
      <div className="flex items-center gap-2">
        <FlaskConical className="h-4 w-4 text-pl-lime" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Liquidation forensics</h2>
      </div>
      <div className="mt-3 grid grid-cols-3 gap-3 text-center">
        {[
          { label: "Total", value: l.total },
          { label: "Inside batches", value: l.batch_embedded },
          { label: "Failed attempts", value: l.failed_attempts },
        ].map((kpi) => (
          <div key={kpi.label} className="rounded border border-white/10 p-3">
            <div className="text-2xl font-semibold">{kpi.value}</div>
            <div className="text-[11px] uppercase tracking-wider text-pl-muted">{kpi.label}</div>
          </div>
        ))}
      </div>
      {l.batch_embedded > 0 && (
        <p className="mt-2 text-xs text-pl-muted">
          Batch-embedded liquidations are invisible to category-level counting — ParaLens surfaces them from
          the execution trace.
        </p>
      )}
      {l.by_liquidator.length > 0 && (
        <ul className="mt-3 grid gap-1.5 text-sm">
          {l.by_liquidator.slice(0, 5).map((s) => (
            <li key={s.wallet} className="flex flex-wrap items-baseline gap-x-2">
              <Link
                href={`/morpho/wallet/${encodeURIComponent(s.wallet)}`}
                className="font-mono text-xs underline decoration-white/15 underline-offset-4 hover:text-pl-lime"
              >
                {short(s.wallet)}
              </Link>
              <span className="text-pl-muted">
                {s.liquidations} liq(s) · {s.markets.length} market(s) · revert {(s.revert_rate * 100).toFixed(0)}%
                {s.seized_usd !== undefined ? ` · seized ${usd(s.seized_usd)}` : ""}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function ReconcileBadge({ user }: { user: EnrichedUser }) {
  if (user.reconcile_status === "verified") {
    return <span className="rounded border border-pl-lime/40 px-1.5 py-0.5 text-[11px] text-pl-lime">verified ✓</span>;
  }
  if (user.reconcile_status === "drift") {
    return <span className="rounded border border-pl-warning/40 px-1.5 py-0.5 text-[11px] text-pl-warning">drift</span>;
  }
  return <span className="rounded border border-white/10 px-1.5 py-0.5 text-[11px] text-pl-muted">unverified</span>;
}

function UsersPanel({ report }: { report: ProtocolIntelReport }) {
  const u = report.users;
  const cohorts = useMemo(
    () => Object.entries(u.cohorts).sort((a, b) => b[1] - a[1]),
    [u.cohorts],
  );
  return (
    <section data-report-section className="card p-5">
      <div className="flex items-center gap-2">
        <Users2 className="h-4 w-4 text-pl-lime" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Users</h2>
        <span className="text-xs text-pl-muted">{u.unique} distinct</span>
      </div>
      <p className="mt-2 text-xs text-pl-muted">
        Flow concentration: top-1 <span className="text-white">{u.concentration_top1_pct.toFixed(0)}%</span> ·
        top-10 <span className="text-white">{u.concentration_top10_pct.toFixed(0)}%</span> · top-25{" "}
        <span className="text-white">{u.concentration_top25_pct.toFixed(0)}%</span> of priced flow
      </p>
      <div className="mt-3 flex flex-wrap gap-1.5">
        {cohorts.map(([cohort, count]) => (
          <span key={cohort} className="rounded-full border border-white/10 px-2 py-0.5 text-[11px] text-pl-muted">
            {COHORT_LABEL[cohort] ?? cohort} <span className="text-white">{count}</span>
          </span>
        ))}
      </div>
      <ul className="mt-4 grid gap-2">
        {u.top_wallets.slice(0, 8).map((w) => (
          <li key={w.wallet} className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
            <Link
              href={`/morpho/wallet/${encodeURIComponent(w.wallet)}`}
              className="font-mono text-xs underline decoration-white/15 underline-offset-4 hover:text-pl-lime"
            >
              {short(w.wallet)}
            </Link>
            <span className="rounded border border-white/10 px-1.5 py-0.5 text-[11px] text-pl-muted">
              {COHORT_LABEL[w.cohort] ?? w.cohort}
            </span>
            <span className="text-pl-muted">
              {w.tx_count} txs{w.flow_usd !== undefined ? ` · ${usd(w.flow_usd)} flow` : ""}
              {w.realized_pnl_usd !== undefined ? ` · ${signedUsd(w.realized_pnl_usd)} realized` : ""}
            </span>
            <ReconcileBadge user={w} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function Vaults({ report }: { report: ProtocolIntelReport }) {
  if (report.vaults.length === 0) return null;
  return (
    <section data-report-section className="card p-5">
      <div className="flex items-center gap-2">
        <Vault className="h-4 w-4 text-pl-lime" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Curator / vault rotation</h2>
      </div>
      <ul className="mt-3 grid gap-3">
        {report.vaults.slice(0, 8).map((v) => (
          <li key={v.vault}>
            <div className="flex flex-wrap items-baseline gap-x-2 text-sm">
              <span className="font-semibold">{v.name}</span>
              <span className="text-pl-muted">
                {v.actions_total} action(s) · net {signedUsd(v.net_flow_usd)}
              </span>
            </div>
            <ul className="mt-1 grid gap-0.5 pl-4 text-xs text-pl-muted">
              {v.allocation_changes.slice(0, 3).map((c) => (
                <li key={c.market_id}>
                  {c.direction === "into" ? "→ into" : c.direction === "out_of" ? "← out of" : "↔ churn"}{" "}
                  <span className="font-mono">{short(c.market_id, 8, 4)}</span> ({c.supplies} supply /{" "}
                  {c.withdraws} withdraw{c.delta_usd !== undefined ? `, ${signedUsd(c.delta_usd)}` : ""})
                </li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Provenance is a feature: every number ships with its caveats. */
function DataQualityFooter({ report }: { report: ProtocolIntelReport }) {
  const dq = report.data_quality;
  return (
    <section data-report-section className="card p-5 text-xs text-pl-muted">
      <h2 className="text-[11px] font-semibold uppercase tracking-widest">Data quality</h2>
      <p className="mt-2">
        {dq.priced_tx_pct.toFixed(1)}% of txs priced · {dq.usd_attributed_action_pct.toFixed(1)}% of actions
        USD-attributed · {dq.unresolved_markets} unresolved market id(s) · {dq.reconciled_wallets} wallet(s)
        reconciliation-verified against chain state.
      </p>
      {dq.caveats.length > 0 && (
        <ul className="mt-2 grid gap-1">
          {dq.caveats.map((c) => (
            <li key={c}>⚠ {c}</li>
          ))}
        </ul>
      )}
    </section>
  );
}

// ── page ─────────────────────────────────────────────────────────────────────

export function MorphoDashboard() {
  const state = useProtocolIntel();

  if (state.isLoading) {
    return (
      <>
        <Topbar />
        <main className="mx-auto max-w-6xl px-5 py-10">
          <div className="grid gap-4">
            <div className="card h-24 animate-pulse" />
            <div className="card h-64 animate-pulse" />
            <div className="card h-48 animate-pulse" />
          </div>
        </main>
      </>
    );
  }

  if (state.error || !state.data) {
    return (
      <>
        <Topbar />
        <main className="mx-auto max-w-6xl px-5 py-16">
          <div className="card flex items-center gap-3 p-6">
            <AlertTriangle className="h-5 w-5 text-pl-warning" />
            <div>
              <div className="text-sm font-semibold">Protocol intelligence unavailable</div>
              <div className="text-xs text-pl-muted">{state.error ?? "Unknown error"}</div>
            </div>
          </div>
        </main>
      </>
    );
  }

  const report = state.data;
  return (
    <>
      <Topbar />
      <main className="mx-auto max-w-6xl px-5 py-8">
        <header className="mb-6">
          <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <h1 className="text-2xl font-semibold">{report.protocol.name}</h1>
            <span className="text-xs uppercase tracking-widest text-pl-muted">protocol intelligence</span>
            {report._sample && (
              <span className="rounded border border-pl-warning/40 px-2 py-0.5 text-[11px] text-pl-warning">
                sample data
              </span>
            )}
          </div>
          <p className="mt-1 text-sm text-pl-muted">
            {report.observed_txs} transactions · {report.users.unique} users ·{" "}
            {report.data_quality.priced_tx_pct.toFixed(0)}% priced
            {report.usage.net_usd_total != null ? ` · ${usd(report.usage.net_usd_total)} net priced flow` : ""}
          </p>
        </header>

        <div className="grid gap-4">
          <Headlines report={report} />
          <RiskFlags report={report} />
          <Markets markets={report.markets} />
          <div className="grid gap-4 lg:grid-cols-2">
            <Liquidations report={report} />
            <UsersPanel report={report} />
          </div>
          <Vaults report={report} />
          <DataQualityFooter report={report} />
        </div>
      </main>
    </>
  );
}
