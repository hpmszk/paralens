"use client";

import { TxDashboard } from "@/dashboard/components/TxDashboard";

export default function TxnReportScreen({ hash }: { hash: string }) {
  return (
    <div className="pl-dashboard">
      <TxDashboard hash={decodeURIComponent(hash)} />
    </div>
  );
}

