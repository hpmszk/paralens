const DEFAULT_API_URL = "https://paralens-production.up.railway.app";

export type AnalyzeResult =
  | { status: number; body: unknown }
  | { status: 400; body: { error: string } }
  | { status: 502; body: { error: string } };

export async function analyzeFromBody(body: unknown): Promise<AnalyzeResult> {
  const apiUrl = process.env.PARALENS_API_URL ?? DEFAULT_API_URL;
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
    return { status: response.status, body: payload };
  } catch {
    return { status: 502, body: { error: "ParaLens API is unreachable" } };
  }
}
