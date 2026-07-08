"use client";

import { WalletDetail } from "@/dashboard/components/morpho/WalletDetail";
import { AccessGate } from "@/dashboard/components/AccessGate";

export default function WalletScreen({ address }: { address: string }) {
  return (
    <AccessGate>
      <div className="pl-dashboard">
        <WalletDetail address={address} />
      </div>
    </AccessGate>
  );
}
