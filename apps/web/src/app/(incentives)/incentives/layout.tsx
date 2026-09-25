import type { Metadata } from "next";
import { AppShell } from "@/features/incentives/components/shell/AppShell";

// The operator explorer reads every campaign in the store. It is gated by the
// admin key in `proxy.ts` and never indexed.
export const metadata: Metadata = { robots: { index: false, follow: false } };

export default function ExplorerLayout({ children }: { children: React.ReactNode }) {
  return <AppShell>{children}</AppShell>;
}
