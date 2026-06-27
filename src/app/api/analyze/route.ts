import { NextResponse } from "next/server";
import { headers } from "next/headers";
import { analyzeFromBody } from "@/lib/analyze";

export async function POST(req: Request) {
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

