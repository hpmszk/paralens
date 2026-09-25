"use client";

import { FormEvent, useState } from "react";
import { useRouter } from "next/navigation";
import { ArrowRight, Search } from "lucide-react";
import { txHashPath } from "@/features/txn/lib/format";

type TxSearchBarProps = {
  currentHash?: string;
  className?: string;
};

export function TxSearchBar({ currentHash, className = "" }: TxSearchBarProps) {
  const router = useRouter();
  const [txHash, setTxHash] = useState("");

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const next = txHash.trim();
    if (!next) return;
    router.push(txHashPath(next));
  }

  return (
    <form
      onSubmit={onSubmit}
      className={`flex min-w-0 flex-1 items-center gap-2 border border-white/10 bg-black/40 p-1 ${className}`}
    >
      <Search size={15} className="ml-2 shrink-0 text-white/35" aria-hidden />
      <input
        aria-label="Search another transaction hash"
        value={txHash}
        onChange={(event) => setTxHash(event.target.value)}
        placeholder={currentHash ? `Analyze another tx…` : "0x…"}
        className="min-w-0 flex-1 bg-transparent py-2 pl-1 pr-2 font-mono text-xs text-white outline-none placeholder:text-white/30 sm:text-sm"
      />
      <button
        type="submit"
        disabled={!txHash.trim()}
        className="inline-flex shrink-0 items-center gap-1 bg-white px-3 py-2 text-[11px] font-semibold uppercase font-mono tracking-[0.04em] text-black transition hover:bg-pl-lime disabled:cursor-not-allowed disabled:opacity-40"
      >
        <span className="hidden sm:inline">Analyze</span>
        <ArrowRight size={14} />
      </button>
    </form>
  );
}
