import type { Metadata } from "next";
import WalletScreen from "@/screens/WalletScreen";

export const metadata: Metadata = {
  title: "Wallet Intelligence — ParaLens",
  description:
    "Behavioral profile for one Morpho wallet: archetype with evidence, activity cadence and episodes, market rotation, intent patterns and reconciliation status.",
};

type WalletPageProps = {
  params: Promise<{ address: string }>;
};

export default async function WalletPage({ params }: WalletPageProps) {
  const { address } = await params;
  return <WalletScreen address={address} />;
}
