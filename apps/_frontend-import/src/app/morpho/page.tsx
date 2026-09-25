import type { Metadata } from "next";
import MorphoScreen from "@/screens/MorphoScreen";

export const metadata: Metadata = {
  title: "Morpho Protocol Intelligence — ParaLens",
  description:
    "Market-attributed, user-classified, reconciliation-verified intelligence for Morpho Blue: exit pressure, liquidation forensics, cohorts and curator rotation.",
};

export default function MorphoPage() {
  return <MorphoScreen />;
}
