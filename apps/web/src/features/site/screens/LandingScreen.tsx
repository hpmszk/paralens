"use client";

import { useEffect, useRef } from "react";
import { HeroSection } from "@/features/site/components/HeroSection";
import { NavBar } from "@/features/site/components/NavBar";
import { ProductsSection } from "@/features/site/components/ProductsSection";
import { StickyFooter } from "@/features/site/components/StickyFooter";

export default function LandingScreen() {
  const isSnappingRef = useRef(false);
  const touchStartYRef = useRef(0);

  useEffect(() => {
    const snapTo = (targetY: number) => {
      if (isSnappingRef.current) return;
      isSnappingRef.current = true;
      window.scrollTo({ top: targetY, behavior: "smooth" });
      setTimeout(() => {
        isSnappingRef.current = false;
      }, 900);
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
    <main className="bg-background min-h-screen">
      <NavBar />

      <div className="h-screen">
        <HeroSection />
      </div>

      <ProductsSection />

      <StickyFooter />
    </main>
  );
}

