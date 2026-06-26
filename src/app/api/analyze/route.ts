import { NextResponse } from "next/server";
import { analyzeFromBody } from "../../../../api/analyze";

export async function POST(req: Request) {
  let body: unknown = {};
  try {
    body = await req.json();
  } catch {
    return NextResponse.json({ error: "Invalid JSON body" }, { status: 400 });
  }

  const result = await analyzeFromBody(body);
  return NextResponse.json(result.body, { status: result.status });
}

