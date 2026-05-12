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

### Before you deploy

1. **Push this repo to GitHub** (or GitLab / Bitbucket) so Vercel can import it.
2. **Supabase:** Create the `waitlist` table once — run **`db/init-waitlist.sql`** in the Supabase SQL Editor, or **`npm run db:push`** locally with your Supabase URL in `.env`. If you skip this, production will error when someone joins the waitlist.

### In the Vercel dashboard

1. Go to [vercel.com](https://vercel.com) → **Add New…** → **Project** → **Import** your repository.
2. Vercel should pick up **`vercel.json`** automatically:
   - **Build command:** `npm run build`
   - **Output directory:** `dist`
   - **Install command:** leave default (`npm install`) unless you use something else.
3. **Environment variables** (Project → **Settings** → **Environment Variables**):
   - Add **`DATABASE_URL`** = your Supabase **transaction pooler** connection string (port **6543**, host contains `pooler`).
   - Enable it for **Production**, **Preview**, and **Development** as you prefer (at least **Production** and **Preview**).
4. Click **Deploy**.

### After the first deploy

- Open the **`.vercel.app` URL** (or your custom domain). The landing page is static from the CDN; **Join Waitlist** calls **`POST /api/waitlist`** on the same domain (no CORS setup).
- **`vercel.json`** sends all routes except `/api/*` to **`index.html`** so the SPA keeps working on refresh.

### Vercel Web Analytics

The app includes [`@vercel/analytics`](https://vercel.com/docs/analytics/quickstart) with the **React** `<Analytics />` component in `src/App.tsx` (this is a Vite SPA, not Next.js — the Next.js `Analytics` import from `@vercel/analytics/next` does not apply here).

1. In the [Vercel dashboard](https://vercel.com/dashboard), open your project → **Analytics** → **Enable** (see [quickstart](https://vercel.com/docs/analytics/quickstart)).
2. Deploy again. After traffic hits the site, open **Analytics** for page views; in DevTools Network you should see requests under `/_vercel/insights/*` when enabled.

### Vercel Speed Insights

The app includes [`@vercel/speed-insights`](https://vercel.com/docs/speed-insights/quickstart) with the **React** `<SpeedInsights />` component in `src/App.tsx` (use `@vercel/speed-insights/react`, not the Next.js `@vercel/speed-insights/next` package).

1. In the [Vercel dashboard](https://vercel.com/dashboard), open your project → **Speed Insights** → **Enable** (see [quickstart](https://vercel.com/docs/speed-insights/quickstart)).
2. Deploy again. Metrics collect as real users load the site; check **Speed Insights** in the project sidebar after visits.

### Optional: CLI

```bash
npm i -g vercel
vercel login
vercel link
vercel env pull   # optional: download env to .env.local
vercel --prod
```

### Troubleshooting

| Symptom | What to check |
| -------- | --------------- |
| Waitlist fails in production | `DATABASE_URL` set on Vercel; `waitlist` table exists in Supabase. |
| 404 on refresh of `/` | `vercel.json` `rewrites` should be present (this repo includes them). |
| Build fails | Node **20+** on Vercel (Project → Settings → General → Node.js Version). |

## Environment variables

| Variable         | Where              | Purpose |
| ---------------- | ------------------ | ------- |
| `DATABASE_URL`   | Vercel + `.env.local` | Supabase **pooled** URI (6543) for `/api/waitlist` |
| `DIRECT_URL`     | Local only (optional) | Supabase **direct** URI (5432) for `drizzle-kit push` |

## Project layout

| Path                | Role |
| ------------------- | ---- |
| `src/`              | React app |
| `api/waitlist.ts`   | Serverless `POST /api/waitlist` (table schema inlined — Vercel does not ship `db/`) |
| `db/schema.ts`      | Same table for Drizzle Kit; **keep in sync** with `api/waitlist.ts` |
| `drizzle.config.ts` | Drizzle Kit config |
