import { Geist, Geist_Mono } from "next/font/google";

/*
 * Geist Sans and Geist Mono, the whole type system. Loaded once here and
 * applied by each root layout, so every surface shares one request per family.
 * Both are variable fonts: no `weight` list, one file per family.
 */
export const geistSans = Geist({
  subsets: ["latin"],
  variable: "--font-geist-sans",
  display: "swap",
});

export const geistMono = Geist_Mono({
  subsets: ["latin"],
  variable: "--font-geist-mono",
  display: "swap",
});

export const fontVariables = `${geistSans.variable} ${geistMono.variable}`;
