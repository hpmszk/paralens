import { useEffect, useRef, useState } from "react";
import { NavBar } from "@/components/NavBar";
import { HeroSection } from "@/components/HeroSection";
import { CapabilitiesSection } from "@/components/CapabilitiesSection";
import { TechnicalSection } from "@/components/TechnicalSection";
import { ApiSection } from "@/components/ApiSection";
import { CtaSection } from "@/components/CtaSection";
import { Footer } from "@/components/Footer";
import { WaitlistModal } from "@/components/WaitlistModal";

export default function Home() {
  const isSnappingRef = useRef(false);
  const touchStartYRef = useRef(0);
  const [waitlistOpen, setWaitlistOpen] = useState(false);

  useEffect(() => {
    const snapTo = (targetY: number) => {
      if (isSnappingRef.current) return;
      isSnappingRef.current = true;
      window.scrollTo({ top: targetY, behavior: "smooth" });
      setTimeout(() => { isSnappingRef.current = false; }, 900);
    };

    const handleWheel = (e: WheelEvent) => {
      const scrollY = window.scrollY;
      const heroH = window.innerHeight;
      if (scrollY >= 0 && scrollY < heroH) {
        e.preventDefault();
        snapTo(e.deltaY > 0 ? heroH : 0);
      }
    };

    const handleTouchStart = (e: TouchEvent) => {
      touchStartYRef.current = e.touches[0].clientY;
    };

    const handleTouchEnd = (e: TouchEvent) => {
      const scrollY = window.scrollY;
      const heroH = window.innerHeight;
      if (scrollY >= 0 && scrollY < heroH) {
        const delta = touchStartYRef.current - e.changedTouches[0].clientY;
        if (Math.abs(delta) > 24) snapTo(delta > 0 ? heroH : 0);
      }
    };

    window.addEventListener("wheel", handleWheel, { passive: false });
    window.addEventListener("touchstart", handleTouchStart, { passive: true });
    window.addEventListener("touchend", handleTouchEnd, { passive: true });

    return () => {
      window.removeEventListener("wheel", handleWheel);
      window.removeEventListener("touchstart", handleTouchStart);
      window.removeEventListener("touchend", handleTouchEnd);
    };
  }, []);

  return (
    <main className="bg-background">
      <NavBar onOpenWaitlist={() => setWaitlistOpen(true)} />

      <div className="sticky top-0 z-0 h-screen overflow-hidden">
        <HeroSection />
      </div>

      <div className="relative z-10 bg-background">
        <CapabilitiesSection />
        <TechnicalSection />
        <ApiSection />
        <CtaSection onOpenWaitlist={() => setWaitlistOpen(true)} />
        <Footer />
      </div>

      <WaitlistModal open={waitlistOpen} onClose={() => setWaitlistOpen(false)} />
    </main>
  );
}
