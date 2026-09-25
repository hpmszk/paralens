"use client";

import { MorphoDashboard } from "@/dashboard/components/morpho/MorphoDashboard";
import { AccessGate } from "@/dashboard/components/AccessGate";

export default function MorphoScreen() {
  return (
    <AccessGate>
      <div className="pl-dashboard">
        <MorphoDashboard />
      </div>
    </AccessGate>
  );
}
