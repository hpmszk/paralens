/**
 * Colours the landing hero's Three.js scene needs as numbers. CSS cannot reach
 * a WebGL shader, so these mirror src/styles/geist.css by hand: keep in sync.
 */
export const theme = {
  colors: {
    surface: "#000000", // --ds-bg
    dot: "#3a3a3a", // resting grid dot, just above the surface
    highlight: "#ededed", // --ds-text: dots nearest the cursor
    accent: "#0070f3", // --ds-blue: the ring around the highlight
    hot: "#ffffff",
  },
} as const;

/** Hex string → 0xRRGGBB for Three.js Color(). */
export function hexToThree(hex: string): number {
  return parseInt(hex.replace("#", ""), 16);
}
