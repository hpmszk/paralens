import type { NextConfig } from "next";
import { mintlifyRewrites } from "./mintlify-rewrites";

const nextConfig: NextConfig = {
  reactStrictMode: true,
  async rewrites() {
    return [...mintlifyRewrites];
  },
};

export default nextConfig;
