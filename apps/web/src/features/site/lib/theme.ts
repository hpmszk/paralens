/**
 * Paralens design tokens — single source of truth for JS/Three.js consumers.
 * CSS tokens live in src/index.css; keep hex values in sync.
 */
export const theme = {
  colors: {
    surface: "#050508",
    dot: "#c8cdd8",
    cyan: "#00f5ff",
    violet: "#bf5fff",
    hot: "#ffffff",
  },
  fonts: {
    sans: '"Plus Jakarta Sans", system-ui, sans-serif',
    heading: '"Clash Display", "Plus Jakarta Sans", system-ui, sans-serif',
    mono: '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
  },
} as const;

/** Parse a CSS custom property from :root (browser only). */
export function getCssVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

/** Hex string → 0xRRGGBB for Three.js Color(). */
export function hexToThree(hex: string): number {
  return parseInt(hex.replace("#", ""), 16);
}
