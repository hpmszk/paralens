import { NextResponse } from "next/server";
import { getSessionUser } from "@/lib/auth";
import { getWaitlistEntry } from "@/lib/waitlist";

export type AccessStatus = {
  signedIn: boolean;
  email: string | null;
  /** "pending" | "approved" | "rejected" | null (not on the list) */
  status: string | null;
};

/** Returns the current user's auth + waitlist status, for the access gate. */
export async function GET() {
  const user = await getSessionUser();
  if (!user) {
    const payload: AccessStatus = {
      signedIn: false,
      email: null,
      status: null,
    };
    return NextResponse.json(payload, {
      status: 200,
      headers: { "cache-control": "no-store" },
    });
  }

  const entry = await getWaitlistEntry(user.email);
  const payload: AccessStatus = {
    signedIn: true,
    email: user.email,
    status: entry?.status ?? null,
  };
  return NextResponse.json(payload, {
    status: 200,
    headers: { "cache-control": "no-store" },
  });
}
