import type { TxReport } from "@/features/txn/lib/types/tx-report";
import type { ViewProfile } from "@/features/txn/lib/view-profile";

export function MotifConstellation({ report, profile }: { report: TxReport; profile: ViewProfile }) {
  const grouped = new Map<number, string[]>();
  for (const motif of report.motifs) {
    grouped.set(motif.scope_id, [...(grouped.get(motif.scope_id) ?? []), motif.kind]);
  }
  return (
    <section data-report-section className="card p-5 sm:p-6">
      <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">{profile.title}</div>
      <h2 className="mt-2 text-2xl font-semibold tracking-tight">Motif constellation</h2>
      <div className="mt-6 grid gap-3 md:grid-cols-2 xl:grid-cols-3">
        {Array.from(grouped.entries()).slice(0, 12).map(([scope, kinds]) => {
          const counts = kinds.reduce<Record<string, number>>((acc, kind) => ({ ...acc, [kind]: (acc[kind] ?? 0) + 1 }), {});
          return (
            <div key={scope} className="border border-white/10 bg-white/[0.035] p-4">
              <div className="font-mono text-xs text-pl-muted">scope #{scope}</div>
              <div className="mt-3 flex flex-wrap gap-2">
                {Object.entries(counts).map(([kind, count]) => <span key={kind} className="bg-pl-purple/15 px-3 py-1 text-xs text-white/85">{kind}{count > 1 ? ` ×${count}` : ""}</span>)}
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}

