import { useEffect, useRef } from "react";
import { NavBar } from "@/components/NavBar";
import { HeroSection } from "@/components/HeroSection";
import { CapabilitiesSection } from "@/components/CapabilitiesSection";
import { TechnicalSection } from "@/components/TechnicalSection";
import { ApiSection } from "@/components/ApiSection";
import { CtaSection } from "@/components/CtaSection";
import { Footer } from "@/components/Footer";

export default function Home() {
  const isSnappingRef = useRef(false);
  const touchStartYRef = useRef(0);

  useEffect(() => {
    const snapTo = (targetY: number) => {
      if (isSnappingRef.current) return;
      isSnappingRef.current = true;
      window.scrollTo({ top: targetY, behavior: "smooth" });
      // Release the lock after the smooth scroll finishes (~900ms)
      setTimeout(() => {
        isSnappingRef.current = false;
      }, 900);
    };

    const handleWheel = (e: WheelEvent) => {
      const scrollY = window.scrollY;
      const heroH = window.innerHeight;

      // Only intercept while inside the hero → capabilities transition band
      if (scrollY >= 0 && scrollY < heroH) {
        e.preventDefault();
        if (e.deltaY > 0) {
          snapTo(heroH);   // scroll down → pull to capabilities
        } else {
          snapTo(0);       // scroll up → pull back to hero top
        }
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
        if (Math.abs(delta) > 24) {
          snapTo(delta > 0 ? heroH : 0);
        }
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
