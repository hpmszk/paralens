import { NextResponse } from "next/server";
import { getBetaEmail } from "@/lib/beta-session";
import { getWaitlistEntry } from "@/lib/waitlist";

export type AccessStatus = {
  email: string | null;
  /** "pending" | "approved" | "rejected" | null */
  status: string | null;
  approved: boolean;
};

/** Returns waitlist status for the email stored in the beta cookie. */
export async function GET() {
  const resolvedEmail = await getBetaEmail();

  if (!resolvedEmail) {
    const payload: AccessStatus = { email: null, status: null, approved: false };
    return NextResponse.json(payload, {
      headers: { "cache-control": "no-store" },
    });
  }

  const entry = await getWaitlistEntry(resolvedEmail);
  const payload: AccessStatus = {
    email: resolvedEmail,
    status: entry?.status ?? null,
    approved: entry?.status === "approved",
  };
  return NextResponse.json(payload, {
    headers: { "cache-control": "no-store" },
  });
}
