import { NextResponse } from "next/server";
import { createServerSupabase } from "@/lib/supabase/server";

/**
 * Magic-link / OTP callback. Supabase redirects here with a `code` (PKCE);
 * we exchange it for a session (sets auth cookies) and bounce to `next`.
 */
export async function GET(req: Request) {
  const url = new URL(req.url);
  const code = url.searchParams.get("code");
  const next = url.searchParams.get("next") || "/txn";

  if (code) {
    const supabase = await createServerSupabase();
    const { error } = await supabase.auth.exchangeCodeForSession(code);
    if (!error) {
      return NextResponse.redirect(new URL(next, url.origin));
    }
    console.error("auth callback exchange failed", error.message);
  }

  return NextResponse.redirect(
    new URL("/txn?auth_error=1", url.origin),
  );
}
