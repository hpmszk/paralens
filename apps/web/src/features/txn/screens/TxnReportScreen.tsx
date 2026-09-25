"use client";

import { TxDashboard } from "@/features/txn/components/TxDashboard";
import { AccessGate } from "@/features/txn/components/AccessGate";

export default function TxnReportScreen({ hash }: { hash: string }) {
  return (
    <AccessGate>
      <div className="pl-dashboard">
        <TxDashboard hash={decodeURIComponent(hash)} />
      </div>
    </AccessGate>
  );
}
