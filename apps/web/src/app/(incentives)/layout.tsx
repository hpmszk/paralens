import type { Metadata } from "next";
import { fontVariables } from "@/lib/fonts";
import "@/features/incentives/incentives.css";

export const metadata: Metadata = {
  title: "Incentive intelligence — ParaLens",
  description:
    "What incentive spend actually bought: capital quality, leverage, concentration and persistence, measured from chain state.",
  icons: { icon: "/favicon.svg" },
};

/**
 * Root layout for everything that renders sealed incentive runs: the operator
 * explorer under `/incentives` and program reports under `/p/[program]`
 * (served on `<program>.paralens.ai`). A separate root from the landing site,
 * so the landing's Tailwind never loads here; both share src/styles/geist.css.
 */
export default function IncentivesRootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={fontVariables}>
      <body>{children}</body>
    </html>
  );
}
