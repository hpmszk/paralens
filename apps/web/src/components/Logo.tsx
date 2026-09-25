import Image from "next/image";

/**
 * The ParaLens mark — the landing page's logo, and the only one.
 *
 * `/paralens-mark.png` is `/paralens-logo.jpg` with its black field keyed to
 * transparent and cropped to the glyph, so it sits on any dark surface without
 * a box around it. Never redraw it.
 */
export function Logo({ size = 22, className }: { size?: number; className?: string }) {
  return (
    <Image
      src="/paralens-mark.png"
      alt="ParaLens"
      width={Math.round((size * 111) / 128)}
      height={size}
      className={className}
      priority
    />
  );
}
