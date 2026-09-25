"use client";

import { useEffect, useMemo, useRef } from "react";
import gsap from "gsap";
import type { TxReport } from "@/features/txn/lib/types/tx-report";
import type { ViewProfile } from "@/features/txn/lib/view-profile";
import { moneyText, moneyTone, parseUsd, signedMoneyText } from "@/features/txn/lib/format";

export function EconomicsWaterfall({ report, profile }: { report: TxReport; profile: ViewProfile }) {
  const ref = useRef<HTMLDivElement>(null);
  const values = useMemo(
    () => [
      { label: "Value received", value: report.economics.inflow_usd, sign: "positive" as const, tone: "bg-pl-lime" },
      { label: "Net before gas", value: report.economics.net_usd_before_gas, sign: "auto" as const, tone: "bg-pl-purple" },
      { label: "Gas paid", value: report.execution.gas_cost_usd, sign: "negative" as const, tone: "bg-pl-warning" },
      { label: "Net after gas", value: report.economics.net_usd_after_gas, sign: "auto" as const, tone: "bg-white" },
    ],
    [report],
  );
  const max = Math.max(1, ...values.map((item) => Math.abs(parseUsd(item.value) ?? 0)));

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const ctx = gsap.context(() => {
      gsap.from("[data-bar]", { scaleX: 0, transformOrigin: "left", duration: 0.75, ease: "power3.out", stagger: 0.08 });
    }, ref);
    return () => ctx.revert();
  }, [report.tx.hash]);

  return (
    <section ref={ref} className="card p-5 sm:p-6">
      <div className="flex items-start justify-between gap-4">
        <div>
          <div className="text-xs uppercase tracking-[0.2em] text-pl-muted">Economics</div>
          <h2 className="mt-2 text-2xl font-semibold tracking-tight">Money story</h2>
        </div>
        <span className="border border-white/10 px-3 py-1 text-xs text-pl-muted">{profile.title}</span>
      </div>
      <div className="mt-6 space-y-4">
        {values.map((item) => {
          const numeric = Math.abs(parseUsd(item.value) ?? 0);
          const width = item.value.available ? Math.max(8, (numeric / max) * 100) : 6;
          return (
            <div key={item.label}>
              <div className="mb-2 flex items-center justify-between text-sm">
                <span className="text-pl-muted">{item.label}</span>
                <span className={`font-mono font-semibold ${item.sign === "positive" ? "text-pl-lime" : item.sign === "negative" ? "text-pl-danger" : moneyTone(item.value)}`}>
                  {signedMoneyText(item.value, item.sign)}
                </span>
              </div>
              <div className="h-2 overflow-hidden bg-white/10">
                <div data-bar className={`h-full ${item.tone}`} style={{ width: `${width}%`, opacity: item.value.available ? 0.9 : 0.25 }} />
              </div>
            </div>
          );
        })}
      </div>
      {report.economics.realized_pnl.supported ? (
        <div className="mt-5 border border-pl-lime/25 bg-pl-lime/10 p-4 text-sm text-pl-lime">
          Realized PnL supported: {moneyText(report.economics.realized_pnl.net_usd ?? report.economics.realized_pnl.gross_usd)}
        </div>
      ) : null}
    </section>
  );
}

