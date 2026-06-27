/** Production ParaLens API — https://api.paralens.ai */
export const PARALENS_API_BASE_URL = "https://api.paralens.ai";

/** Server-side override (e.g. Vercel env). Falls back to production API. */
export function getServerParalensApiBaseUrl(): string {
  const configured = process.env.PARALENS_API_URL?.replace(/\/$/, "");
  return configured || PARALENS_API_BASE_URL;
}

/** Client-safe override via NEXT_PUBLIC_PARALENS_API_URL at build time. */
export function getClientParalensApiBaseUrl(): string {
  const configured = process.env.NEXT_PUBLIC_PARALENS_API_URL?.replace(/\/$/, "");
  return configured || PARALENS_API_BASE_URL;
}
