import { NextResponse } from "next/server";
import { headers } from "next/headers";
import { analyzeFromBody } from "@/lib/analyze";
import { getBetaEmail } from "@/lib/beta-session";
import { isApproved } from "@/lib/waitlist";

export async function POST(req: Request) {
  const email = await getBetaEmail();
  if (!email) {
    return NextResponse.json(
      { error: "Enter your email on the beta gate first." },
      { status: 401 },
    );
  }
  if (!(await isApproved(email))) {
    return NextResponse.json(
      { error: "Your email is not approved yet. Check back after we enable access." },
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
