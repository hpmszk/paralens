import { NavBar } from "@/components/NavBar";
import { HeroSection } from "@/components/HeroSection";
import { CapabilitiesSection } from "@/components/CapabilitiesSection";
import { TechnicalSection } from "@/components/TechnicalSection";
import { ApiSection } from "@/components/ApiSection";
import { CtaSection } from "@/components/CtaSection";
import { Footer } from "@/components/Footer";

export default function Home() {
  return (
    <main className="bg-background">
      <NavBar />

      {/* Hero stays pinned — subsequent sections scroll over it */}
      <div className="sticky top-0 z-0 h-screen overflow-hidden">
        <HeroSection />
      </div>

      {/* Everything below has a solid background and higher z-index,
          so they physically slide up and cover the hero */}
      <div className="relative z-10 bg-background">
        <CapabilitiesSection />
        <TechnicalSection />
        <ApiSection />
        <CtaSection />
        <Footer />
      </div>
    </main>
  );
}
