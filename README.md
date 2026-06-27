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
| `PARALENS_API_URL` | Server-side override for `/api/analyze` proxy |
| `NEXT_PUBLIC_PARALENS_API_URL` | Client-side API base for the txn dashboard |
| `PARALENS_API_KEY` | Optional API key for analyze requests |
