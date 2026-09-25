import type { TxReport } from "@/features/txn/lib/types/tx-report";
import { AddressLink } from "@/features/txn/components/AddressLink";

export function DeployCard({ report }: { report: TxReport }) {
  return (
    <section data-report-section className="card p-6">
      <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">Deployment visual</div>
      <div className="mt-6 grid gap-4 lg:grid-cols-3">
        <Node label="Creator" address={report.tx.signer} />
        <Node label="Created contract" address={report.tx.to} fallback="Contract creation tx" accent />
        <Node label="Engine proof" value={`${report.pipeline_stats.frames} frames · ${report.pipeline_stats.logs} logs`} />
      </div>
    </section>
  );
}

function Node({ label, value, address, fallback, accent }: { label: string; value?: string; address?: string; fallback?: string; accent?: boolean }) {
  return (
    <div className={`border p-5 ${accent ? "border-pl-purple/40 bg-pl-purple/10" : "border-white/10 bg-white/[0.035]"}`}>
      <div className="text-xs text-pl-muted">{label}</div>
      <div className="mt-3 font-mono text-sm">
        {address ? <AddressLink address={address} head={8} tail={6} /> : value ?? fallback}
      </div>
    </div>
  );
}

