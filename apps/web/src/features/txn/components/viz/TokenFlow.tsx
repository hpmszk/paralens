"use client";

import { useEffect, useMemo, useRef } from "react";
import gsap from "gsap";
import type { TxReport } from "@/features/txn/lib/types/tx-report";
import { AddressLink } from "@/features/txn/components/AddressLink";
import { etherscanAddressUrl, groupDeltasByAsset, shortAddress, signedMoneyText } from "@/features/txn/lib/format";

export function TokenFlow({ report }: { report: TxReport }) {
  const ref = useRef<SVGSVGElement>(null);
  const subject = report.economics.subject ?? report.classification.actor ?? report.tx.signer;
  const groups = useMemo(() => groupDeltasByAsset(report.inventory_deltas.filter((row) => row.subject === subject)), [report.inventory_deltas, subject]);
  const inflows = groups.filter((group) => group.direction === "Inflow").slice(0, 6);
  const outflows = groups.filter((group) => group.direction === "Outflow").slice(0, 6);

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const ctx = gsap.context(() => {
      gsap.from(".flow-line", { strokeDashoffset: 460, duration: 0.9, ease: "power2.out", stagger: 0.04 });
      gsap.from(".flow-node", { opacity: 0, scale: 0.94, transformOrigin: "center", duration: 0.55, ease: "power3.out", stagger: 0.04 });
    }, ref);
    return () => ctx.revert();
  }, [report.tx.hash]);

  return (
    <section data-report-section className="card p-5 sm:p-6">
      <div className="flex items-start justify-between gap-4">
        <div>
          <div className="text-xs uppercase tracking-[0.2em] text-pl-muted">Dynamic token flow</div>
          <h2 className="mt-2 text-2xl font-semibold tracking-tight">Actor-centered value graph</h2>
        </div>
        <span className="border border-pl-lime/25 bg-pl-lime/10 px-3 py-1 font-mono text-xs text-pl-lime">
          <AddressLink address={subject} />
        </span>
      </div>
      <svg ref={ref} viewBox="0 0 1100 430" className="mt-5 h-auto w-full overflow-visible" role="img" aria-label="Token flow diagram">
        <defs>
          <linearGradient id="flow-in" x1="0" x2="1"><stop stopColor="#00f5ff" stopOpacity="0.15" /><stop offset="1" stopColor="#00f5ff" /></linearGradient>
          <linearGradient id="flow-out" x1="0" x2="1"><stop stopColor="#f0746a" /><stop offset="1" stopColor="#f0746a" stopOpacity="0.15" /></linearGradient>
        </defs>
        <rect x="455" y="158" width="190" height="98" rx="4" fill="rgba(255,255,255,0.06)" stroke="rgba(0,245,255,0.5)" className="flow-node" />
        <text x="550" y="198" textAnchor="middle" fill="#00f5ff" fontSize="15" fontWeight="700">Economic actor</text>
        <a href={etherscanAddressUrl(subject)} target="_blank" rel="noreferrer">
          <text x="550" y="222" textAnchor="middle" fill="#00f5ff" fontSize="13" fontFamily="monospace" textDecoration="underline">{shortAddress(subject, 8, 6)}</text>
        </a>
        {inflows.map((item, index) => {
          const y = 52 + index * 54;
          return <FlowNode key={`in-${item.assetLabel}-${index}`} x={36} y={y} label={item.assetLabel} value={item.rows[0] ? signedMoneyText(item.rows[0].usd, "positive") : ""} valueColor="#00f5ff" line={`M250 ${y + 25} C340 ${y + 25}, 360 206, 455 206`} color="url(#flow-in)" />;
        })}
        {outflows.map((item, index) => {
          const y = 52 + index * 54;
          return <FlowNode key={`out-${item.assetLabel}-${index}`} x={824} y={y} label={item.assetLabel} value={item.rows[0] ? signedMoneyText(item.rows[0].usd, "negative") : ""} valueColor="#f0746a" line={`M645 206 C742 206, 760 ${y + 25}, 824 ${y + 25}`} color="url(#flow-out)" />;
        })}
      </svg>
    </section>
  );
}

function FlowNode({ x, y, label, value, valueColor, line, color }: { x: number; y: number; label: string; value: string; valueColor: string; line: string; color: string }) {
  return (
    <g>
      <path className="flow-line" d={line} fill="none" stroke={color} strokeWidth="2.4" strokeDasharray="460" />
      <rect className="flow-node" x={x} y={y} width="220" height="50" rx="4" fill="rgba(255,255,255,0.055)" stroke="rgba(255,255,255,0.12)" />
      <text x={x + 18} y={y + 21} fill="white" fontSize="13" fontWeight="650">{label}</text>
      <text x={x + 18} y={y + 38} fill={valueColor} fontSize="11" fontWeight="700" fontFamily="monospace">{value}</text>
    </g>
  );
}

