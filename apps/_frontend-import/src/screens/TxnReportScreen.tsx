"use client";

import { TxDashboard } from "@/dashboard/components/TxDashboard";
import { AccessGate } from "@/dashboard/components/AccessGate";

export default function TxnReportScreen({ hash }: { hash: string }) {
  return (
    <AccessGate>
      <div className="pl-dashboard">
        <TxDashboard hash={decodeURIComponent(hash)} />
      </div>
    </AccessGate>
  );
}
