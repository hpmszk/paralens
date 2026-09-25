"use client";

import { SearchPanel } from "@/features/txn/components/SearchPanel";
import { Topbar } from "@/features/txn/components/shell/Topbar";
import { AccessGate } from "@/features/txn/components/AccessGate";

export default function TxnHomeScreen() {
  return (
    <AccessGate>
      <div className="pl-dashboard">
        <Topbar />
        <SearchPanel />
      </div>
    </AccessGate>
  );
}
