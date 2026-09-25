-- Waitlist for ParaLens beta access.
--
-- Identity is the Supabase Auth user (email). This table records who has asked
-- for access and whether they are approved. The Next.js API routes read/write
-- it with the service-role key (bypassing RLS), so we enable RLS with no public
-- policies: the anon/auth clients cannot touch it directly.
--
-- Run against your Supabase project once:
--   psql "$DIRECT_URL" -f db/migrations/0001_waitlist.sql
-- (or paste into the Supabase SQL editor).

create table if not exists public.waitlist (
  id          uuid primary key default gen_random_uuid(),
  email       text not null unique,
  name        text,
  note        text,
  status      text not null default 'pending'
              check (status in ('pending', 'approved', 'rejected')),
  created_at  timestamptz not null default now(),
  approved_at timestamptz
);

create index if not exists waitlist_status_idx on public.waitlist (status);

-- Lock the table down: only the service role (used server-side) may read/write.
alter table public.waitlist enable row level security;
