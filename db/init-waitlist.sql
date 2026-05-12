-- Run once in Supabase: SQL Editor → New query → Paste → Run
-- (Or use `npm run db:push` with DIRECT_URL / DATABASE_URL in .env)

CREATE TABLE IF NOT EXISTS "waitlist" (
  "id" serial PRIMARY KEY,
  "email" text NOT NULL UNIQUE,
  "created_at" timestamptz NOT NULL DEFAULT now()
);
