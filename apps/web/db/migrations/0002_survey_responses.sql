-- Decision survey responses (public/survay.html → /api/survey).
--
-- Written only via the Next.js API with the service-role key. RLS is enabled
-- with no public policies so anon/auth clients cannot read or write directly.
--
-- Run against your Supabase project:
--   psql "$DIRECT_URL" -f db/migrations/0002_survey_responses.sql
-- (or paste into the Supabase SQL editor).

create table if not exists public.survey_responses (
  id          uuid primary key default gen_random_uuid(),
  contact     text,
  notes       text,
  answers     jsonb not null default '{}'::jsonb,
  duration_s  integer,
  user_agent  text,
  referrer    text,
  created_at  timestamptz not null default now()
);

create index if not exists survey_responses_created_at_idx
  on public.survey_responses (created_at desc);

create index if not exists survey_responses_contact_idx
  on public.survey_responses (contact)
  where contact is not null;

alter table public.survey_responses enable row level security;
