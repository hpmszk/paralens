import { BadgeCheck, Copy, GitBranch } from "lucide-react";
import type { TxReport } from "@/features/txn/lib/types/tx-report";
import type { ViewProfile } from "@/features/txn/lib/view-profile";
import { AddressLink } from "@/features/txn/components/AddressLink";
import { accentClass } from "@/features/txn/lib/view-profile";
import { compactTokenList, formatBlock, shortAddress } from "@/features/txn/lib/format";

export function HeroSummary({ report, profile }: { report: TxReport; profile: ViewProfile }) {
  const actor = report.classification.actor ?? report.economics.subject ?? report.tx.signer;
  return (
    <section data-report-section className={`card overflow-hidden rounded-none border ${accentClass(profile.accent, "border")} p-6 sm:p-8`}>
      <div className="flex flex-col gap-6 lg:flex-row lg:items-end lg:justify-between">
        <div>
          <div className="flex flex-wrap items-center gap-2 text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">
            <span>{report.chain.name}</span>
            <span>Block {formatBlock(report.tx.block_number)}</span>
            <span>{profile.kind}</span>
          </div>
          <h1 className="mt-4 text-balance text-4xl font-semibold tracking-[-0.045em] sm:text-6xl">
            {report.classification.intent_label}
          </h1>
          <p className="mt-4 max-w-3xl text-sm leading-6 text-pl-muted sm:text-base">{profile.lead}</p>
        </div>
        <div className="grid min-w-72 gap-2 border border-white/10 bg-black/25 p-4 text-sm">
          <div className="flex items-center justify-between gap-6"><span className="text-pl-muted">Status</span><span className="inline-flex items-center gap-1 text-pl-lime"><BadgeCheck size={15} /> {report.classification.status}</span></div>
          <div className="flex items-center justify-between gap-6"><span className="text-pl-muted">Confidence</span><span>{report.classification.confidence}</span></div>
          <div className="flex items-center justify-between gap-6"><span className="text-pl-muted">Actor</span><AddressLink address={actor} className="font-mono" /></div>
        </div>
      </div>

      <div className="mt-7 grid gap-3 md:grid-cols-3">
        <Metric label="Token in" value={compactTokenList(report.economics.token_in)} />
        <Metric label="Token out" value={compactTokenList(report.economics.token_out)} />
        <Metric label="Motifs" value={`${report.motifs.length} structural signals`} icon={<GitBranch size={15} />} />
      </div>

      <button
        onClick={() => navigator.clipboard?.writeText(report.tx.hash)}
        className="mt-5 inline-flex items-center gap-2 border border-white/10 px-3 py-1.5 font-mono text-xs text-pl-muted transition hover:border-white/25 hover:text-white"
      >
        <Copy size={13} /> {shortAddress(report.tx.hash, 10, 8)}
      </button>
    </section>
  );
}

function Metric({ label, value, icon }: { label: string; value: string; icon?: React.ReactNode }) {
  return (
    <div className="border border-white/10 bg-white/[0.035] p-4">
      <div className="mb-2 flex items-center gap-2 text-xs uppercase font-mono tracking-[0.04em] text-pl-muted">{icon}{label}</div>
      <div className="line-clamp-2 text-sm leading-6 text-white/90">{value}</div>
    </div>
  );
}

