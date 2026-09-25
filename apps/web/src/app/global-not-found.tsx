import type { Metadata } from "next";
import { Plus_Jakarta_Sans } from "next/font/google";
import NotFoundScreen from "@/features/site/screens/NotFoundScreen";
import "./(site)/globals.css";

// The app has two root layouts ((site) and (incentives)), so an unmatched URL
// has no single layout to render inside; this page stands on its own.
const plusJakarta = Plus_Jakarta_Sans({
  subsets: ["latin"],
  weight: ["400", "600"],
  variable: "--font-plus-jakarta",
});

export const metadata: Metadata = {
  title: "Not found — Paralens",
  robots: { index: false },
};

export default function GlobalNotFound() {
  return (
    <html lang="en">
      <body className={plusJakarta.variable}>
        <NotFoundScreen />
      </body>
    </html>
  );
}
