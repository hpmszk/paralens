import type { NextConfig } from "next";

/** Mintlify docs proxy: paralens.ai/docs is served by paralens.mintlify.site. */
const MINTLIFY_ORIGIN = "https://paralens.mintlify.site";

const mintlifyRewrites = [
  {
    source: "/_mintlify/:path*",
    destination: `${MINTLIFY_ORIGIN}/_mintlify/:path*`,
  },
  {
    source: "/api/request",
    destination: `${MINTLIFY_ORIGIN}/_mintlify/api/request`,
  },
  {
    source: "/mintlify-assets/:path*",
    destination: `${MINTLIFY_ORIGIN}/mintlify-assets/:path*`,
  },
  {
    source: "/docs",
    destination: `${MINTLIFY_ORIGIN}/docs`,
  },
  {
    source: "/docs/llms.txt",
    destination: `${MINTLIFY_ORIGIN}/llms.txt`,
  },
  {
    source: "/docs/llms-full.txt",
    destination: `${MINTLIFY_ORIGIN}/llms-full.txt`,
  },
  {
    source: "/docs/sitemap.xml",
    destination: `${MINTLIFY_ORIGIN}/sitemap.xml`,
  },
  {
    source: "/docs/robots.txt",
    destination: `${MINTLIFY_ORIGIN}/robots.txt`,
  },
  {
    source: "/docs/mcp",
    destination: `${MINTLIFY_ORIGIN}/mcp`,
  },
  {
    source: "/docs/:path*",
    destination: `${MINTLIFY_ORIGIN}/docs/:path*`,
  },
] as const;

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
