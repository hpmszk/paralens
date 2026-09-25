/** Shared Mintlify proxy rewrites — used by next.config (local dev) and vercel.json (production). */
export const MINTLIFY_ORIGIN = "https://paralens.mintlify.site";

export const mintlifyRewrites = [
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
