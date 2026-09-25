import type { Metadata } from "next";
import { fontVariables } from "@/lib/fonts";
import NotFoundScreen from "@/features/site/screens/NotFoundScreen";
import "./(site)/globals.css";

// The app has two root layouts ((site) and (incentives)), so an unmatched URL
// has no single layout to render inside; this page stands on its own.
export const metadata: Metadata = {
  title: "Not found — Paralens",
  robots: { index: false },
};

export default function GlobalNotFound() {
  return (
    <html lang="en" className={fontVariables}>
      <body>
        <NotFoundScreen />
      </body>
    </html>
  );
}
