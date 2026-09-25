import { NextResponse } from "next/server";
import { BETA_EMAIL_COOKIE, betaEmailCookieOptions } from "@/lib/beta-session";

/** Clear the beta email cookie (sign out). */
export async function POST() {
  const response = NextResponse.json({ ok: true });
  response.cookies.set(BETA_EMAIL_COOKIE, "", { ...betaEmailCookieOptions(), maxAge: 0 });
  return response;
}
