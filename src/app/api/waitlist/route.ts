import { NextResponse } from "next/server";
import { joinWaitlist } from "@/lib/waitlist";
import { BETA_EMAIL_COOKIE, betaEmailCookieOptions } from "@/lib/beta-session";

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

/** Join the waitlist (or re-check an existing email). Sets a cookie when approved. */
export async function POST(req: Request) {
  let body: { email?: string; name?: string; note?: string };
  try {
    body = (await req.json()) as typeof body;
  } catch {
    return NextResponse.json({ error: "Invalid JSON body" }, { status: 400 });
  }

  const email = body.email?.trim().toLowerCase() ?? "";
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

    const response = NextResponse.json(
      { status: entry.status, email: entry.email },
      { status: 200 },
    );

    // Remember this email in the browser; unlock the app once status is approved.
    response.cookies.set(BETA_EMAIL_COOKIE, entry.email, betaEmailCookieOptions());

    return response;
  } catch (err) {
    console.error("waitlist join failed", err);
    const detail = err instanceof Error ? err.message : String(err);
    const tableMissing =
      detail.includes("waitlist") &&
      (detail.includes("schema cache") || detail.includes("does not exist"));
    return NextResponse.json(
      {
        error: tableMissing
          ? "Waitlist table missing — run db/migrations/0001_waitlist.sql in Supabase."
          : "Could not join the waitlist. Please try again.",
        ...(process.env.NODE_ENV === "development" ? { detail } : {}),
      },
      { status: 500 },
    );
  }
}
