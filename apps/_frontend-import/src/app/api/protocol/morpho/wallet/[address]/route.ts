import { NextResponse } from "next/server";
import { headers } from "next/headers";
import { getServerParalensApiBaseUrl } from "@/lib/paralens-api";
import { getBetaEmail } from "@/lib/beta-session";
import { isApproved } from "@/lib/waitlist";

// GET /api/protocol/morpho/wallet/[address] — one wallet's behavioral profile.
//
// Proxies the upstream engine (`GET /protocol/morpho/wallet/{address}`, which
// serves the per-wallet artifact written by `morpho --profiles`). When the
// upstream is unreachable there is no bundled per-wallet sample — the page
// degrades with a clear error rather than a fabricated profile.
export async function GET(
  _request: Request,
  { params }: { params: Promise<{ address: string }> },
) {
  const email = await getBetaEmail();
  if (!email) {
    return NextResponse.json(
      { error: "Enter your email on the beta gate first." },
      { status: 401 },
    );
  }
  if (!(await isApproved(email))) {
    return NextResponse.json(
      { error: "Your email is not approved yet." },
      { status: 403 },
    );
  }

  const { address } = await params;
  const normalized = address.trim().toLowerCase();
  if (!/^0x[0-9a-f]{40}$/.test(normalized)) {
    return NextResponse.json(
      { error: "Invalid address (want 0x + 40 hex chars)." },
      { status: 400 },
    );
  }

  const host = (await headers()).get("host");
  const apiUrl = getServerParalensApiBaseUrl(host);
  const upstreamHeaders: HeadersInit = {};
  if (process.env.PARALENS_API_KEY) {
    upstreamHeaders["x-api-key"] = process.env.PARALENS_API_KEY;
  }

  try {
    const response = await fetch(
      `${apiUrl.replace(/\/$/, "")}/protocol/morpho/wallet/${normalized}`,
      { headers: upstreamHeaders, cache: "no-store" },
    );
    const payload = await response.json();
    return NextResponse.json(payload, { status: response.status });
  } catch {
    return NextResponse.json(
      { error: "Wallet profiles are not available right now." },
      { status: 502 },
    );
  }
}
