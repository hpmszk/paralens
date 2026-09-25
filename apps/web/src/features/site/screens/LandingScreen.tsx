import { HeroSection } from "@/features/site/components/HeroSection";
import { NavBar } from "@/features/site/components/NavBar";
import { ProductsSection } from "@/features/site/components/ProductsSection";
import { SiteFooter } from "@/features/site/components/SiteFooter";

export default function LandingScreen() {
  return (
    <main className="min-h-screen bg-background">
      <NavBar />
      <div className="h-screen">
        <HeroSection />
      </div>
      <ProductsSection />
      <SiteFooter />
    </main>
  );
}
