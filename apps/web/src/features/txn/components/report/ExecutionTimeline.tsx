"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import gsap from "gsap";
import { ArrowDownRight, ArrowUpRight, ChevronDown, ChevronUp } from "lucide-react";
import type { ExecutionStepRow, StepAssetFlow, TxReport } from "@/features/txn/lib/types/tx-report";
import { AddressLink } from "@/features/txn/components/AddressLink";
import { moneyText } from "@/features/txn/lib/format";

export function ExecutionTimeline({ report }: { report: TxReport }) {
  const ref = useRef<HTMLDivElement>(null);
  const [showInternal, setShowInternal] = useState(false);
  const steps = report.steps ?? [];

  const internalCount = useMemo(
    () => steps.filter((step) => step.mechanism).length,
    [steps],
  );

  const visibleSteps = useMemo(
    () => steps.filter((step) => showInternal || !step.mechanism),
    [steps, showInternal],
  );

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const ctx = gsap.context(() => {
      gsap.from("[data-step]", {
        x: -12,
        opacity: 0,
        duration: 0.55,
        ease: "power3.out",
        stagger: 0.06,
      });
    }, ref);
    return () => ctx.revert();
    // Re-run when the set of rendered steps changes (tx switch or toggle).
  }, [report.tx.hash, showInternal]);

  if (steps.length === 0) return null;

  return (
    <section ref={ref} data-report-section className="card p-5 sm:p-6">
      <div className="flex flex-col justify-between gap-4 sm:flex-row sm:items-center">
        <div>
          <div className="text-xs uppercase tracking-[0.2em] text-pl-muted">Execution</div>
          <h2 className="mt-2 text-2xl font-semibold tracking-tight">What happened, step by step</h2>
        </div>
        {internalCount > 0 && (
          <button
            onClick={() => setShowInternal((value) => !value)}
            className="inline-flex items-center gap-2 border border-white/10 bg-black/20 px-3 py-1.5 text-xs text-pl-muted transition hover:text-white"
          >
            {showInternal ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
            {showInternal ? "Hide internal steps" : `Show ${internalCount} internal step${internalCount > 1 ? "s" : ""}`}
          </button>
        )}
      </div>

      <ol className="mt-6 space-y-3">
        {visibleSteps.map((step) => (
          <StepCard key={step.index} step={step} />
        ))}
      </ol>
    </section>
  );
}

function StepCard({ step }: { step: ExecutionStepRow }) {
  const dim = step.mechanism;
  const valueAvailable = step.value_usd.available;

  return (
    <li
      data-step
      className={`relative border border-white/10 p-4 pl-12 transition ${
        dim ? "bg-white/[0.015] opacity-70" : "bg-white/[0.035]"
      }`}
    >
      {/* index node */}
      <span
        className={`absolute left-3 top-4 flex h-6 w-6 items-center justify-center rounded-full text-[11px] font-semibold ${
          dim ? "bg-white/5 text-pl-muted" : "bg-pl-purple/15 text-pl-purple"
        }`}
      >
        {step.index}
      </span>

      <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-sm font-semibold tracking-tight">{step.label}</span>
            {step.protocol && (
              <span className="inline-flex items-center px-2 py-0.5 text-[11px] font-medium bg-pl-lime/10 text-pl-lime">
                {step.protocol}
              </span>
            )}
            {dim && (
              <span className="inline-flex items-center px-2 py-0.5 text-[11px] font-medium bg-white/5 text-pl-muted">
                internal
              </span>
            )}
            <span className="text-[11px] uppercase tracking-[0.16em] text-pl-muted">{step.kind}</span>
          </div>

          <p className="mt-2 text-sm leading-6 text-white/80">{step.narrative}</p>

          {(step.outputs?.length > 0 || step.inputs?.length > 0) && (
            <div className="mt-3 flex flex-wrap gap-x-5 gap-y-1.5">
              {step.outputs?.map((flow, i) => (
                <FlowChip key={`out-${i}`} flow={flow} direction="out" />
              ))}
              {step.inputs?.map((flow, i) => (
                <FlowChip key={`in-${i}`} flow={flow} direction="in" />
              ))}
            </div>
          )}

          {step.counterparties && step.counterparties.length > 0 && (
            <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-pl-muted">
              <span className="uppercase tracking-[0.16em]">via</span>
              {step.counterparties.map((cp) => (
                <span key={cp.address} className="inline-flex items-center gap-1.5">
                  <AddressLink address={cp.address} className="text-xs" />
                  {cp.label && <span className="text-pl-warning">{cp.label}</span>}
                </span>
              ))}
            </div>
          )}
        </div>

        <div className="shrink-0 text-right">
          <div className={`font-mono text-sm font-semibold ${valueAvailable ? "text-white" : "text-pl-muted"}`}>
            {moneyText(step.value_usd)}
          </div>
        </div>
      </div>
    </li>
  );
}

function FlowChip({ flow, direction }: { flow: StepAssetFlow; direction: "in" | "out" }) {
  const isIn = direction === "in";
  const tone = isIn ? "text-pl-lime" : "text-pl-danger";
  return (
    <span className="inline-flex items-center gap-1.5 font-mono text-xs">
      {isIn ? <ArrowDownRight size={13} className={tone} /> : <ArrowUpRight size={13} className={tone} />}
      <span className={tone}>
        {isIn ? "+" : "−"}
        {flow.quantity} {flow.asset_label}
      </span>
      {flow.usd.available && <span className="text-pl-muted">({moneyText(flow.usd)})</span>}
    </span>
  );
}
