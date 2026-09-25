# ParaLens documentation

API and integration docs for [ParaLens](https://paralens.ai), hosted at [paralens.ai/docs](https://paralens.ai/docs).

## Local preview

From the repo root, docs are proxied at `/docs` in the Next.js dev server:

```bash
npm run dev
```

Open http://localhost:3000/docs.

To preview with the Mintlify CLI from this folder:

```bash
npm i -g mint
mint dev
```

## Structure

| Path | Purpose |
| ---- | ------- |
| `docs.json` | Site config, navigation, branding |
| `introduction.mdx` | Docs landing page |
| `api-reference/` | Endpoint and schema reference |
| `guides/` | Integration guides |
| `use-cases/` | Product use cases |

## Deployment

Docs deploy with the frontend on Vercel. Mintlify content is proxied from `paralens.mintlify.site` via `vercel.json` rewrites. Push changes in `docs/` to the connected Git branch to update production.
