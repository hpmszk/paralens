import { NextResponse } from "next/server";
import { saveSurveyResponse, type SurveyAnswers } from "@/lib/survey";

type SurveyMeta = {
  duration_s?: number;
  ua?: string;
  ref?: string | null;
};

type SurveyBody = SurveyAnswers & {
  answers?: SurveyAnswers;
  contact?: string;
  notes?: string;
  duration_s?: number;
  user_agent?: string;
  referrer?: string | null;
  _meta?: SurveyMeta;
};

const RESERVED = new Set([
  "answers",
  "contact",
  "notes",
  "duration_s",
  "user_agent",
  "referrer",
  "_meta",
]);

/** Record a decision-survey submission. Contact and notes are optional. */
export async function POST(req: Request) {
  let body: SurveyBody;
  try {
    body = (await req.json()) as SurveyBody;
  } catch {
    return NextResponse.json({ error: "Invalid JSON body" }, { status: 400 });
  }

  const nested =
    body.answers && typeof body.answers === "object" && !Array.isArray(body.answers)
      ? body.answers
      : null;

  const answers: SurveyAnswers = {};
  if (nested) {
    Object.assign(answers, nested);
  } else {
    for (const [key, value] of Object.entries(body)) {
      if (RESERVED.has(key)) continue;
      if (typeof value === "string" || Array.isArray(value)) {
        answers[key] = value;
      }
    }
  }

  const meta = body._meta && typeof body._meta === "object" ? body._meta : null;

  try {
    const row = await saveSurveyResponse({
      answers,
      contact: typeof body.contact === "string" ? body.contact : null,
      notes: typeof body.notes === "string" ? body.notes : null,
      duration_s: body.duration_s ?? meta?.duration_s ?? null,
      user_agent: body.user_agent ?? meta?.ua ?? req.headers.get("user-agent"),
      referrer: body.referrer ?? meta?.ref ?? req.headers.get("referer"),
    });

    return NextResponse.json(
      { id: row.id, created_at: row.created_at },
      { status: 201 },
    );
  } catch (err) {
    console.error("survey submit failed", err);
    const detail = err instanceof Error ? err.message : String(err);
    const tableMissing =
      detail.includes("survey_responses") &&
      (detail.includes("schema cache") || detail.includes("does not exist"));
    return NextResponse.json(
      {
        error: tableMissing
          ? "Survey table missing — run db/migrations/0002_survey_responses.sql in Supabase."
          : "Could not save survey response. Please try again.",
        ...(process.env.NODE_ENV === "development" ? { detail } : {}),
      },
      { status: 500 },
    );
  }
}
