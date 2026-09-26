import type { Metadata } from "next";
import { NavBar } from "@/features/site/components/NavBar";
import { ProductsSection } from "@/features/site/components/ProductsSection";
import { StickyFooter } from "@/features/site/components/StickyFooter";

export const metadata: Metadata = {
  title: "Products — Paralens",
  description:
    "Incentive efficiency: what a DeFi incentive program bought, measured from chain state.",
};

export default function ProductsPage() {
  return (
    <main className="bg-background min-h-screen">
      <NavBar />
      <ProductsSection />
      <StickyFooter />
    </main>
  );
}
