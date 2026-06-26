"use client";

import { SearchPanel } from "@/dashboard/components/SearchPanel";
import { Topbar } from "@/dashboard/components/shell/Topbar";

export default function TxnHomeScreen() {
  return (
    <div className="pl-dashboard">
      <Topbar />
      <SearchPanel />
    </div>
  );
}

