# Paralens frontend

Next.js app for [paralens.ai](https://paralens.ai): landing page, transaction dashboard (`/txn`), and API docs proxy (`/docs`).

## Local development

```bash
npm install
npm run dev
```

Open http://localhost:3000.

## Deploy on Vercel

1. Import the repo in [Vercel](https://vercel.com).
2. Framework preset: **Next.js** (no custom output directory).
3. Optional env vars — see `.env.example` for the ParaLens API overrides.

Mintlify docs at `/docs` are proxied via `vercel.json` to `paralens.mintlify.site`. Enable **Host at `/docs`** in the Mintlify dashboard and add your domain.

## Environment variables

| Variable | Purpose |
| -------- | ------- |
| `PARALENS_API_URL` | Optional server override for `/api/analyze` (skips hostname routing) |
| `PARALENS_API_KEY` | Shared secret forwarded as `x-api-key` to the upstream engine (must match the engine's `API_KEY`) |
| `NEXT_PUBLIC_SUPABASE_URL` | Supabase project URL (browser-safe) |
| `NEXT_PUBLIC_SUPABASE_ANON_KEY` | Supabase anon key (browser-safe) |
| `SUPABASE_SERVICE_ROLE_KEY` | Service-role key for server-side waitlist reads/writes (secret) |
| `ADMIN_SECRET` | Secret guarding the admin approval routes (`/api/admin/waitlist`) |
| `DATABASE_URL` / `DIRECT_URL` | Supabase Postgres connection strings |

Hostname routing (when `PARALENS_API_URL` is unset): `paralens.ai` → `api.paralens.ai`; `localhost` and Vercel preview URLs → `paralens-staging.up.railway.app`.

## Beta access (waitlist gating)

The transaction analyzer (`/txn`) is gated: only signed-in, **waitlist-approved**
users can reach `POST /api/analyze`, which forwards to the engine with the shared
`PARALENS_API_KEY`. The engine itself rejects any request whose `x-api-key`
doesn't match its `API_KEY`, so the endpoint can't be called directly.

**Setup**

1. Create the table — run the migration against your Supabase project:
   ```bash
   psql "$DIRECT_URL" -f db/migrations/0001_waitlist.sql
   ```
2. In the Supabase dashboard → Authentication → URL Configuration, add your
   site's `…/auth/callback` to the allowed redirect URLs (e.g.
   `http://localhost:3000/auth/callback`, `https://paralens.ai/auth/callback`).
3. Set the env vars above (Supabase keys, `ADMIN_SECRET`, `PARALENS_API_KEY`),
   and set the matching `API_KEY` on the engine server.

**Flow**

- A visitor enters their email at the gate → joins the waitlist (`pending`).
- They sign in via a one-time email link (Supabase OTP / magic link).
- Until approved, the gate shows "on the waitlist"; once approved, the analyzer
  unlocks.

**Approving users** (admin):

```bash
# list pending signups
curl -H "x-admin-secret: $ADMIN_SECRET" \
  "http://localhost:3000/api/admin/waitlist?status=pending"

# approve someone
curl -X POST -H "x-admin-secret: $ADMIN_SECRET" -H "content-type: application/json" \
  -d '{"email":"user@example.com","status":"approved"}' \
  http://localhost:3000/api/admin/waitlist
```
