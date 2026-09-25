import type { Metadata } from "next";
import { Archivo, Newsreader } from "next/font/google";
import "@/features/incentives/incentives.css";

/*
 * Two webfonts, both variable, both subset to latin. Hashes and addresses use
 * the platform's own monospace — a third family for hex digits is a network
 * request that buys nothing.
 *
 * Newsreader carries the claims: an editorial serif gives a measured finding the
 * register of a research note rather than a dashboard tile. Archivo carries
 * everything countable; its tabular figures are what make columns comparable
 * down a page.
 */
/*
 * No `weight` array: both families are variable, and naming weights makes
 * next/font fetch one static instance per weight. Omitting it fetches the
 * variable file once and every weight comes free — two requests instead of
 * nine, and roughly a quarter of the bytes.
 */
const display = Newsreader({
  subsets: ["latin"],
  variable: "--font-display",
  display: "swap",
});

const ui = Archivo({
  subsets: ["latin"],
  variable: "--font-ui",
  display: "swap",
});

export const metadata: Metadata = {
  title: "Incentive intelligence — ParaLens",
  description:
    "What incentive spend actually bought: capital quality, leverage, concentration and persistence, measured from chain state.",
};

/**
 * Root layout for everything that renders sealed incentive runs: the operator
 * explorer under `/incentives` and program reports under `/p/[program]`
 * (served on `<program>.paralens.ai`). A separate root from the landing site,
 * so neither stylesheet can reach the other.
 */
export default function IncentivesRootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={`${display.variable} ${ui.variable}`}>
      <body>{children}</body>
    </html>
  );
}
