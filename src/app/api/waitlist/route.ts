import { NextResponse } from "next/server";
import { joinWaitlist } from "@/lib/waitlist";

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

/** Public: join the beta waitlist. Idempotent per email. */
export async function POST(req: Request) {
  let body: { email?: string; name?: string; note?: string };
  try {
    body = (await req.json()) as typeof body;
  } catch {
    return NextResponse.json({ error: "Invalid JSON body" }, { status: 400 });
  }

  const email = body.email?.trim() ?? "";
  if (!EMAIL_RE.test(email)) {
    return NextResponse.json(
      { error: "A valid email address is required." },
      { status: 400 },
    );
  }

  try {
    const entry = await joinWaitlist({
      email,
      name: body.name,
      note: body.note,
    });
    return NextResponse.json({ status: entry.status }, { status: 200 });
  } catch (err) {
    console.error("waitlist join failed", err);
    return NextResponse.json(
      { error: "Could not join the waitlist. Please try again." },
      { status: 500 },
    );
  }
}
