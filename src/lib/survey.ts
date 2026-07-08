import "server-only";

import { createAdminSupabase } from "@/lib/supabase/server";

export type SurveyAnswers = Record<string, string | string[] | undefined>;

export type SurveyResponseRow = {
  id: string;
  contact: string | null;
  notes: string | null;
  answers: SurveyAnswers;
  duration_s: number | null;
  user_agent: string | null;
  referrer: string | null;
  created_at: string;
};

const TABLE = "survey_responses";

/** Persist a survey submission. Contact and notes are always optional. */
export async function saveSurveyResponse(input: {
  answers: SurveyAnswers;
  contact?: string | null;
  notes?: string | null;
  duration_s?: number | null;
  user_agent?: string | null;
  referrer?: string | null;
}): Promise<SurveyResponseRow> {
  const supabase = createAdminSupabase();

  const contact = input.contact?.trim() || null;
  const notes = input.notes?.trim() || null;

  // Keep contact/notes out of the answers blob so columns stay the source of truth.
  const answers = { ...input.answers };
  delete answers.contact;
  delete answers.notes;

  const { data, error } = await supabase
    .from(TABLE)
    .insert({
      contact,
      notes,
      answers,
      duration_s:
        typeof input.duration_s === "number" && Number.isFinite(input.duration_s)
          ? Math.max(0, Math.round(input.duration_s))
          : null,
      user_agent: input.user_agent?.slice(0, 512) || null,
      referrer: input.referrer?.slice(0, 1024) || null,
    })
    .select("*")
    .single();

  if (error) throw new Error(error.message);
  return data as SurveyResponseRow;
}
