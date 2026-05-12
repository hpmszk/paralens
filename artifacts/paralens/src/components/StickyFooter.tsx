const TICKER_ITEMS = [
  { text: "DETERMINISTIC EXECUTION", neon: false },
  { text: "//", neon: false },
  { text: "TRACE-LEVEL ACCURACY", neon: true, color: "cyan" },
  { text: "//", neon: false },
  { text: "ZERO AMBIGUITY", neon: false },
  { text: "//", neon: false },
  { text: "ONCHAIN TRUTH ENGINE", neon: true, color: "violet" },
  { text: "//", neon: false },
  { text: "EVM COMPATIBLE", neon: false },
  { text: "//", neon: false },
  { text: "REAL-TIME INDEXING", neon: true, color: "cyan" },
  { text: "//", neon: false },
  { text: "EXECUTION-AWARE", neon: false },
  { text: "//", neon: false },
  { text: "TYPE-SAFE API", neon: true, color: "violet" },
  { text: "//", neon: false },
  { text: "NO PROBABILISTIC CLUSTERING", neon: false },
  { text: "//", neon: false },
  { text: "BLOCK-EXACT ORDERING", neon: true, color: "cyan" },
  { text: "//", neon: false },
  { text: "STRUCTURED ONCHAIN DATA", neon: false },
  { text: "//", neon: false },
  { text: "CORRECTNESS BY DESIGN", neon: true, color: "violet" },
  { text: "//", neon: false },
];

function TickerContent() {
  return (
    <>
      {TICKER_ITEMS.map((item, i) => (
        <span
          key={i}
          className="mx-4 shrink-0 font-mono text-[10px] tracking-widest"
          style={
            item.neon
              ? {
                  color: item.color === "cyan" ? "#00f5ff" : "#bf5fff",
                  textShadow:
                    item.color === "cyan"
                      ? "0 0 8px rgba(0,245,255,0.6)"
                      : "0 0 8px rgba(191,95,255,0.6)",
                }
              : { color: "rgba(255,255,255,0.28)" }
          }
        >
          {item.text}
        </span>
      ))}
    </>
  );
}

export function StickyFooter() {
  return (
    <footer className="fixed bottom-0 left-0 right-0 z-50 flex items-center h-7 border-t border-white/8 bg-[#050508]/90 backdrop-blur-sm overflow-hidden">
      <style>{`
        @keyframes ticker {
          0%   { transform: translateX(0); }
          100% { transform: translateX(-50%); }
        }
        .ticker-track {
          display: flex;
          width: max-content;
          animation: ticker 38s linear infinite;
        }
        .ticker-track:hover {
          animation-play-state: paused;
        }
      `}</style>

      {/* Marquee */}
      <div className="flex-1 overflow-hidden min-w-0">
        <div className="ticker-track">
          <TickerContent />
          <TickerContent />
        </div>
      </div>

      {/* Social icons */}
      <div className="flex items-center gap-4 px-4 shrink-0 border-l border-white/8">
        {/* X / Twitter */}
        <a
          href="https://twitter.com"
          target="_blank"
          rel="noopener noreferrer"
          aria-label="Twitter / X"
          className="text-white/30 hover:text-white/80 transition-colors"
        >
          <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor">
            <path d="M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-4.714-6.231-5.401 6.231H2.746l7.73-8.835L1.254 2.25H8.08l4.262 5.633 5.902-5.633zm-1.161 17.52h1.833L7.084 4.126H5.117z" />
          </svg>
        </a>

        {/* Discord */}
        <a
          href="https://discord.com"
          target="_blank"
          rel="noopener noreferrer"
          aria-label="Discord"
          className="text-white/30 hover:text-white/80 transition-colors"
        >
          <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor">
            <path d="M20.317 4.37a19.791 19.791 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.864-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.057a.082.082 0 0 0 .031.057 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028 14.09 14.09 0 0 0 1.226-1.994.076.076 0 0 0-.041-.106 13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128 10.2 10.2 0 0 0 .372-.292.074.074 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.062 0a.074.074 0 0 1 .078.01c.12.098.246.198.373.292a.077.077 0 0 1-.006.127 12.299 12.299 0 0 1-1.873.892.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.028 19.839 19.839 0 0 0 6.002-3.03.077.077 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.03zM8.02 15.33c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.956-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.956 2.418-2.157 2.418zm7.975 0c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.946 2.418-2.157 2.418z" />
          </svg>
        </a>
      </div>
    </footer>
  );
}
