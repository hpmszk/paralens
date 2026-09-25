import "server-only";

import { createAdminSupabase } from "@/lib/supabase/server";

export type WaitlistStatus = "pending" | "approved" | "rejected";

export type WaitlistEntry = {
  id: string;
  email: string;
  name: string | null;
  note: string | null;
  status: WaitlistStatus;
  created_at: string;
  approved_at: string | null;
};

const TABLE = "waitlist";

export function normalizeEmail(email: string): string {
  return email.trim().toLowerCase();
}

/** Look up a single waitlist entry by email. Returns null if absent. */
export async function getWaitlistEntry(
  email: string,
): Promise<WaitlistEntry | null> {
  const supabase = createAdminSupabase();
  const { data, error } = await supabase
    .from(TABLE)
    .select("*")
    .eq("email", normalizeEmail(email))
    .maybeSingle();
  if (error) throw new Error(error.message);
  return (data as WaitlistEntry | null) ?? null;
}

export async function isApproved(email: string): Promise<boolean> {
  const entry = await getWaitlistEntry(email);
  return entry?.status === "approved";
}

/**
 * Add an email to the waitlist as `pending`. Idempotent: if the email already
 * exists, the existing entry (and its status) is left untouched.
 */
export async function joinWaitlist(input: {
  email: string;
  name?: string | null;
  note?: string | null;
}): Promise<WaitlistEntry> {
  const supabase = createAdminSupabase();
  const email = normalizeEmail(input.email);

  const existing = await getWaitlistEntry(email);
  if (existing) return existing;

  const { data, error } = await supabase
    .from(TABLE)
    .insert({
      email,
      name: input.name?.trim() || null,
      note: input.note?.trim() || null,
      status: "pending",
    })
    .select("*")
    .single();
  if (error) throw new Error(error.message);
  return data as WaitlistEntry;
}

/** Admin: set the status of a waitlist entry. */
export async function setWaitlistStatus(
  email: string,
  status: WaitlistStatus,
): Promise<WaitlistEntry> {
  const supabase = createAdminSupabase();
  const { data, error } = await supabase
    .from(TABLE)
    .update({
      status,
      approved_at: status === "approved" ? new Date().toISOString() : null,
    })
    .eq("email", normalizeEmail(email))
    .select("*")
    .single();
  if (error) throw new Error(error.message);
  return data as WaitlistEntry;
}

/** Admin: list waitlist entries, optionally filtered by status. */
export async function listWaitlist(
  status?: WaitlistStatus,
): Promise<WaitlistEntry[]> {
  const supabase = createAdminSupabase();
  let query = supabase
    .from(TABLE)
    .select("*")
    .order("created_at", { ascending: false });
  if (status) query = query.eq("status", status);
  const { data, error } = await query;
  if (error) throw new Error(error.message);
  return (data as WaitlistEntry[]) ?? [];
}
