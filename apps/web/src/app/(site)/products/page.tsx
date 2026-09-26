import type { Metadata } from "next";
import { NavBar } from "@/features/site/components/NavBar";
import { ProductsSection } from "@/features/site/components/ProductsSection";
import { StickyFooter } from "@/features/site/components/StickyFooter";

export const metadata: Metadata = {
  title: "Products — Paralens",
  description:
    "Transaction intelligence and incentive efficiency, from one onchain classification engine.",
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
