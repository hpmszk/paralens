import Link from "next/link";
import { ExternalLink } from "lucide-react";
import { Logo } from "@/components/Logo";
import { TxSearchBar } from "@/features/txn/components/shell/TxSearchBar";
import type { TxReport } from "@/features/txn/lib/types/tx-report";
import { formatBlock, shortAddress } from "@/features/txn/lib/format";

export function Topbar({
  report,
  showSearch,
  currentHash,
}: {
  report?: TxReport;
  showSearch?: boolean;
  currentHash?: string;
}) {
  return (
    <header className="sticky top-0 z-30 border-b border-white/10 bg-pl-bg/75 backdrop-blur-xl">
      <div className="mx-auto flex max-w-7xl flex-col gap-3 px-5 py-4 lg:flex-row lg:items-center lg:gap-4">
        <div className="flex shrink-0 items-center justify-between gap-4 lg:justify-start">
          <div className="flex items-center gap-4">
            <Link href="/txn" className="flex items-center gap-3 text-sm">
              <Logo size={22} />
              <span className="hidden text-xl font-extralight text-input sm:inline" aria-hidden>/</span>
              <span className="hidden font-medium sm:inline">Transaction explorer</span>
            </Link>
            <a
              href="/docs"
              className="hidden border border-white/20 px-2.5 py-1 text-[11px] uppercase font-mono tracking-[0.04em] text-white/70 transition hover:border-white/60 hover:text-white md:inline-flex"
            >
              API Docs
            </a>
          </div>
          {report ? (
            <a
              className="flex items-center gap-1 text-xs text-white/80 transition hover:text-pl-lime lg:hidden"
              href={report.tx.etherscan_url}
              target="_blank"
              rel="noreferrer"
            >
              {shortAddress(report.tx.hash)} <ExternalLink size={13} />
            </a>
          ) : null}
        </div>

        {showSearch ? (
          <TxSearchBar
            key={currentHash ?? report?.tx.hash ?? "search"}
            currentHash={currentHash ?? report?.tx.hash}
            className="w-full lg:max-w-xl lg:flex-[1.2]"
          />
        ) : null}

        <div className="hidden shrink-0 items-center gap-4 text-xs text-pl-muted lg:ml-auto lg:flex">
          {report ? <span className="hidden xl:inline">Block {formatBlock(report.tx.block_number)}</span> : null}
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
