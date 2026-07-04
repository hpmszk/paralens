import "server-only";

import { cookies } from "next/headers";

export const BETA_EMAIL_COOKIE = "pl_beta_email";

const MAX_AGE = 60 * 60 * 24 * 30; // 30 days

export function betaEmailCookieOptions() {
  return {
    httpOnly: true,
    secure: process.env.NODE_ENV === "production",
    sameSite: "lax" as const,
    path: "/",
    maxAge: MAX_AGE,
  };
}

/** Email stored after a successful waitlist check (httpOnly cookie). */
export async function getBetaEmail(): Promise<string | null> {
  const store = await cookies();
  const value = store.get(BETA_EMAIL_COOKIE)?.value?.trim().toLowerCase();
  return value || null;
}

export async function clearBetaEmail(): Promise<void> {
  const store = await cookies();
  store.delete(BETA_EMAIL_COOKIE);
}
