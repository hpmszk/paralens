import Link from "next/link";
import { ExternalLink } from "lucide-react";
import type { TxReport } from "@/dashboard/lib/types/tx-report";
import { formatBlock, shortAddress } from "@/dashboard/lib/format";

export function Topbar({ report }: { report?: TxReport }) {
  return (
    <header className="sticky top-0 z-30 border-b border-white/10 bg-pl-bg/75 backdrop-blur-xl">
      <div className="mx-auto flex max-w-7xl items-center justify-between px-5 py-4">
        <div className="flex items-center gap-4">
          <Link href="/txn" className="flex items-center gap-3 text-sm font-semibold tracking-tight uppercase">
            <img src="/paralens-logo.jpg" alt="Paralens" className="h-7 w-auto object-contain" />
            <span>ParaLens Txn</span>
          </Link>
          <Link
            href="/docs"
            className="hidden border border-white/20 px-2.5 py-1 text-[10px] uppercase tracking-[0.2em] text-white/70 transition hover:border-white/60 hover:text-white md:inline-flex"
          >
            API Docs
          </Link>
        </div>
        <div className="flex items-center gap-4 text-xs text-pl-muted">
          {report ? <span className="hidden sm:inline">Block {formatBlock(report.tx.block_number)}</span> : null}
          {report ? (
            <a className="flex items-center gap-1 text-white/80 transition hover:text-pl-lime" href={report.tx.etherscan_url} target="_blank" rel="noreferrer">
              {shortAddress(report.tx.hash)} <ExternalLink size={13} />
            </a>
          ) : null}
        </div>
      </div>
    </header>
  );
}

