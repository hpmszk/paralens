"use client";

import { useState } from "react";
import type { TxReport } from "@/features/txn/lib/types/tx-report";

export function AdvancedDrawer({ report }: { report: TxReport }) {
  const [open, setOpen] = useState(false);
  const stats = report.pipeline_stats;
  return (
    <section data-report-section className="card p-5 sm:p-6">
      <button onClick={() => setOpen((value) => !value)} className="flex w-full items-center justify-between text-left">
        <div>
          <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">Advanced</div>
          <h2 className="mt-2 text-2xl font-semibold tracking-tight">Pipeline depth</h2>
        </div>
        <span className="border border-white/10 px-3 py-1 text-sm text-pl-muted">{open ? "Hide" : "Show"}</span>
      </button>
      {open ? (
        <div className="mt-5 grid gap-4 lg:grid-cols-2">
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            {Object.entries(stats).map(([key, value]) => (
              <div key={key} className="border border-white/10 bg-white/[0.035] p-4">
                <div className="font-mono text-xl">{value}</div>
                <div className="mt-1 text-xs capitalize text-pl-muted">{key.replaceAll("_", " ")}</div>
              </div>
            ))}
          </div>
          <pre className="max-h-80 overflow-auto border border-white/10 bg-black/35 p-4 text-xs leading-5 text-white/72">
            {JSON.stringify(report, null, 2)}
          </pre>
        </div>
      ) : null}
    </section>
  );
}

