"use client";

import { useEffect, useMemo, useRef } from "react";
import gsap from "gsap";
import { AlertTriangle, RefreshCw } from "lucide-react";
import { Topbar } from "@/features/txn/components/shell/Topbar";
import { HeroSummary } from "@/features/txn/components/report/HeroSummary";
import { EconomicsWaterfall } from "@/features/txn/components/report/EconomicsWaterfall";
import { AttributionChain } from "@/features/txn/components/report/AttributionChain";
import { InventoryTable } from "@/features/txn/components/report/InventoryTable";
import { AdvancedDrawer } from "@/features/txn/components/report/AdvancedDrawer";
import { ExecutionTimeline } from "@/features/txn/components/report/ExecutionTimeline";
import { ProfileVisual } from "@/features/txn/components/viz/ProfileVisual";
import { useAnalyze } from "@/features/txn/lib/api";
import { resolveViewProfile } from "@/features/txn/lib/view-profile";

const loadingSteps = ["Reconstructing trace", "Classifying intent", "Pricing value flow", "Rendering report"];

export function TxDashboard({ hash }: { hash: string }) {
  const state = useAnalyze(hash);
  const rootRef = useRef<HTMLDivElement>(null);
  const profile = useMemo(() => (state.data ? resolveViewProfile(state.data) : null), [state.data]);

  useEffect(() => {
    if (!state.data || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const ctx = gsap.context(() => {
      gsap.from("[data-report-section]", { y: 18, opacity: 0, duration: 0.7, ease: "power3.out", stagger: 0.08 });
    }, rootRef);
    return () => ctx.revert();
  }, [state.data]);

  if (state.isLoading) {
    return (
      <>
        <Topbar showSearch currentHash={hash} />
        <main className="mx-auto max-w-7xl px-5 py-10">
          <div className="grid gap-4">
            <div className="card h-52 animate-pulse" />
            <div className="grid gap-4 lg:grid-cols-3">
              {loadingSteps.map((step) => (
                <div key={step} className="card p-5">
                  <div className="h-2 w-16 bg-pl-lime/30" />
                  <div className="mt-8 text-sm text-pl-muted">{step}...</div>
                </div>
              ))}
            </div>
          </div>
        </main>
      </>
    );
  }

  if (state.error || !state.data || !profile) {
    return (
      <>
        <Topbar showSearch currentHash={hash} />
        <main className="mx-auto max-w-3xl px-5 py-24">
          <div className="card p-8 text-center">
            <AlertTriangle className="mx-auto text-pl-danger" />
            <h1 className="mt-5 text-2xl font-semibold">Unable to analyze this transaction</h1>
            <p className="mt-3 text-sm leading-6 text-pl-muted">{state.error ?? "No report returned."}</p>
            <button onClick={() => window.location.reload()} className="mt-6 inline-flex items-center gap-2 bg-white px-5 py-3 text-sm font-semibold text-black transition hover:bg-pl-lime">
              <RefreshCw size={15} /> Retry
            </button>
          </div>
        </main>
      </>
    );
  }

  return (
    <div ref={rootRef}>
      <Topbar report={state.data} showSearch currentHash={hash} />
      <main className="mx-auto max-w-7xl space-y-5 px-5 py-8">
        <HeroSummary report={state.data} profile={profile} />
        <ProfileVisual report={state.data} profile={profile} />
        <ExecutionTimeline report={state.data} />
        <div data-report-section className="grid gap-5 xl:grid-cols-[1.4fr_0.9fr]">
          <EconomicsWaterfall report={state.data} profile={profile} />
          <AttributionChain report={state.data} />
        </div>
        <InventoryTable report={state.data} />
        <AdvancedDrawer report={state.data} />
      </main>
    </div>
  );
}

