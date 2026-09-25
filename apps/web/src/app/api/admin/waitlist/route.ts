import { NextResponse } from "next/server";
import {
  listWaitlist,
  setWaitlistStatus,
  type WaitlistStatus,
} from "@/lib/waitlist";

/**
 * Constant-time-ish admin guard. Requires `x-admin-secret` (or `?secret=`) to
 * match `ADMIN_SECRET`. Returns true when authorized.
 */
function authorize(req: Request): boolean {
  const expected = process.env.ADMIN_SECRET;
  if (!expected) return false; // never authorize when no secret is configured
  const url = new URL(req.url);
  const provided =
    req.headers.get("x-admin-secret") ?? url.searchParams.get("secret") ?? "";
  return provided.length === expected.length && provided === expected;
}

function unauthorized() {
  return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
}

const VALID: WaitlistStatus[] = ["pending", "approved", "rejected"];

/** GET /api/admin/waitlist?status=pending — list entries. */
export async function GET(req: Request) {
  if (!authorize(req)) return unauthorized();
  const url = new URL(req.url);
  const statusParam = url.searchParams.get("status");
  const status = VALID.includes(statusParam as WaitlistStatus)
    ? (statusParam as WaitlistStatus)
    : undefined;
  try {
    const entries = await listWaitlist(status);
    return NextResponse.json({ entries }, { status: 200 });
  } catch (err) {
    console.error("admin list failed", err);
    return NextResponse.json({ error: "Internal error" }, { status: 500 });
  }
}

/** POST /api/admin/waitlist { email, status } — approve/reject/reset. */
export async function POST(req: Request) {
  if (!authorize(req)) return unauthorized();
  let body: { email?: string; status?: string };
  try {
    body = (await req.json()) as typeof body;
  } catch {
    return NextResponse.json({ error: "Invalid JSON body" }, { status: 400 });
  }
  const email = body.email?.trim();
  const status = body.status as WaitlistStatus | undefined;
  if (!email || !status || !VALID.includes(status)) {
    return NextResponse.json(
      { error: "email and status (pending|approved|rejected) are required." },
      { status: 400 },
    );
  }
  try {
    const entry = await setWaitlistStatus(email, status);
    return NextResponse.json({ entry }, { status: 200 });
  } catch (err) {
    console.error("admin update failed", err);
    return NextResponse.json(
      { error: "Could not update entry (does the email exist?)." },
      { status: 500 },
    );
  }
}
