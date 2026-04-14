import { NavBar } from "@/components/NavBar";
import { HeroSection } from "@/components/HeroSection";
import { CapabilitiesSection } from "@/components/CapabilitiesSection";
import { TechnicalSection } from "@/components/TechnicalSection";
import { ApiSection } from "@/components/ApiSection";
import { CtaSection } from "@/components/CtaSection";
import { Footer } from "@/components/Footer";

export default function Home() {
  return (
    <main className="bg-background min-h-screen">
      <NavBar />
      <HeroSection />
      <CapabilitiesSection />
      <TechnicalSection />
      <ApiSection />
      <CtaSection />
      <Footer />
    </main>
  );
}
