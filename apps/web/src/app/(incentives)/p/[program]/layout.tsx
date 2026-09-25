import type { Metadata } from "next";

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
        <a href="https://paralens.ai" className="report-brand">
          <span className="brand-mark" aria-hidden>
            P
          </span>
          ParaLens
        </a>
        <span className="topbar-sep" aria-hidden>
          /
        </span>
        <span style={{ color: "var(--text-2)" }}>Incentive efficiency report</span>
      </header>
      <main className="main">{children}</main>
      <footer className="report-foot">
        Every figure is a projection of sealed runs: pinned Merkl snapshots and chain state
        at pinned blocks, hash-verified on every read. Prepared by ParaLens.
      </footer>
    </div>
  );
}
