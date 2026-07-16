import { getServerParalensApiBaseUrl } from "@/lib/paralens-api";

export type AnalyzeResult =
  | { status: number; body: unknown }
  | { status: 400; body: { error: string } }
  | { status: 502; body: { error: string } };

export async function analyzeFromBody(body: unknown, hostname?: string | null): Promise<AnalyzeResult> {
  const apiUrl = getServerParalensApiBaseUrl(hostname);
  const headers: HeadersInit = { "content-type": "application/json" };
  if (process.env.PARALENS_API_KEY) {
    headers["x-api-key"] = process.env.PARALENS_API_KEY;
  }

  try {
    const response = await fetch(`${apiUrl.replace(/\/$/, "")}/analyze`, {
      method: "POST",
      headers,
      body: JSON.stringify(body ?? {}),
      cache: "no-store",
    });
    const payload = await response.json();
    if (!response.ok) {
      // Upstream error bodies can contain internal details (RPC URLs, API keys, stack
      // traces). Log the raw payload server-side only and return a sanitized message.
      console.error("ParaLens API error", response.status, payload);
      return { status: response.status, body: { error: sanitizeUpstreamError(response.status) } };
    }
    return { status: response.status, body: payload };
  } catch (error) {
    console.error("ParaLens API unreachable", error);
    return { status: 502, body: { error: "ParaLens API is unreachable" } };
  }
}

function sanitizeUpstreamError(status: number): string {
  if (status === 400) return "That doesn't look like a valid transaction. Double-check the hash and try again.";
  if (status === 404) return "We couldn't find that transaction.";
  return "We hit a problem analyzing this transaction. Please try again in a moment.";
}
