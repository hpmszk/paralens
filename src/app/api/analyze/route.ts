import { NextResponse } from "next/server";
import { headers } from "next/headers";
import { analyzeFromBody } from "@/lib/analyze";
import { getSessionUser } from "@/lib/auth";
import { isApproved } from "@/lib/waitlist";

export async function POST(req: Request) {
  // Gate: only signed-in, waitlist-approved users may reach the upstream API.
  const user = await getSessionUser();
  if (!user) {
    return NextResponse.json(
      { error: "Sign in required to analyze transactions." },
      { status: 401 },
    );
  }
  if (!(await isApproved(user.email))) {
    return NextResponse.json(
      { error: "Your account is pending waitlist approval." },
      { status: 403 },
    );
  }

  let body: unknown = {};
  try {
    body = await req.json();
  } catch {
    return NextResponse.json({ error: "Invalid JSON body" }, { status: 400 });
  }

  const host = (await headers()).get("host");
  const result = await analyzeFromBody(body, host);
  return NextResponse.json(result.body, { status: result.status });
}

