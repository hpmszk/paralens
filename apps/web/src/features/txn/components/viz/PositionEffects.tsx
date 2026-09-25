import type { TxReport } from "@/features/txn/lib/types/tx-report";
import type { ViewProfile } from "@/features/txn/lib/view-profile";
import { MotifConstellation } from "@/features/txn/components/viz/MotifConstellation";
import { AddressLink } from "@/features/txn/components/AddressLink";

export function PositionEffects({ report, profile }: { report: TxReport; profile: ViewProfile }) {
  if (!report.position_effects.length) return <MotifConstellation report={report} profile={profile} />;
  return (
    <section data-report-section className="card p-5 sm:p-6">
      <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">Position effects</div>
      <h2 className="mt-2 text-2xl font-semibold tracking-tight">DeFi state changes</h2>
      <div className="mt-6 grid gap-3 md:grid-cols-2">
        {report.position_effects.map((effect, index) => (
          <div key={`${effect.kind}-${index}`} className="border border-pl-purple/25 bg-pl-purple/10 p-5">
            <div className="text-sm font-semibold">{effect.kind}</div>
            <div className="mt-2 text-sm text-pl-muted">{effect.effect}</div>
            {effect.subject ? <AddressLink address={effect.subject} className="mt-4 font-mono text-xs text-pl-muted" /> : null}
          </div>
        ))}
      </div>
    </section>
  );
}

