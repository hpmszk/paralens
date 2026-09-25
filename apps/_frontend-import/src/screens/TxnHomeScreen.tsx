"use client";

import { SearchPanel } from "@/dashboard/components/SearchPanel";
import { Topbar } from "@/dashboard/components/shell/Topbar";
import { AccessGate } from "@/dashboard/components/AccessGate";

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
