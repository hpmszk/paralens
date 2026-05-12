# Paralens landing + waitlist

Single Vite + React app with a serverless **`POST /api/waitlist`** handler for Vercel. Waitlist emails are stored in **[Supabase](https://supabase.com)** Postgres via Drizzle ORM.

## Supabase setup

1. Create a project at [supabase.com](https://supabase.com/dashboard).
2. Open **Project Settings → Database**.
3. Copy two connection strings:
   - **Transaction pooler** (URI, port **6543**) → use as **`DATABASE_URL`** for the Vercel API and `vercel dev`. This is the right choice for short-lived serverless connections.
   - **Direct connection** (URI, port **5432**, host like `db.<ref>.supabase.co`) → use as **`DIRECT_URL`** on your machine for **`npm run db:push`**. Migrations are more reliable on the direct session than through the pooler.

The API uses the [`postgres`](https://github.com/porsager/postgres) client with **`prepare: false`**, which Supabase’s transaction pooler requires.

Copy **`.env.example`** to **`.env.local`** and fill in both URLs (you can use only `DATABASE_URL` for `db:push` if you must, but `DIRECT_URL` is recommended).

## Local development

```bash
npm install
```

- **`npm run dev`** — http://localhost:5173. With `DATABASE_URL` in `.env` or `.env.local`, **`POST /api/waitlist` is handled inside Vite** (no separate process on port 3000).
- **Alternative full stack:** [Vercel CLI](https://vercel.com/docs/cli) + `.env.local` with `DATABASE_URL`, then:

```bash
vercel dev
```

## Database schema

If the app errors with **`relation "waitlist" does not exist`**, the table was never created. Pick one:

**Option A — Drizzle (recommended)**  
With `DIRECT_URL` or `DATABASE_URL` in `.env` / `.env.local`:

```bash
npm run db:push
```

**Option B — Supabase SQL Editor**  
Open **SQL Editor** in the Supabase dashboard, paste the contents of **`db/init-waitlist.sql`**, and run it.

You can also use `npm run db:generate` and apply generated migrations manually.

## Deploy on Vercel

1. Import the repo in Vercel (build: `npm run build`, output: `dist` — see `vercel.json`).
2. In Vercel **Project → Settings → Environment Variables**, add **`DATABASE_URL`** = Supabase **transaction pooler** URI (same as local).
3. Deploy, then ensure the table exists (run `npm run db:push` locally with `DIRECT_URL` / `DATABASE_URL` pointing at that project, or run SQL from `drizzle/migrations` in the Supabase SQL editor).

`vercel.json` rewrites non-`/api/*` routes to `index.html` for the SPA.

## Environment variables

| Variable         | Where              | Purpose |
| ---------------- | ------------------ | ------- |
| `DATABASE_URL`   | Vercel + `.env.local` | Supabase **pooled** URI (6543) for `/api/waitlist` |
| `DIRECT_URL`     | Local only (optional) | Supabase **direct** URI (5432) for `drizzle-kit push` |

## Project layout

| Path                | Role |
| ------------------- | ---- |
| `src/`              | React app |
| `api/waitlist.ts`   | Vercel serverless: validate email, insert row |
| `db/schema.ts`      | Drizzle schema for `waitlist` |
| `drizzle.config.ts` | Drizzle Kit config |
