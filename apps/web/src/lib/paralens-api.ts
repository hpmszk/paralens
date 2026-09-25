const PRODUCTION_HOSTS = new Set(["paralens.ai", "www.paralens.ai"]);
const LOCAL_HOSTS = new Set(["localhost", "127.0.0.1", "[::1]"]);

function trimUrl(value: string | undefined): string | undefined {
  const trimmed = value?.trim().replace(/\/$/, "");
  return trimmed || undefined;
}

function readEnv(name: string): string | undefined {
  return trimUrl(process.env[name]);
}

/** Read at call time — not frozen at module load. */
export function getParalensProductionApiUrl(): string {
  return readEnv("PARALENS_PRODUCTION_API_URL") ?? "https://api.paralens.ai";
}

/** Read at call time — not frozen at module load. */
export function getParalensStagingApiUrl(): string {
  return readEnv("PARALENS_STAGING_API_URL") ?? "https://paralens-staging.up.railway.app";
}

/** Local `cargo run --bin server` default (listens on :8080). */
export function getParalensLocalApiUrl(): string {
  return readEnv("PARALENS_LOCAL_API_URL") ?? "http://127.0.0.1:8080";
}

/** @deprecated use getParalensProductionApiUrl() */
export function getParalensApiBaseUrl(): string {
  return getParalensProductionApiUrl();
}

export function normalizeHostname(host?: string | null): string | null {
  if (!host) return null;
  const bare = host.split(":")[0]?.trim().toLowerCase();
  return bare || null;
}

export function isProductionHostname(hostname?: string | null): boolean {
  const host = normalizeHostname(hostname);
  return host !== null && PRODUCTION_HOSTS.has(host);
}

export function isLocalHostname(hostname?: string | null): boolean {
  const host = normalizeHostname(hostname);
  return host !== null && LOCAL_HOSTS.has(host);
}

/**
 * Resolve upstream API origin from env + incoming site hostname.
 *
 * Priority:
 * 1. `PARALENS_API_URL` — force any upstream (e.g. local engine)
 * 2. `paralens.ai` → `PARALENS_PRODUCTION_API_URL`
 * 3. `localhost` / `127.0.0.1` → `PARALENS_LOCAL_API_URL` (default `http://127.0.0.1:8080`)
 * 4. everything else (Vercel previews, etc.) → `PARALENS_STAGING_API_URL`
 */
export function resolveParalensApiBaseUrl(hostname?: string | null): string {
  const override = readEnv("PARALENS_API_URL");
  if (override) return override;

  if (isProductionHostname(hostname)) {
    return getParalensProductionApiUrl();
  }

  if (isLocalHostname(hostname)) {
    return getParalensLocalApiUrl();
  }

  return getParalensStagingApiUrl();
}

export function getServerParalensApiBaseUrl(hostname?: string | null): string {
  return resolveParalensApiBaseUrl(hostname);
}
