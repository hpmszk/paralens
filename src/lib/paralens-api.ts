/** Production ParaLens API */
export const PARALENS_PRODUCTION_API_URL = "https://api.paralens.ai";

/** Staging ParaLens API (Railway) */
export const PARALENS_STAGING_API_URL = "https://paralens-staging.up.railway.app";

/** @deprecated use PARALENS_PRODUCTION_API_URL */
export const PARALENS_API_BASE_URL = PARALENS_PRODUCTION_API_URL;

const PRODUCTION_HOSTS = new Set(["paralens.ai", "www.paralens.ai"]);

export function normalizeHostname(host?: string | null): string | null {
  if (!host) return null;
  const bare = host.split(":")[0]?.trim().toLowerCase();
  return bare || null;
}

export function isProductionHostname(hostname?: string | null): boolean {
  const host = normalizeHostname(hostname);
  return host !== null && PRODUCTION_HOSTS.has(host);
}

/**
 * Resolve upstream API origin from the incoming site hostname.
 * - `paralens.ai` / `www.paralens.ai` → production (`api.paralens.ai`)
 * - `localhost`, `*.vercel.app`, previews → staging (Railway)
 *
 * Set `PARALENS_API_URL` to override (server-only).
 */
export function resolveParalensApiBaseUrl(hostname?: string | null): string {
  const envOverride = process.env.PARALENS_API_URL?.replace(/\/$/, "");
  if (envOverride) return envOverride;

  if (isProductionHostname(hostname)) {
    return PARALENS_PRODUCTION_API_URL;
  }

  return PARALENS_STAGING_API_URL;
}

export function getServerParalensApiBaseUrl(hostname?: string | null): string {
  return resolveParalensApiBaseUrl(hostname);
}
