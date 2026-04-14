import { useEffect, useRef } from "react";
import { gsap } from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { Button } from "@/components/ui/button";

gsap.registerPlugin(ScrollTrigger);

const capabilities = [
  {
    id: "tx",
    title: "Transaction Intelligence",
    headline: "Every movement, resolved.",
    desc: "Transfers derived from execution flow, not guessed from events.",
    bullets: ["True asset movement", "Correct attribution", "Context-aware labeling"],
    api: `GET /v1/tx/{hash}/movements\n\n→ Fully ordered execution movements\n→ Context-aware classification\n→ Trace-level metadata`
  },
  {
    id: "wallet",
    title: "Wallet Intelligence",
    headline: "Behavior is not labeled. It is derived.",
    desc: "Classification emerges from:\nExecution patterns • Interaction structure • Contract-level semantics\nNot from historical clustering or probability models.",
    bullets: [],
    api: `GET /v1/wallet/{address}/classification\n\n→ Deterministic behavior classification\n→ Execution-based derivation`
  },
  {
    id: "trace",
    title: "Execution Reconstruction",
    headline: "Full transaction replay.",
    desc: "Every internal call, delegate interaction, token flow, state transition — preserved with exact ordering.",
    bullets: [],
    api: `GET /v1/tx/{hash}/trace\n\n→ Complete call hierarchy\n→ Delegation chains\n→ Exact execution order`
  }
];

export function CapabilitiesSection() {
  const containerRef = useRef<HTMLDivElement>(null);
  const leftPanelRef = useRef<HTMLDivElement>(null);
  const rightPanelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!containerRef.current || !leftPanelRef.current || !rightPanelRef.current) return;

    const sections = gsap.utils.toArray<HTMLElement>(".cap-step");
    const titles = gsap.utils.toArray<HTMLElement>(".cap-title");

    ScrollTrigger.create({
      trigger: containerRef.current,
      start: "top top",
      end: "+=300%",
      pin: true,
      scrub: 0.5,
      onUpdate: (self) => {
        const progress = self.progress;
        const index = Math.min(Math.floor(progress * sections.length), sections.length - 1);
        
        sections.forEach((sec, i) => {
          if (i === index) {
            gsap.to(sec, { autoAlpha: 1, y: 0, duration: 0.4, ease: "power2.out" });
            gsap.to(titles[i], { color: "hsl(var(--primary))", duration: 0.2 });
          } else {
            gsap.to(sec, { autoAlpha: 0, y: 40, duration: 0.4, ease: "power2.out" });
            gsap.to(titles[i], { color: "hsl(var(--muted-foreground))", duration: 0.2 });
          }
        });
      }
    });

    return () => {
      ScrollTrigger.getAll().forEach(t => t.kill());
    };
  }, []);

  return (
    <section 
      ref={containerRef}
      id="capabilities" 
      className="relative w-full h-screen bg-background text-foreground overflow-hidden z-20"
    >
      <div className="flex w-full h-full max-w-7xl mx-auto">
        {/* Left Nav */}
        <div ref={leftPanelRef} className="w-[40%] h-full flex flex-col justify-center px-12 border-r border-border">
          <div className="space-y-8">
            {capabilities.map((cap, i) => (
              <div key={cap.id} className="cap-title text-2xl font-semibold text-muted-foreground transition-colors">
                {cap.title}
              </div>
            ))}
          </div>
        </div>

        {/* Right Content */}
        <div ref={rightPanelRef} className="w-[60%] h-full relative flex items-center px-16">
          {capabilities.map((cap, i) => (
            <div 
              key={cap.id} 
              className="cap-step absolute inset-0 flex flex-col justify-center px-16 opacity-0 translate-y-10"
            >
              <h3 className="text-4xl font-bold mb-4 text-primary">{cap.headline}</h3>
              <p className="text-lg text-muted-foreground mb-6 whitespace-pre-line">{cap.desc}</p>
              
              {cap.bullets.length > 0 && (
                <ul className="mb-8 space-y-2">
                  {cap.bullets.map(b => (
                    <li key={b} className="flex items-center gap-3 text-muted-foreground">
                      <span className="w-1.5 h-1.5 bg-primary block rounded-full" />
                      {b}
                    </li>
                  ))}
                </ul>
              )}

              <div className="bg-card border border-border p-6 font-mono text-sm text-muted-foreground mb-8 rounded-none">
                <pre><code>{cap.api}</code></pre>
              </div>

              <div>
                <Button variant="outline" className="border-border text-foreground hover:bg-white/5 rounded-none font-mono uppercase text-xs tracking-wider">
                  Try it inline
                </Button>
              </div>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
