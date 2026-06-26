"use client";

import { FormEvent, useEffect, useRef, useState } from "react";
import { useRouter } from "next/navigation";
import gsap from "gsap";
import { ArrowRight, Sparkles } from "lucide-react";
import { examples } from "@/dashboard/lib/examples";
import { txHashPath } from "@/dashboard/lib/format";

export function SearchPanel() {
  const router = useRouter();
  const [txHash, setTxHash] = useState(examples[0]?.hash ?? "");
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const ctx = gsap.context(() => {
      gsap.from("[data-hero]", { y: 22, opacity: 0, duration: 0.8, ease: "power3.out", stagger: 0.08 });
    }, rootRef);
    return () => ctx.revert();
  }, []);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!txHash.trim()) return;
    router.push(txHashPath(txHash));
  }

  return (
    <div ref={rootRef} className="hairline-grid min-h-[calc(100vh-65px)] overflow-hidden px-5 py-16">
      <section className="mx-auto max-w-5xl pt-12 text-center">
        <div data-hero className="mx-auto mb-6 inline-flex items-center gap-2 border border-white/10 bg-white/5 px-3 py-1 text-xs uppercase tracking-[0.18em] text-pl-muted">
          <Sparkles size={14} className="text-pl-lime" /> Live ParaLens API · Ethereum mainnet
        </div>
        <h1 data-hero className="mx-auto max-w-4xl text-balance text-5xl font-semibold tracking-[-0.05em] text-white sm:text-7xl">
          Deterministic transaction intelligence.
        </h1>
        <p data-hero className="mx-auto mt-6 max-w-2xl text-balance text-base leading-7 text-pl-muted sm:text-lg">
          Paste a tx hash and ParaLens turns trace reconstruction, classification, economics, motifs, and attribution into a focused visual report.
        </p>

        <form data-hero onSubmit={onSubmit} className="mx-auto mt-10 flex max-w-3xl flex-col gap-3 border border-white/10 bg-black/35 p-2 shadow-2xl shadow-black/40 backdrop-blur-xl sm:flex-row">
          <input
            aria-label="Ethereum transaction hash"
            value={txHash}
            onChange={(event) => setTxHash(event.target.value)}
            placeholder="0x..."
            className="min-h-14 flex-1 bg-white/[0.04] px-5 font-mono text-sm text-white outline-none ring-1 ring-transparent transition placeholder:text-white/25 focus:ring-pl-lime/50"
          />
          <button className="group inline-flex min-h-14 items-center justify-center gap-2 bg-white px-5 text-sm font-semibold text-black transition hover:bg-pl-lime">
            Analyze <ArrowRight size={16} className="transition group-hover:translate-x-0.5" />
          </button>
        </form>

        <div data-hero className="mx-auto mt-5 grid max-w-3xl gap-3 text-left sm:grid-cols-3">
          {examples.map((example) => (
            <button
              key={example.hash}
              onClick={() => router.push(txHashPath(example.hash))}
              className="border border-white/10 bg-white/[0.04] p-4 transition hover:-translate-y-0.5 hover:border-pl-purple/45 hover:bg-white/[0.07]"
            >
              <div className="text-sm font-medium text-white">{example.label}</div>
              <div className="mt-1 text-xs leading-5 text-pl-muted">{example.description}</div>
            </button>
          ))}
        </div>
      </section>
    </div>
  );
}

