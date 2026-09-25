"use client";

import Link from "next/link";
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  Droplets,
  Fingerprint,
  ShieldCheck,
} from "lucide-react";
import { Topbar } from "@/dashboard/components/shell/Topbar";
import { useWalletProfile } from "@/dashboard/lib/protocol-api";
import type { WalletProfile } from "@/dashboard/lib/types/protocol-intel";

// ── formatting (mirrors MorphoDashboard) ────────────────────────────────────

function usd(v: number | null | undefined): string {
  if (v === null || v === undefined) return "—";
  const abs = Math.abs(v);
  const s =
    abs >= 1_000_000
      ? `$${(abs / 1_000_000).toFixed(1)}M`
      : abs >= 1_000
        ? `$${(abs / 1_000).toFixed(0)}K`
        : `$${abs.toFixed(0)}`;
  return v < 0 ? `−${s}` : s;
}

function signedUsd(v: number | null | undefined): string {
  if (v === null || v === undefined) return "—";
  return v >= 0 ? `+${usd(v)}` : usd(v);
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

// ── sections ────────────────────────────────────────────────────────────────

function Kpi({ label, value, hint }: { label: string; value: string; hint?: string }) {
  return (
    <div className="card p-4">
      <div className="text-[11px] uppercase tracking-widest text-pl-muted">{label}</div>
      <div className="mt-1 text-lg font-semibold">{value}</div>
      {hint && <div className="mt-0.5 text-xs text-pl-muted">{hint}</div>}
    </div>
  );
}

/** CSS-bar sparkline over the wallet's daily activity — no chart lib. */
function ActivitySparkline({ profile }: { profile: WalletProfile }) {
  const days = profile.daily_activity;
  if (days.length < 2) return null;
  const shown = days.slice(-60);
  const max = Math.max(...shown.map((d) => d.flow_usd), 1);
  return (
    <section data-report-section className="card p-5">
      <div className="flex items-center gap-2">
        <Activity className="h-4 w-4 text-pl-lime" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Daily activity</h2>
        <span className="text-xs text-pl-muted">
          last {shown.length} active day(s) · bar = priced flow
        </span>
      </div>
      <div className="mt-4 flex h-24 items-end gap-[2px]">
        {shown.map((d) => (
          <div
            key={d.date}
            title={`${d.date}: ${d.tx_count} txs · ${usd(d.flow_usd)}`}
            className="min-w-[3px] flex-1 rounded-t bg-pl-lime/60 hover:bg-pl-lime"
            style={{ height: `${Math.max(4, (100 * d.flow_usd) / max)}%` }}
          />
        ))}
      </div>
      <div className="mt-1 flex justify-between text-[10px] text-pl-muted">
        <span>{shown[0]?.date}</span>
        <span>{shown[shown.length - 1]?.date}</span>
      </div>
    </section>
  );
}

function MarketRotation({ profile }: { profile: WalletProfile }) {
  if (profile.market_rotation.length === 0) return null;
  return (
    <section data-report-section className="card p-5">
      <div className="flex items-center gap-2">
        <Droplets className="h-4 w-4 text-pl-lime" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Market rotation</h2>
        <span className="text-xs text-pl-muted">{profile.markets_touched} market(s) touched</span>
      </div>
      <div className="mt-3 overflow-x-auto">
        <table className="w-full min-w-[640px] text-left text-sm">
          <thead>
            <tr className="text-[11px] uppercase tracking-wider text-pl-muted">
              <th className="pb-2 pr-3 font-medium">Market</th>
              <th className="pb-2 pr-3 font-medium">Active</th>
              <th className="pb-2 pr-3 font-medium">Supply</th>
              <th className="pb-2 pr-3 font-medium">Withdraw</th>
              <th className="pb-2 pr-3 font-medium">Borrow</th>
              <th className="pb-2 pr-3 font-medium">Repay</th>
              <th className="pb-2 pr-3 font-medium">Liq</th>
              <th className="pb-2 font-medium">Net flow</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-white/5">
            {profile.market_rotation.slice(0, 12).map((m) => (
              <tr key={m.market_id}>
                <td className="py-2 pr-3 font-mono text-xs">{m.label}</td>
                <td className="py-2 pr-3 text-xs text-pl-muted">
                  {m.first_date}
                  {m.last_date !== m.first_date ? ` → ${m.last_date}` : ""}
                </td>
                <td className="py-2 pr-3">{m.supplies}</td>
                <td className="py-2 pr-3">{m.withdraws}</td>
                <td className="py-2 pr-3">{m.borrows}</td>
                <td className="py-2 pr-3">{m.repays}</td>
                <td className="py-2 pr-3">{m.liquidations}</td>
                <td className="py-2">{m.net_usd !== undefined ? signedUsd(m.net_usd) : "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function Behavior({ profile }: { profile: WalletProfile }) {
  return (
    <section data-report-section className="card p-5">
      <div className="flex items-center gap-2">
        <Fingerprint className="h-4 w-4 text-pl-lime" />
        <h2 className="text-sm font-semibold uppercase tracking-widest">Behavior</h2>
      </div>
      <div className="mt-3 grid gap-4 md:grid-cols-2">
        <div>
          <div className="text-[11px] uppercase tracking-widest text-pl-muted">Intent mix</div>
          <ul className="mt-2 grid gap-1 text-sm">
            {profile.intent_mix.slice(0, 6).map((i) => (
              <li key={i.key} className="flex items-baseline justify-between gap-2">
                <span>{i.key}</span>
                <span className="text-xs text-pl-muted">
                  {i.count} ({i.pct.toFixed(0)}%)
                </span>
              </li>
            ))}
          </ul>
        </div>
        <div>
          <div className="text-[11px] uppercase tracking-widest text-pl-muted">
            Recurring patterns
          </div>
          {profile.top_sequences.length > 0 ? (
            <ul className="mt-2 grid gap-1 text-sm">
              {profile.top_sequences.map(([seq, count]) => (
                <li key={seq} className="flex items-baseline justify-between gap-2">
                  <span className="text-xs">{seq}</span>
                  <span className="text-xs text-pl-muted">×{count}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="mt-2 text-xs text-pl-muted">No recurring 3-tx pattern in the window.</p>
          )}
          {profile.top_episode_summary && (
            <p className="mt-3 text-xs text-pl-muted">
              <span className="text-white">{profile.episodes}</span> multi-tx episode(s); largest:{" "}
              {profile.top_episode_summary}
            </p>
          )}
        </div>
      </div>
      <div className="mt-4 flex flex-wrap gap-x-4 gap-y-1 text-xs text-pl-muted">
        <span>
          batch txs <span className="text-white">{profile.batch_pct.toFixed(0)}%</span>
        </span>
        <span>
          acts for <span className="text-white">{profile.on_behalf_distinct}</span> position owner(s)
        </span>
        <span>
          one-tx-per-block <span className="text-white">{profile.one_tx_per_block_pct.toFixed(0)}%</span>
        </span>
        {profile.median_blocks_between_txs !== undefined && (
          <span>
            median gap <span className="text-white">{profile.median_blocks_between_txs}</span> blocks
          </span>
        )}
      </div>
    </section>
  );
}

function ReconcilePanel({ profile }: { profile: WalletProfile }) {
  const r = profile.reconcile;
  return (
    <section data-report-section className="card flex items-start gap-3 p-5">
      <ShieldCheck
        className={`mt-0.5 h-5 w-5 shrink-0 ${r?.status === "verified" ? "text-pl-lime" : "text-pl-muted"}`}
      />
      <div>
        <div className="text-sm font-semibold">
          {r
            ? r.status === "verified"
              ? "Balances verified against chain state"
              : `${r.drifted_assets} asset(s) drift from chain state`
            : "Not yet reconciliation-checked"}
        </div>
        <div className="mt-0.5 text-xs text-pl-muted">
          {r
            ? r.note
            : "On-chain balance verification runs for leaderboard wallets on the reconcile schedule."}
        </div>
      </div>
    </section>
  );
}

export function WalletDetail({ address }: { address: string }) {
  const state = useWalletProfile(address);

  if (state.isLoading) {
    return (
      <>
        <Topbar />
        <main className="mx-auto max-w-6xl px-5 py-10">
          <div className="grid gap-4">
            <div className="card h-24 animate-pulse" />
            <div className="card h-64 animate-pulse" />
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
              <div className="text-sm font-semibold">Wallet profile unavailable</div>
              <div className="text-xs text-pl-muted">{state.error ?? "Unknown error"}</div>
              <Link href="/morpho" className="mt-2 inline-block text-xs text-pl-lime hover:underline">
                ← back to protocol intelligence
              </Link>
            </div>
          </div>
        </main>
      </>
    );
  }

  const p = state.data;
  const a = p.archetype;
  return (
    <>
      <Topbar />
      <main className="mx-auto max-w-6xl px-5 py-8">
        <header className="mb-6">
          <Link
            href="/morpho"
            className="mb-2 inline-flex items-center gap-1 text-xs text-pl-muted hover:text-pl-lime"
          >
            <ArrowLeft className="h-3 w-3" /> protocol intelligence
          </Link>
          <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <h1 className="font-mono text-xl font-semibold">{p.wallet}</h1>
            <span className="rounded border border-white/10 px-1.5 py-0.5 text-[11px] text-pl-muted">
              {COHORT_LABEL[p.cohort] ?? p.cohort}
            </span>
            {p.reconcile && (
              <span
                className={`rounded border px-1.5 py-0.5 text-[11px] ${
                  p.reconcile.status === "verified"
                    ? "border-pl-lime/40 text-pl-lime"
                    : "border-pl-warning/40 text-pl-warning"
                }`}
              >
                {p.reconcile.status === "verified" ? "verified ✓" : "drift"}
              </span>
            )}
          </div>
          {a && (
            <p className="mt-2 text-sm">
              <span className="font-semibold text-pl-lime">{a.archetype}</span>{" "}
              <span className="text-pl-muted">({a.confidence_pct}% confidence)</span>
              <span className="mt-1 block text-xs text-pl-muted">{a.evidence.join(" · ")}</span>
            </p>
          )}
        </header>

        <div className="grid gap-4">
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-5">
            <Kpi label="Priced flow" value={usd(p.flow_usd)} hint={`net ${signedUsd(p.net_usd)}`} />
            <Kpi
              label="Realized PnL"
              value={signedUsd(p.realized_pnl_usd)}
              hint="in-window FIFO basis"
            />
            <Kpi
              label="Transactions"
              value={String(p.tx_count)}
              hint={`${p.reverted_count} reverted`}
            />
            <Kpi
              label="Active days"
              value={String(p.active_days)}
              hint={`${p.first_date} → ${p.last_date}`}
            />
            <Kpi label="Episodes" value={String(p.episodes)} hint="multi-tx bursts (≤12 blocks)" />
          </div>

          <ActivitySparkline profile={p} />
          <MarketRotation profile={p} />
          <Behavior profile={p} />
          <ReconcilePanel profile={p} />

          <section data-report-section className="card p-5">
            <h2 className="text-sm font-semibold uppercase tracking-widest text-pl-muted">
              Data quality
            </h2>
            <ul className="mt-2 grid gap-1 text-xs text-pl-muted">
              {p.caveats.map((c) => (
                <li key={c}>⚠ {c}</li>
              ))}
            </ul>
          </section>
        </div>
      </main>
    </>
  );
}
