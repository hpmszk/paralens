import type { TxReport } from "@/features/txn/lib/types/tx-report";
import type { ViewProfile } from "@/features/txn/lib/view-profile";
import { AddressLink } from "@/features/txn/components/AddressLink";
import { signedMoneyText } from "@/features/txn/lib/format";

export function MovementLanes({ report, profile }: { report: TxReport; profile: ViewProfile }) {
  const rows = report.inventory_deltas.slice(0, 8);
  return (
    <section data-report-section className="card p-5 sm:p-6">
      <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">{profile.title}</div>
      <h2 className="mt-2 text-2xl font-semibold tracking-tight">Transfer lanes</h2>
      <div className="mt-6 space-y-3">
        {rows.map((row, index) => {
          const isInflow = row.direction === "Inflow";
          return (
            <div key={`${row.asset_lane}-${index}`} className="grid gap-3 border border-white/10 bg-white/[0.035] p-4 sm:grid-cols-[1fr_auto_1fr] sm:items-center">
              <AddressLink address={row.subject} head={8} tail={6} className="font-mono text-xs text-pl-muted" />
              <div className={`px-3 py-1 text-xs font-semibold ${isInflow ? "bg-pl-lime/15 text-pl-lime" : "bg-pl-danger/15 text-pl-danger"}`}>{isInflow ? "+ In" : "- Out"}</div>
              <div className="text-right text-sm">
                <span className="font-medium">{row.asset_label}</span>
                <span className={`ml-2 font-mono text-xs font-semibold ${isInflow ? "text-pl-lime" : "text-pl-danger"}`}>{signedMoneyText(row.usd, isInflow ? "positive" : "negative")}</span>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}

