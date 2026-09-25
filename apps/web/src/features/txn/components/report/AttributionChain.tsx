import { AlertCircle, ArrowRight } from "lucide-react";
import type { TxReport } from "@/features/txn/lib/types/tx-report";
import { AddressLink } from "@/features/txn/components/AddressLink";

export function AttributionChain({ report }: { report: TxReport }) {
  const chain = [
    { label: "Signer", value: report.attribution.tx_signer },
    { label: "Authority", value: report.attribution.authority_subject },
    { label: "Operating", value: report.attribution.operating_subject ?? report.classification.actor },
  ].filter((item) => item.value);

  return (
    <section className="card p-5 sm:p-6">
      <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">Attribution</div>
      <h2 className="mt-2 text-2xl font-semibold tracking-tight">Who acted</h2>
      <div className="mt-6 flex flex-col gap-3">
        {chain.map((item, index) => (
          <div key={`${item.label}-${item.value}`} className="flex items-center gap-3">
            <div className="flex-1 border border-white/10 bg-white/[0.035] p-4">
              <div className="text-xs text-pl-muted">{item.label}</div>
              <AddressLink address={item.value} head={8} tail={6} className="mt-1 font-mono text-sm" />
            </div>
            {index < chain.length - 1 ? <ArrowRight className="hidden text-pl-muted sm:block" size={18} /> : null}
          </div>
        ))}
      </div>
      {!report.classification.actor_matches_signer ? (
        <div className="mt-5 flex gap-3 border border-pl-warning/25 bg-pl-warning/10 p-4 text-sm leading-6 text-pl-warning">
          <AlertCircle className="mt-0.5 shrink-0" size={17} />
          The elected economic actor differs from the transaction signer, so attribution is more important than tx.from alone.
        </div>
      ) : null}
      {report.economics.warnings.length ? (
        <div className="mt-3 flex flex-wrap gap-2">
          {report.economics.warnings.map((warning) => (
            <span key={warning} className="bg-white/10 px-3 py-1 text-xs text-pl-muted">{warning}</span>
          ))}
        </div>
      ) : null}
    </section>
  );
}

