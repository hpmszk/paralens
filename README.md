# Paralens frontend

Next.js app for [paralens.ai](https://paralens.ai): landing page, transaction dashboard (`/txn`), and API docs proxy (`/docs`).

## Local development

Terminal 1 — Rust API (`cargo run --bin server` listens on `:8080`):

```bash
# in the engine repo
cargo run --bin server
```

Terminal 2 — Next.js frontend (proxies `/api/analyze` → `http://127.0.0.1:8080` on localhost):

```bash
npm install
npm run dev
```

Open http://localhost:3000. Optional override: `PARALENS_API_URL=http://127.0.0.1:8080` in `.env.local`.

## Deploy on Vercel

1. Import the repo in [Vercel](https://vercel.com).
2. Framework preset: **Next.js** (no custom output directory).
3. Optional env vars — see `.env.example` for the ParaLens API overrides.

Mintlify docs at `/docs` are proxied via `vercel.json` to `paralens.mintlify.site`. Enable **Host at `/docs`** in the Mintlify dashboard and add your domain.

## Environment variables

| Variable | Purpose |
| -------- | ------- |
| `PARALENS_API_URL` | Force upstream URL (skips hostname routing); e.g. `http://127.0.0.1:8080` |
| `PARALENS_PRODUCTION_API_URL` | Upstream when site host is `paralens.ai` |
| `PARALENS_STAGING_API_URL` | Upstream for Vercel preview / non-prod hosts |
| `PARALENS_LOCAL_API_URL` | Upstream when site host is `localhost` (default `:8080`) |
| `PARALENS_API_KEY` | Optional `x-api-key` for engines with `API_KEY` set |
| `NEXT_PUBLIC_SUPABASE_URL` | Supabase project URL (waitlist table) |
| `SUPABASE_SERVICE_ROLE_KEY` | Service-role key for waitlist reads/writes (secret) |
| `ADMIN_SECRET` | Optional — curl admin routes (`/api/admin/waitlist`) |
| `DATABASE_URL` / `DIRECT_URL` | Supabase Postgres (run migrations) |

Hostname routing (when `PARALENS_API_URL` is unset): `paralens.ai` → production; `localhost` → local engine (`127.0.0.1:8080`); Vercel previews → staging.

## Beta access (waitlist)

Simple flow — no passwords or magic links.

1. User enters email on `/txn` → **Continue** → joins waitlist (`pending`).
2. You approve in Supabase: **Table Editor** → `waitlist` → set `status` to `approved`.
3. User clicks **Continue** again with the same email → analyzer unlocks.

**Setup once**

1. Run `db/migrations/0001_waitlist.sql` in the Supabase SQL Editor.
2. Set `NEXT_PUBLIC_SUPABASE_URL` and `SUPABASE_SERVICE_ROLE_KEY` in `.env`.

**Optional:** approve via API instead of the dashboard:

```bash
curl -X POST -H "x-admin-secret: $ADMIN_SECRET" -H "content-type: application/json" \
  -d '{"email":"user@example.com","status":"approved"}' \
  http://localhost:3000/api/admin/waitlist
```
