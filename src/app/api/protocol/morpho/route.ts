import { promises as fs } from "fs";
import path from "path";
import { NextResponse } from "next/server";
import { headers } from "next/headers";
import { getServerParalensApiBaseUrl } from "@/lib/paralens-api";
import { getSessionUser } from "@/lib/auth";
import { isApproved } from "@/lib/waitlist";

// GET /api/protocol/morpho — the Morpho ProtocolIntelReport v2.
//
// Proxies the upstream engine (`GET /protocol/morpho`, which serves the
// precomputed protocol_intel.json). When the upstream is unreachable or not
// yet configured, falls back to the bundled sample report so the product page
// is always demoable — with `_sample: true` set so the UI can say so honestly.
export async function GET() {
  // Same gate as /api/analyze: signed-in + waitlist-approved.
  const user = await getSessionUser();
  if (!user) {
    return NextResponse.json(
      { error: "Sign in required to view protocol intelligence." },
      { status: 401 },
    );
  }
  if (!(await isApproved(user.email))) {
    return NextResponse.json(
      { error: "Your account is pending waitlist approval." },
      { status: 403 },
    );
  }

  const host = (await headers()).get("host");
  const apiUrl = getServerParalensApiBaseUrl(host);
  const upstreamHeaders: HeadersInit = {};
  if (process.env.PARALENS_API_KEY) {
    upstreamHeaders["x-api-key"] = process.env.PARALENS_API_KEY;
  }

  try {
    const response = await fetch(`${apiUrl.replace(/\/$/, "")}/protocol/morpho`, {
      headers: upstreamHeaders,
      cache: "no-store",
    });
    if (response.ok) {
      return NextResponse.json(await response.json());
    }
  } catch {
    // fall through to the bundled sample
  }

  try {
    const samplePath = path.join(process.cwd(), "db", "samples", "protocol_intel.sample.json");
    const sample = JSON.parse(await fs.readFile(samplePath, "utf8"));
    return NextResponse.json({ ...sample, _sample: true });
  } catch {
    return NextResponse.json(
      { error: "Protocol intelligence is not available right now." },
      { status: 502 },
    );
  }
}
