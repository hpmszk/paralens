"use client";

import { useMemo, useState } from "react";
import type { TxReport } from "@/features/txn/lib/types/tx-report";
import { AddressLink } from "@/features/txn/components/AddressLink";
import { moneyText, signedMoneyText, signedQuantity } from "@/features/txn/lib/format";

export function InventoryTable({ report }: { report: TxReport }) {
  const [direction, setDirection] = useState<"All" | "Inflow" | "Outflow">("All");
  const rows = useMemo(() => {
    const filtered = direction === "All" ? report.inventory_deltas : report.inventory_deltas.filter((row) => row.direction === direction);
    return filtered.slice().sort((a, b) => Number(b.usd.available) - Number(a.usd.available));
  }, [direction, report.inventory_deltas]);

  return (
    <section data-report-section className="card p-5 sm:p-6">
      <div className="flex flex-col justify-between gap-4 sm:flex-row sm:items-center">
        <div>
          <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">Inventory deltas</div>
          <h2 className="mt-2 text-2xl font-semibold tracking-tight">Asset movement detail</h2>
        </div>
        <div className="flex min-w-[220px] justify-between border border-white/10 bg-black/20 p-1 text-xs">
          {(["All", "Inflow", "Outflow"] as const).map((item) => (
            <button key={item} onClick={() => setDirection(item)} className={`min-w-[68px] px-3 py-1.5 text-center transition ${direction === item ? "bg-white text-black" : "text-pl-muted hover:text-white"}`}>{item}</button>
          ))}
        </div>
      </div>
      <div className="mt-5 overflow-x-auto">
        <table className="w-full min-w-[760px] text-left text-sm">
          <thead className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">
            <tr className="border-b border-white/10">
              <th className="py-3 pr-4 font-medium">Flow</th>
              <th className="py-3 pr-4 font-medium">Asset</th>
              <th className="py-3 pr-4 font-medium">Quantity</th>
              <th className="py-3 pr-4 font-medium">Value</th>
              <th className="py-3 pr-4 font-medium">Subject</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row, index) => {
              const isInflow = row.direction === "Inflow";
              const hasValue = row.usd.available;
              return (
                <tr key={`${row.asset_lane}-${row.direction}-${index}`} className="border-b border-white/[0.06] text-white/86 odd:bg-white/[0.01]">
                  <td className="py-3 pr-4">
                    <span className={`inline-flex min-w-20 items-center justify-center px-2.5 py-1 text-xs font-medium ${isInflow ? "bg-pl-lime/10 text-pl-lime" : "bg-pl-danger/10 text-pl-danger"}`}>
                      {isInflow ? "+ In" : "- Out"}
                    </span>
                  </td>
                  <td className="py-3 pr-4 font-medium">{row.asset_label}</td>
                  <td className={`max-w-60 truncate py-3 pr-4 font-mono text-xs ${hasValue ? (isInflow ? "text-pl-lime" : "text-pl-danger") : "text-pl-muted"}`}>{signedQuantity(row.quantity, row.direction)}</td>
                  <td className={`py-3 pr-4 font-mono text-xs font-semibold ${hasValue ? (isInflow ? "text-pl-lime" : "text-pl-danger") : "text-pl-muted"}`}>
                    {hasValue ? signedMoneyText(row.usd, isInflow ? "positive" : "negative") : moneyText(row.usd)}
                  </td>
                  <td className="py-3 pr-4 font-mono text-xs text-pl-muted"><AddressLink address={row.subject} /></td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}

