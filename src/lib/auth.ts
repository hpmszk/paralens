import "server-only";

import { createServerSupabase } from "@/lib/supabase/server";

export type SessionUser = {
  id: string;
  email: string;
};

/**
 * Resolve the signed-in user from the request's auth cookies, or null.
 * Uses `getUser()` (which validates the JWT with Supabase) rather than reading
 * the session cookie blindly.
 */
export async function getSessionUser(): Promise<SessionUser | null> {
  const supabase = await createServerSupabase();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user?.email) return null;
  return { id: user.id, email: user.email };
}
