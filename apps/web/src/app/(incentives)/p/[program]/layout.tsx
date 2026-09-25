import type { Metadata } from "next";
import { Logo } from "@/components/Logo";

// A program report is unlisted: reachable only by its share link, never indexed.
export const metadata: Metadata = {
  title: "Incentive efficiency report — ParaLens",
  robots: { index: false, follow: false, nocache: true },
  referrer: "no-referrer",
};

export default function ProgramLayout({ children }: { children: React.ReactNode }) {
  return (
    <div className="report">
      <header className="topbar">
        <span className="brand">
          <a href="https://paralens.ai" aria-label="paralens.ai">
            <Logo />
          </a>
          <span className="brand-slash" aria-hidden>
            /
          </span>
          <span className="brand-place">Incentive efficiency report</span>
        </span>
      </header>
      <main className="main">{children}</main>
      <footer className="report-foot">
        <div className="report-foot-inner">
          <span>
            Every figure is a projection of sealed runs: pinned Merkl snapshots and chain state
            at pinned blocks, hash-verified on every read.
          </span>
          <a href="https://paralens.ai" className="brand" aria-label="paralens.ai">
            <Logo size={16} />
          </a>
        </div>
      </footer>
    </div>
  );
}
