import type { Metadata } from "next";
import { fontVariables } from "@/lib/fonts";
import { Providers } from "@/features/site/components/Providers";
import "./globals.css";

export const metadata: Metadata = {
  title: "Paralens",
  description: "Onchain data, without ambiguity.",
  icons: {
    icon: "/favicon.svg",
  },
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={fontVariables}>
      <body>
        <Providers>{children}</Providers>
      </body>
    </html>
  );
}

