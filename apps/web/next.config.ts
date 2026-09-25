import type { NextConfig } from "next";
import { mintlifyRewrites } from "./mintlify-rewrites";

const nextConfig: NextConfig = {
  reactStrictMode: true,
  experimental: {
    // Two root layouts — (site) and (incentives) — so unmatched URLs need a
    // 404 that does not depend on either. See src/app/global-not-found.tsx.
    globalNotFound: true,
  },
  // The single source of rewrites; vercel.json carries project settings only.
  async rewrites() {
    return [
      { source: "/survay", destination: "/survay.html" },
      ...mintlifyRewrites,
    ];
  },
};

export default nextConfig;
